//! Opt-in native-test observations on the existing controlled source.
//! The UI thread only clones a path. No capture, request or fake answer here.
use super::{AtomicBool, Duration, Error, Frozen, Instant, Ordering, Profile, Region};
use lexift_capture::Image;
use std::{
    fs::File,
    io::{ErrorKind, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};

const DIRECTORY: &str = "ocr-region-proof";
const PAPER: [u8; 4] = [255; 4];
const COLORS: [[u8; 4]; 4] = [
    [36, 70, 91, 255],
    [88, 70, 118, 255],
    [194, 115, 52, 255],
    [87, 114, 79, 255],
];

pub(super) fn profile(profile: &Profile) -> Option<PathBuf> {
    if profile.test_selection && !profile.live_clipboard {
        profile.evidence.clone()
    } else {
        None
    }
}

fn require(ok: bool) -> Result<(), Error> {
    ok.then_some(()).ok_or(Error::Cancelled)
}

fn safe_directory(path: &Path) -> bool {
    path.ancestors().take(7).all(|p| {
        p.symlink_metadata()
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
    })
}

fn empty(path: &Path) -> Result<bool, Error> {
    match path.symlink_metadata() {
        Ok(m) => {
            require(m.is_file() && m.len() == 0 && m.file_attributes() & 0x400 == 0)?;
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Error::Cancelled),
    }
}

fn owner(root: &Path, args: &[String]) -> Option<u32> {
    let name = root.file_name()?.to_str()?;
    let (label, nonce) = name.split_once('-')?;
    let language = match label {
        "oen96" => "--en",
        "ozh96" => "--zh",
        _ => return None,
    };
    let profiles = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)?
        .join("target/m3/profiles");
    if nonce.len() != 32
        || !nonce
            .bytes()
            .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
        || profiles.join(name) != root
        || args.len() != 8
        || args[0] != "--test-profile"
        || args[1] != name
        || args[2] != language
        || args[3] != "--background"
        || args[4] != "--test-ocr-source"
        || args[6] != "--test-translation-port"
        || args[7].parse::<u16>().ok()? == 0
    {
        return None;
    }
    let mut identities = args[5].split(',');
    let pid = identities.next()?.parse::<u32>().ok()?;
    let a = identities.next()?.parse::<isize>().ok()?;
    let b = identities.next()?.parse::<isize>().ok()?;
    (pid != 0
        && pid != std::process::id()
        && a != 0
        && b != 0
        && a != b
        && identities.next().is_none())
    .then_some(pid)
}

fn active_owner(root: &Path) -> Result<u32, Error> {
    let args = std::env::args_os()
        .skip(1)
        .take(9)
        .map(|arg| arg.into_string())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| Error::Cancelled)?;
    owner(root, &args).ok_or(Error::Cancelled)
}

/// Only the desktop retirement harness can request this extra observation.
/// The caller is the worker that has already finished releasing OCR sessions.
/// Do not wait here, trim the working set, or read another process's memory.
pub(super) fn after_release(root: &Path) -> Result<(), Error> {
    let folder = root.join("ocr-heap-probe");
    if matches!(folder.symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound) {
        return Ok(());
    }
    let gate = Gate {
        folder,
        pid: active_owner(root)?,
    };
    gate.check()?;
    let observe = empty(&gate.folder.join("observe"))?;
    let offer = empty(&gate.folder.join("offer"))?;
    require(observe != offer)?;
    // Claim just one observation per process. Even an interrupted attempt
    // must not permit a second hint on a subsequent idle deadline.
    gate.write("started", &[])?;
    let before = lexift_platform::diagnostic_memory();
    let elapsed = if offer {
        let start = Instant::now();
        lexift_platform::optimize_diagnostic_heap().map_err(|_| Error::Runtime)?;
        start.elapsed().as_nanos()
    } else {
        0
    };
    let after = lexift_platform::diagnostic_memory();
    let measurement = serde_json::json!({
        "action":if offer {"offer"}else{"observe"},
        "duration_ns":elapsed, "before":before, "after":after
    });
    gate.write("counts.json", measurement.to_string().as_bytes())
}

pub(super) struct Gate {
    folder: PathBuf,
    pid: u32,
}

impl Gate {
    fn check(&self) -> Result<(), Error> {
        require(lexift_desktop_capture::is_fixture(self.pid) && safe_directory(&self.folder))
    }

    fn write(&self, name: &str, data: &[u8]) -> Result<(), Error> {
        self.check()?;
        let mut file = File::create_new(self.folder.join(name)).map_err(|_| Error::Cancelled)?;
        file.write_all(data).map_err(|_| Error::Cancelled)
    }

