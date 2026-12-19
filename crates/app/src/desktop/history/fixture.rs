//! Synthetic records for isolated test profiles only. No clipboard handles,
//! user input destinations, file paths from the command queue, or network.
use super::*;
use lexift_capture::{Image, Rect};
use lexift_history::images;
use lexift_picture::{Document, Origin};
use std::{fs, io::Write, path::Path};

fn plain(path: &Path, dir: bool) -> bool {
    let Ok(meta) = path.symlink_metadata() else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.is_symlink()
        && if dir {
            meta.is_dir()
        } else {
            meta.is_file() && meta.len() < 32
        }
}
fn marker(root: &Path, name: &str, expected: &str) -> bool {
    let path = root.join(name);
    root.is_absolute()
        && plain(root, true)
        && plain(&path, false)
        && fs::read_to_string(path).is_ok_and(|s| s.trim() == expected)
}
pub(super) fn seed(service: &Service, root: &Path) -> Result<(), Failure> {
    if !marker(root, "history-fixture", "text")
        || root.join("history/clipboard-history.dat").exists()
    {
        return Ok(());
    }
    for i in 1..=11 {
        service
            .insert_sample(i, format!("Fixture {i}"))
            .map_err(failure)?;
    }
    service
        .insert_sample(
            12,
            "  Morning light\r\n早上好，世界。\r\n아침 햇살  ".into(),
        )
        .map_err(failure)?;
    service.flush().map_err(failure)
}
fn record(root: &Path, name: &str, data: &[u8]) -> Result<(), Failure> {
    if !root.is_absolute() || !plain(root, true) {
        return Err(Failure::Unavailable);
    }
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(root.join(name))
        .map_err(|_| Failure::Storage)?;
    file.write_all(data)
        .and_then(|_| file.sync_all())
        .map_err(|_| Failure::Storage)
}
pub(super) fn transfer(
    root: Option<&Path>,
    action: native::Action,
    item: &lexift_history::clipboard::Entry,
    cancel: &AtomicBool,
) -> Result<(), Failure> {
    let root = root.ok_or(Failure::Unavailable)?;
    if !marker(root, "history-fixture", "text") {
        return Err(Failure::Unavailable);
    }
    let target = native::Transfer::simulated(action, marker(root, "history-target", "writable"));
    let digest = target.simulated_digest(item, cancel).map_err(failure)?;
    let name = if action == native::Action::Copy {
        "history-copy.sha256"
    } else {
        "history-paste.sha256"
    };
    record(root, name, &digest)
}
pub(super) fn copied(root: Option<&Path>, png: &[u8]) -> Result<(), Failure> {
    let root = root.ok_or(Failure::Unavailable)?;
    if !marker(root, "history-fixture", "images") {
        return Err(Failure::Unavailable);
    }
    record(root, "history-copy.png", png)
}

pub(super) fn image_limit(root: &Path) -> Option<usize> {
    marker(root, "history-fixture", "image-budget").then_some(2 * 1024 * 1024)
}

pub(super) fn images(root: &Path) -> Vec<images::Prepared> {
    let capacity = marker(root, "history-fixture", "image-list");
    if !capacity && !marker(root, "history-fixture", "images") {
        return vec![];
    }
    let live = AtomicBool::new(false);
    let mut items = Vec::new();
    for (kind, origin, w, h) in [
        (images::Kind::Imported, Origin::File, 360, 320),
        (images::Kind::LongImage, Origin::LongCapture, 250, 730),
        (images::Kind::Screenshot, Origin::Screenshot, 480, 286),
    ] {
        let mut pixels = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let rgba = if x < 8 {
                    [244, 97, 133, 128]
                } else if (x - w / 2) * (x - w / 2) + (y - h / 2) * (y - h / 2) < 28 * 28 {
                    [88, 180, 214, 0]
                } else if (x / 24 + y / 24) % 2 == 0 {
                    [101, 69, 187, 255]
                } else {
                    [225, 213, 255, 255]
                };
                pixels.extend_from_slice(&rgba);
            }
        }
        let Ok(output) = Image::new(Rect::new(0, 0, w, h), pixels) else {
            return vec![];
        };
        let Ok(doc) = Document::from_image(output.clone(), origin) else {
            return vec![];
        };
        let Ok(ready) = images::Prepared::new(kind, doc.snapshot(), Arc::new(output), false, &live)
        else {
            return vec![];
        };
        items.push(ready);
    }
    if capacity {
        // Logical origins may share immutable pixels. Cross the real item
        // limit without needing a separate backing store for each row.
        items.iter().cycle().take(23).cloned().collect()
    } else {
        items
    }
}
