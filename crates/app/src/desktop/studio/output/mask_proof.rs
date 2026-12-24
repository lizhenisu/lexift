//! Restricted native test witness. The observer receives no detector pixels,
//! only the digest. The independent reference is the confirmed shape's spans.
use super::{Action, Failure, Hub, Image, Output, Profile, Request, Result, Shape};
use lexift_capture::{Mask, Rect};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{ErrorKind, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const DIRECTORY: &str = "mask-ocr-proof";
const CASES: [&str; 8] = [
    "hole", "bare", "cancel", "blocked", "copy", "view", "undo", "retire",
];

pub(super) struct Snapshot {
    root: PathBuf,
    history: [u64; 5],
}

pub(super) fn snapshot(profile: &Profile, studio: &Hub) -> Option<Snapshot> {
    if !profile.test_selection || profile.live_clipboard {
        return None;
    }
    let images = studio.images.entries();
    let ticket = images.first().map(|entry| entry.ticket());
    Some(Snapshot {
        root: profile.evidence.clone()?,
        history: [
            studio.regions.region_count() as u64,
            studio.regions.frame_count() as u64,
            images.len() as u64,
            ticket.map_or(0, |t| t.origin().value()),
            ticket.map_or(0, |t| t.version()),
        ],
    })
}

fn check(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(Failure::Pixels)
}

fn safe(path: &Path) -> bool {
    path.ancestors().take(9).all(|p| {
        p.symlink_metadata()
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
    })
}

fn exists(path: &Path, directory: bool) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(m) => {
            check(
                m.file_attributes() & 0x400 == 0
                    && if directory {
                        m.is_dir()
                    } else {
                        m.is_file() && m.len() == 0
                    },
            )?;
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Failure::Pixels),
    }
}

fn source(root: &Path, args: &[String]) -> Option<u32> {
    let name = root.file_name()?.to_str()?;
    let (lang, nonce) = name.split_once('-')?;
    let language = match lang {
        "oen96" => "--en",
        "ozh96" => "--zh",
        _ => return None,
    };
    let profiles = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)?
        .join("target/m3/profiles");
    if profiles.join(name) != root
        || nonce.len() != 32
        || !nonce
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || args.len() != 6
        || args[0] != "--test-profile"
        || args[1] != name
        || args[2] != language
        || args[3] != "--background"
        || args[4] != "--test-ocr-source"
    {
        return None;
    }
    let mut values = args[5].split(',');
    let pid = values.next()?.parse::<u32>().ok()?;
    let a = values.next()?.parse::<isize>().ok()?;
    let b = values.next()?.parse::<isize>().ok()?;
    (pid != 0 && pid != std::process::id() && a != 0 && b != 0 && a != b && values.next().is_none())
        .then_some(pid)
}

fn coverage(bounds: Rect, mask: &Mask) -> Result<Vec<u8>> {
    let size = bounds.pixel_bytes().map_err(|_| Failure::Pixels)? / 4;
    check(size <= 8_388_608)?;
    let mut bytes = vec![0u8; size];
    let mut paint = |clip: Rect, alpha| {
        if let Some(rect) = clip.intersection(bounds) {
            for y in rect.top..rect.bottom {
                let start = (y - bounds.top) as usize * bounds.width() as usize
                    + (rect.left - bounds.left) as usize;
                bytes[start..start + rect.width() as usize].fill(alpha);
            }
        }
    };
    for &part in mask.parts_arc().iter() {
        paint(part, 255);
    }
    for (edge, alpha) in mask.partial_coverage() {
        paint(edge, alpha);
    }
    Ok(bytes)
}

struct Slot {
    pid: u32,
    path: PathBuf,
    case: &'static str,
}

impl Slot {
    fn open(root: &Path, pid: u32) -> Result<Self> {
        check(safe(root) && lexift_desktop_capture::is_fixture(pid))?;
        let mut next = None;
        for case in CASES {
            let path = root.join(case);
            if exists(&path, true)? && !exists(&path.join("started"), false)? {
                check(next.is_none())?;
                next = Some(Self { pid, path, case });
            }
        }
        let slot = next.ok_or(Failure::Pixels)?;
        slot.write("started", &[])?;
        Ok(slot)
    }