    pub(super) fn wait(
        &self,
        answer: &Result<String, Error>,
        cancel: &AtomicBool,
    ) -> Result<(), Error> {
        // Wait only after the real model has released its lock. Keep the
        // normal worker permit and original cancellation token throughout.
        if !matches!(answer, Ok(text) if text == "Morning light") {
            self.write("mismatch", &[])?;
            return Err(Error::Cancelled);
        }
        self.write("held", &[])?;
        let start = Instant::now();
        let mut seen = false;
        loop {
            self.check()?;
            if !seen && cancel.load(Ordering::Acquire) {
                self.write("cancelled", &[])?;
                seen = true;
            }
            if start.elapsed() >= Duration::from_secs(15) {
                self.write("timeout", &[])?;
                return Err(Error::Cancelled);
            }
            if empty(&self.folder.join("release"))? {
                let name = if cancel.load(Ordering::Acquire) {
                    "stale-return"
                } else {
                    "current-return"
                };
                return self.write(name, &[]);
            }
            std::thread::sleep(Duration::from_millis(16));
        }
    }
}

fn known_palette(image: &Image) -> bool {
    let chunks = image.pixels.as_chunks::<4>();
    image.bounds.pixel_bytes().ok() == Some(image.pixels.len())
        && chunks.1.is_empty()
        && chunks.0.iter().all(|p| *p == PAPER || COLORS.contains(p))
}

fn label(source: &Frozen, bounds: Region) -> bool {
    source.frames().iter().any(|frame| {
        let screen = frame.bounds();
        let width = 440 * frame.dpi() as i32 / 96;
        let height = (102 * frame.dpi() as i32 + 48) / 96;
        let left = screen.left + (screen.width() as i32 - width) / 2;
        let top = screen.top + (screen.height() as i32 - height) / 3;
        screen.contains_rect(bounds) && bounds == Region::new(left, top, left + width, top + height)
    })
}

pub(super) fn before(
    profile: Option<&Path>,
    id: u64,
    source: &Frozen,
    image: &Image,
) -> Result<Option<Gate>, Error> {
    let Some(root) = profile else { return Ok(None) };
    let dir = root.join(DIRECTORY);
    if matches!(dir.symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound) {
        return Ok(None);
    }
    let pid = active_owner(root)?;
    require(
        lexift_desktop_capture::is_fixture(pid) && safe_directory(&dir) && (1..=3).contains(&id),
    )?;
    let frames = source.frames();
    require(
        frames.len() == 2
            && [96, 120]
                .into_iter()
                .all(|d| frames.iter().any(|f| f.dpi() == d)),
    )?;
    let gate = Gate {
        folder: dir.join(id.to_string()),
        pid,
    };
    gate.check()?;
    let seam = empty(&dir.join("seam"))?;
    let gap = empty(&dir.join("gap"))?;
    let late = empty(&dir.join("late"))?;
    require([seam, gap, late].iter().filter(|&&v| v).count() == 1)?;
    if late {
        require(label(source, image.bounds))?;
        return Ok(Some(gate));
    }
    let size = (image.bounds.width(), image.bounds.height());
    let valid = if seam {
        matches!(size, (379, 113) | (113, 379))
    } else {
        matches!(size, (160, 112) | (112, 160))
    };
    require(
        id <= 2
            && valid
            && frames
                .iter()
                .all(|f| f.bounds().intersection(image.bounds).is_some()),
    )?;
    if !known_palette(image) {
        gate.write("unexpected-pixels", &[])?;
        return Err(Error::Cancelled);
    }
    // No observer-side redraw or screenshot. Encode exactly the same
    // straight RGBA array that is about to enter LocalOcr::recognize.
    gate.write("input.png", &image.png().map_err(|_| Error::Cancelled)?)?;
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_pixels_only_no_text_unknown_alpha_or_partial_data() {
        let mut image = Image::new(
            Region::new(0, 0, 5, 1),
            [COLORS.concat(), PAPER.to_vec()].concat(),
        )
        .unwrap();
        assert!(known_palette(&image));
        image.pixels[3] = 254;
        assert!(!known_palette(&image));
        image.pixels[3] = 255;
        image.pixels[4] ^= 1;
        assert!(!known_palette(&image));
        image.pixels[4] ^= 1;
        image.pixels.pop();
        assert!(!known_palette(&image));
        image.pixels.truncate(16);
        assert!(!known_palette(&image));
    }

    #[test]
    fn probe_scope_cannot_be_widened_to_a_different_launch() {
        let name = "oen96-1234567890abcdef1234567890abcdef";
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join("target/m3/profiles")
            .join(name);
        let pid = std::process::id().wrapping_add(1).max(1);
        let mut args = [
            "--test-profile",
            name,
            "--en",
            "--background",
            "--test-ocr-source",
            "1,10,11",
            "--test-translation-port",
            "40000",
        ]
        .map(str::to_owned);
        args[5] = format!("{pid},10,11");
        assert_eq!(owner(&root, &args), Some(pid));
        assert_eq!(owner(&root.join(name), &args), None);
        for (i, bad) in [
            (0, "--settings"),
            (1, ".."),
            (2, "--zh"),
            (3, "--live-clipboard"),
            (4, "--test-selection-source"),
            (5, "1,10,10"),
            (5, "1,10,11,12"),
            (5, "1,10,0"),
            (6, "--other"),
            (7, "65536"),
        ] {
            let mut changed = args.clone();
            changed[i] = bad.into();
            assert_eq!(owner(&root, &changed), None);
        }
    }
}
