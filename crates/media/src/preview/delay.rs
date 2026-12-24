//! Test-only hold between real first-frame decoding and presentation.
//! The existing decoder condition variable wakes on replacement or close.
//! No window, request or artifact is retained by an external task.
use super::{Artifact, Error, Result, View};
use crate::AudioMode;
use lexift_capture::Rect;
use std::{
    ffi::OsString,
    fs::{self, File},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(20);
const CANCEL: &str = "preview-delay-discard";
const RESUME: &str = "preview-delay-resume";

#[derive(Clone, Copy)]
pub(crate) struct Source {
    folder: &'static str,
    display: Rect,
    approved: fn(Rect) -> bool,
}

fn phase(session: u64, artifact: u64) -> Option<&'static str> {
    match (session, artifact) {
        (1, 1) => Some(CANCEL),
        (2, 2) => Some(RESUME),
        _ => None,
    }
}

impl Artifact {
    /// Only the editor's artifact clone carries this test capability.
    pub fn with_preview_fixture_for_test(
        mut self,
        session: u64,
        display: Rect,
        approved: fn(Rect) -> bool,
    ) -> Self {
        let info = self.info();
        self.preview_fixture = None;
        if info.interrupted.is_none()
            && info.audio == AudioMode::Silent
            && (info.width, info.height) == (640, 360)
            && let Some(folder) = phase(session, info.id.0)
        {
            self.preview_fixture = Some(std::sync::Arc::new(Source {
                folder,
                display,
                approved,
            }));
        }
        self
    }
}

fn controlled_target(value: &std::ffi::OsStr) -> bool {
    let Some(value) = value.to_str() else {
        return false;
    };
    let mut fields = value.split(',');
    let (Some(owner), Some(first), Some(second), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return false;
    };
    owner
        .parse::<u32>()
        .is_ok_and(|id| id > 0 && id.to_string() == owner)
        && first != second
        && [first, second].into_iter().all(|raw| {
            raw.parse::<isize>()
                .is_ok_and(|handle| handle > 0 && handle.to_string() == raw)
        })
}

fn profile(args: &[OsString], file: &Path) -> Option<PathBuf> {
    let [flag, name, lang, background, guard, source] = args else {
        return None;
    };
    let token = name.to_str()?;
    if flag != "--test-profile"
        || !matches!(lang.to_str(), Some("--en" | "--zh"))
        || background != "--background"
        || guard != "--test-ocr-source"
        || !controlled_target(source)
        || token.len() != 32
        || !token
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return None;
    }
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)?
        .join("target/m3/profiles")
        .join(token);
    let leaf = file.file_name()?.to_str()?;
    (file.parent()? == directory.join("Recording")
        && leaf.starts_with("lexift-next-")
        && leaf.ends_with(".part.mp4"))
    .then_some(directory)
}

fn safe(root: &Path) -> bool {
    root.ancestors().take(5).all(|p| {
        p.symlink_metadata()
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
    })
}

fn marker(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() == 0 && m.file_attributes() & 0x400 == 0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Cancel,
    Expire,
    Resume,
    Wait,
}

fn step(cancel: bool, elapsed: Duration, released: bool) -> Step {
    if cancel {
        Step::Cancel
    } else if elapsed >= LIMIT {
        Step::Expire
    } else if released {
        Step::Resume
    } else {
        Step::Wait
    }
}