    fn write(&self, leaf: &str, bytes: &[u8]) -> Result<()> {
        check(safe(&self.path) && lexift_desktop_capture::is_fixture(self.pid))?;
        let mut file = File::create_new(self.path.join(leaf)).map_err(|_| Failure::Pixels)?;
        file.write_all(bytes).map_err(|_| Failure::Pixels)
    }

    fn delay(&self, cancelled: &AtomicBool) -> Result<()> {
        self.write("held", &[])?;
        let start = Instant::now();
        let mut seen = false;
        loop {
            check(safe(&self.path) && lexift_desktop_capture::is_fixture(self.pid))?;
            if !seen && cancelled.load(Ordering::Acquire) {
                self.write("cancelled", &[])?;
                seen = true;
            }
            if exists(&self.path.join("release"), false)? {
                check(seen)?;
                return self.write("returning", &[]);
            }
            if start.elapsed() > Duration::from_secs(15) {
                self.write("timeout", &[])?;
                return Err(Failure::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(16));
        }
    }
}

pub(super) fn run(
    request: &Request,
    output: &Output,
    picture: &Image,
    recognize: impl FnOnce() -> std::result::Result<String, lexift_ocr::Error>,
) -> Result<String> {
    let Some(snapshot) = &request.mask_probe else {
        return recognize().map_err(Failure::Ocr);
    };
    let dir = snapshot.root.join(DIRECTORY);
    if !exists(&dir, true)? {
        return recognize().map_err(Failure::Ocr);
    }
    let args = std::env::args_os()
        .skip(1)
        .take(7)
        .map(|s| s.into_string())
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| Failure::Pixels)?;
    let pid = source(&snapshot.root, &args).ok_or(Failure::Pixels)?;
    check(safe(&dir) && lexift_desktop_capture::is_fixture(pid))?;
    let mask = output.mask().ok_or(Failure::Pixels)?;
    let bounds = picture.bounds;
    let frames = output.frozen().frames();
    let frame = frames
        .iter()
        .find(|frame| frame.bounds().contains_rect(bounds))
        .ok_or(Failure::Pixels)?;
    let dpi = frame.dpi();
    check(
        frames.len() == 2
            && [96, 120]
                .iter()
                .all(|d| frames.iter().any(|f| f.dpi() == *d)),
    )?;
    let shape = match request.shape {
        Shape::Polygon => "polygon",
        Shape::Freehand => "freehand",
        Shape::Windows => "windows",
        Shape::Rectangle => return Err(Failure::Pixels),
    };
    let slot = Slot::open(&dir.join(dpi.to_string()).join(shape), pid)?;
    let case = slot.case;
    check((request.action == Action::Recognize) == (case == "view"))?;
    let alpha = coverage(bounds, &mask)?;
    let (pixels, tail) = picture.pixels.as_chunks::<4>();
    check(tail.is_empty() && pixels.iter().map(|p| p[3]).eq(alpha.iter().copied()))?;
    if matches!(case, "hole" | "bare") {
        slot.write("coverage.bin", &alpha)?;
    }
    let alpha_digest = format!("{:x}", Sha256::digest(&alpha));
    drop(alpha);
    let (answer, seen) = lexift_ocr::observer::measure(recognize).ok_or(Failure::Pixels)?;
    let valid = if case == "hole" {
        matches!(&answer, Err(lexift_ocr::Error::NoText))
            || matches!(&answer, Ok(v) if v.trim().is_empty())
    } else {
        matches!(&answer, Ok(v) if v == "Morning light")
    };
    let data = serde_json::json!({
        "case":case, "dpi":dpi, "shape":shape, "history":snapshot.history,
        "annotation_count":request.session.objects.len(), "correct_text":valid,
        "width":bounds.width(), "height":bounds.height(),
        "x":bounds.left - frame.bounds().left, "y":bounds.top - frame.bounds().top,
        "alpha":alpha_digest, "detector":seen.sha256, "strips":seen.strips,
    });
    slot.write("observation.json", data.to_string().as_bytes())?;
    if matches!(case, "cancel" | "retire") {
        check(valid)?;
        slot.delay(output.cancelled())?;
    }
    // Even on cancellation, return the actual, already-recognized answer.
    // Request::active and the normal transaction owner decide its disposition.
    answer.map_err(Failure::Ocr)
}
