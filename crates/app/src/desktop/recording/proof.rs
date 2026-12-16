//! Dedicated recording-images build only. These GPU readbacks are limited
//! to the chrome excluded by WDA. No desktop, video, annotation or arbitrary
//! HWND content can be requested. State diagnostics are never persisted by
//! ordinary builds or by the native capture matrix.
use super::*;
use std::{collections::BTreeMap, fs::OpenOptions, io::BufWriter, path::Path};

#[derive(Default)]
pub(super) struct Scenes {
    jobs: BTreeMap<&'static str, Task<()>>,
    section: usize,
    choosing: bool,
}
impl Session {
    pub(super) fn capture_controls(&mut self, profile: &Profile, cx: &mut AsyncApp) {
        let Some(dir) = profile.evidence.as_deref() else {
            return;
        };
        if !profile.test_selection || !approved(dir) || self.proof.jobs.len() >= 10 {
            return;
        }
        let choosing = self.choosing(cx);
        if choosing && !self.proof.choosing {
            self.proof.section += 1;
        }
        self.proof.choosing = choosing;
        let name = match self.state.phase {
            Phase::Ready if choosing => match self.proof.section {
                1 => "menu-1",
                2 => "menu-2",
                3 => "menu-3",
                4 => "menu-4",
                _ => return,
            },
            Phase::Ready => "ready",
            Phase::CountingDown => "countdown",
            Phase::Recording => "active",
            Phase::Paused => "pause",
            _ => return,
        };
        if self.proof.jobs.contains_key(name)
            || !lexift_recorder::recording_fixture_for_test(placement::region(
                self.monitor.bounds(),
            ))
        {
            return;
        }
        let handle = if name == "countdown" {
            self.countdown
        } else {
            self.toolbar
        };
        let Some(handle) = handle else { return };
        if name == "countdown" {
            if controls::child::<bar::Countdown>(handle, cx).is_err() {
                return;
            }
        } else if controls::child::<bar::Toolbar>(handle, cx).is_err() {
            return;
        }
        let target = dir.join(format!("record-{}-{name}.png", self.id()));
        let Ok(Ok(frame)) = AnyWindowHandle::from(handle).update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.render_to_image()
        }) else {
            return;
        };
        if frame.width() > 4096
            || frame.height() > 1024
            || frame.width() == 0
            || frame.height() == 0
        {
            return;
        }
        let job = cx.background_spawn(async move {
            let Some(directory) = target.parent() else {
                return;
            };
            if !approved(directory) || !safe_ancestors(directory) {
                return;
            }
            if let Ok(file) = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&target)
            {
                let mut file = BufWriter::new(file);
                let _ = frame.write_to(&mut file, image::ImageFormat::Png);
            }
        });
        self.proof.jobs.insert(name, job);
    }
}
fn approved(path: &Path) -> bool {
    let Some(id) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    id.len() == 32
        && id.as_bytes().iter().all(u8::is_ascii_hexdigit)
        && Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .is_some_and(|base| base.join("target/m3/profiles").join(id) == path)
}
fn safe_ancestors(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    path.ancestors().take(4).all(|p| {
        p.symlink_metadata()
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
    })
}