impl Source {
    pub(super) fn before_first_frame(
        self,
        artifact: &Artifact,
        view: View,
        cancel: &AtomicBool,
        wait: impl Fn(Duration) -> Result<()>,
    ) -> Result<()> {
        // View::initial starts at 1 and Editor::request advances before send.
        if view.request != 2
            || view.index != 0
            || view.playing
            || view.muted
            || view.edit != artifact.edit()
        {
            return Ok(());
        }
        let args = std::env::args_os().skip(1).take(7).collect::<Vec<_>>();
        let file = artifact.path()?;
        let Some(base) = profile(&args, file) else {
            return Ok(());
        };
        let folder = base.join(self.folder);
        let arm = folder.join("preview-delay-arm");
        if !safe(&folder) || !safe(&base.join("Recording")) || !marker(&arm) {
            return Ok(());
        }
        // All gates are one-shot, owned by an exact session and the live
        // synthetic recorder process. Opening the arm denies replacement.
        let permit = File::options()
            .read(true)
            .share_mode(1)
            .custom_flags(0x00200000)
            .open(&arm)?;
        let meta = permit.metadata()?;
        if meta.len() != 0
            || !meta.is_file()
            || meta.file_attributes() & 0x400 != 0
            || !(self.approved)(self.display)
        {
            return Err(Error::PermissionDenied);
        }
        let signal = |name: &str| -> Result<()> {
            if !safe(&folder) {
                return Err(Error::PermissionDenied);
            }
            File::create_new(folder.join(name))?;
            Ok(())
        };
        let release = folder.join("preview-delay-release");
        if !matches!(fs::symlink_metadata(&release),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
        {
            return Err(Error::Stale);
        }
        let start = Instant::now();
        crate::export::check(cancel)?;
        signal("preview-delay-held")?;
        loop {
            if !safe(&folder) {
                return Err(Error::PermissionDenied);
            }
            match step(
                cancel.load(Ordering::Acquire),
                start.elapsed(),
                marker(&release),
            ) {
                Step::Cancel => {
                    signal("preview-delay-cancelled")?;
                    return Err(Error::Cancelled);
                }
                Step::Expire => {
                    signal("preview-delay-timeout")?;
                    return Err(Error::Unavailable);
                }
                Step::Resume => {
                    if !(self.approved)(self.display) || artifact.path()? != file || !marker(&arm) {
                        return Err(Error::Stale);
                    }
                    crate::export::check(cancel)?;
                    signal("preview-delay-released")?;
                    return crate::export::check(cancel);
                }
                Step::Wait => {
                    // Only the explicitly armed private worker checks the
                    // release file. Never block the editor or its timer.
                    match wait(Duration::from_millis(35)) {
                        Ok(()) => {}
                        Err(Error::Cancelled) => {
                            signal("preview-delay-cancelled")?;
                            return Err(Error::Cancelled);
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_and_artifact_generations_are_exact() {
        let profile_id = "0123456789abcdef0123456789abcdef";
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join("target/m3/profiles")
            .join(profile_id);
        let args = [
            "--test-profile",
            profile_id,
            "--en",
            "--background",
            "--test-ocr-source",
            "123,456,789",
        ]
        .map(OsString::from);
        let file = folder.join("Recording/lexift-next-safe.part.mp4");
        assert_eq!(profile(&args, &file), Some(folder.clone()));
        assert!(profile(&args[..5], &file).is_none());
        assert!(profile(&args, &folder.join("Recording/video.mp4")).is_none());
        assert!(profile(&args, &folder.join("lexift-next-safe.part.mp4")).is_none());
        for (index, wrong) in [
            (0, "--profile"),
            (1, ".."),
            (2, "--fr"),
            (3, "--preview"),
            (4, "--source"),
            (5, ""),
            (5, "123,456,456"),
            (5, "0,456,789"),
            (5, "123,-456,789"),
            (5, "123,456,789,012"),
        ] {
            let mut bad = args.clone();
            bad[index] = wrong.into();
            assert!(profile(&bad, &file).is_none());
        }
        assert_eq!(phase(1, 1), Some(CANCEL));
        assert_eq!(phase(2, 2), Some(RESUME));
        for pair in [(1, 2), (2, 1), (3, 3), (0, 0)] {
            assert_eq!(phase(pair.0, pair.1), None);
        }
    }

    #[test]
    fn delayed_preview_cancellation_wins_over_release_and_expiry() {
        assert_eq!(step(false, Duration::ZERO, false), Step::Wait);
        assert_eq!(step(false, Duration::from_secs(9), true), Step::Resume);
        assert_eq!(step(false, LIMIT, true), Step::Expire);
        assert_eq!(step(true, LIMIT, true), Step::Cancel);
        assert_eq!(step(true, Duration::ZERO, false), Step::Cancel);
    }
}
