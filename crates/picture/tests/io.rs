use lexift_picture::{
    Document, Error, Image, ImageFormat as F, MAX_ENCODED_BYTES, Rect, SaveTarget, decode, encode,
    inspect,
};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

fn isolated(name: &str) -> PathBuf {
    let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/m12/io");
    fs::create_dir_all(&parent).unwrap();
    let dir = parent.join(format!(
        "{name}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    dir
}
fn image() -> Image {
    let mut pixels = Vec::new();
    for y in 0..17u8 {
        for x in 0..31u8 {
            pixels.extend_from_slice(&[
                x * 7,
                y * 13,
                (x + y) * 5,
                if x < 5 {
                    0
                } else if x < 10 {
                    128
                } else {
                    255
                },
            ]);
        }
    }
    Image::new(Rect::new(0, 0, 31, 17), pixels).unwrap()
}
fn exif(jpeg: &[u8], orientation: u8) -> Vec<u8> {
    let mut app = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
    app.extend_from_slice(&[orientation, 0, 0, 0, 0, 0, 0, 0]);
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[255, 225]);
    out.extend_from_slice(&((app.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(&app);
    out.extend_from_slice(&jpeg[2..]);
    out
}
fn read(img: &Image, x: usize, y: usize) -> [u8; 4] {
    let i = (y * img.width() as usize + x) * 4;
    img.pixels[i..i + 4].try_into().unwrap()
}
#[test]
fn jpeg_orientation_uses_integer_source_pixels_for_all_eight_tags() {
    let c = AtomicBool::new(false);
    let file = encode(&image(), F::Jpeg, &c).unwrap();
    let reference = decode(&file, &c).unwrap();
    for orientation in 1..=8 {
        let data = exif(&file, orientation);
        let result = decode(&data, &c).unwrap();
        assert_eq!(inspect(&data, &c).unwrap().orientation, orientation);
        assert_eq!(
            (result.width(), result.height()),
            if orientation < 5 { (31, 17) } else { (17, 31) }
        );
        for y in 0..result.height() as usize {
            for x in 0..result.width() as usize {
                let (a, b) = match orientation {
                    2 => (30 - x, y),
                    3 => (30 - x, 16 - y),
                    4 => (x, 16 - y),
                    5 => (y, x),
                    6 => (y, 16 - x),
                    7 => (30 - y, 16 - x),
                    8 => (30 - y, x),
                    _ => (x, y),
                };
                assert_eq!(
                    read(&result, x, y),
                    read(&reference, a, b),
                    "{orientation} ({x},{y})"
                );
            }
        }
    }
}
#[test]
fn import_validates_encoding_limits_and_cancellation_independently_of_name() {
    let c = AtomicBool::new(false);
    let folder = isolated("format");
    let path = folder.join("known-wrong.jpg");
    let png = encode(&image(), F::Png, &c).unwrap();
    fs::write(&path, &png).unwrap();
    let imported = Document::open(&path, &c).unwrap();
    assert!(imported.target().is_none());
    assert_eq!(imported.snapshot().render(&c).unwrap(), image());
    assert!(matches!(decode(&[], &c), Err(Error::Corrupt)));
    assert!(matches!(
        decode(b"not an image", &c),
        Err(Error::Unsupported)
    ));
    assert!(decode(&png[..png.len() / 2], &c).is_err());
    let mut invalid = png.clone();
    invalid[16..20].copy_from_slice(&40_000_001u32.to_be_bytes());
    assert_eq!(inspect(&invalid, &c), Err(Error::TooLarge));
    let oversize = folder.join("oversize.png");
    let file = File::create_new(&oversize).unwrap();
    file.set_len(MAX_ENCODED_BYTES as u64 + 1).unwrap();
    drop(file);
    assert!(matches!(
        Document::open(&oversize, &c),
        Err(Error::TooLarge)
    ));
    // This is a synthetic sparse test input. Do not retain a 160 MB fixture.
    fs::remove_file(oversize).unwrap();
    c.store(true, Ordering::Release);
    assert!(matches!(decode(&png, &c), Err(Error::Cancelled)));
    assert!(matches!(Document::open(&path, &c), Err(Error::Cancelled)));
    assert!(matches!(
        encode(&image(), F::Jpeg, &c),
        Err(Error::Cancelled)
    ));
}
#[test]
fn failed_overwrite_and_late_destination_preserve_the_other_writer() {
    let folder = isolated("collision");
    let path = folder.join("合成 图.png");
    let c = AtomicBool::new(false);
    let data = image();
    let target = SaveTarget::new_file(&path, F::Png).unwrap();
    let pending = target.prepare(&data, &c).unwrap();
    fs::write(&path, b"external").unwrap();
    assert!(matches!(pending.publish(&c), Err(Error::Conflict)));
    assert_eq!(fs::read(&path).unwrap(), b"external");
    assert!(matches!(
        SaveTarget::new_file(&path, F::Png),
        Err(Error::Conflict)
    ));
    let target = SaveTarget::confirmed(&path, F::Png, &c).unwrap();
    let pending = target.prepare(&data, &c).unwrap();
    fs::write(&path, b"replaced").unwrap();
    assert!(matches!(pending.publish(&c), Err(Error::Conflict)));
    assert_eq!(fs::read(&path).unwrap(), b"replaced");
    let target = SaveTarget::confirmed(&path, F::Png, &c).unwrap();
    let pending = target.prepare(&data, &c).unwrap();
    drop(pending);
    assert_eq!(fs::read(&path).unwrap(), b"replaced");
    let pending = target.prepare(&data, &c).unwrap();
    c.store(true, Ordering::Release);
    assert!(matches!(pending.publish(&c), Err(Error::Cancelled)));
    assert_eq!(fs::read(&path).unwrap(), b"replaced");
    c.store(false, Ordering::Release);
    let lock = File::open(&path).unwrap();
    lock.try_lock().unwrap();
    assert!(matches!(target.save(&data, &c), Err(Error::Busy)));
    drop(lock);
    let next = target.save(&data, &c).unwrap();
    assert!(next.is_replace());
    assert_eq!(decode(&fs::read(&path).unwrap(), &c).unwrap(), data);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
}
#[test]
#[cfg(windows)]
fn an_identical_replacement_does_not_inherit_the_overwrite_decision() {
    use std::io::Write;

    let directory = isolated("identity");
    let path = directory.join("同名.png");
    let stop = AtomicBool::new(false);
    let source = image();
    let target = SaveTarget::new_file(&path, F::Png)
        .unwrap()
        .save(&source, &stop)
        .unwrap();
    // A successful save returns a usable target, including the identity
    // of the newly published allocation.
    let next = target.save(&source, &stop).unwrap();
    let prior = fs::read(&path).unwrap();
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    let pending = next.prepare(&source, &stop).unwrap();
    fs::rename(&path, directory.join("kept.png")).unwrap();
    let mut replacement = File::create_new(&path).unwrap();
    replacement.write_all(&prior).unwrap();
    replacement.set_modified(time).unwrap();
    drop(replacement);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), time);
    assert!(matches!(pending.publish(&stop), Err(Error::Conflict)));
    assert_eq!(fs::read(&path).unwrap(), prior);
    assert_eq!(directory.read_dir().unwrap().count(), 2);
}

#[test]
#[cfg(windows)]
fn externally_replaced_staging_is_never_read_as_our_export_or_removed() {
    let directory = isolated("staged");
    let path = directory.join("output.png");
    let stop = AtomicBool::new(false);
    let target = SaveTarget::new_file(&path, F::Png).unwrap();
    let pending = target.prepare(&image(), &stop).unwrap();
    let staged = directory
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(staged.extension().unwrap(), "part");
    let retained = directory.join("retained.png");
    fs::rename(&staged, &retained).unwrap();
    fs::write(&staged, b"outside").unwrap();
    assert!(matches!(pending.publish(&stop), Err(Error::Conflict)));
    assert_eq!(fs::read(&staged).unwrap(), b"outside");
    assert!(!path.exists());
    assert_eq!(
        decode(&fs::read(retained).unwrap(), &stop).unwrap(),
        image()
    );
    assert_eq!(directory.read_dir().unwrap().count(), 2);
}

#[test]
fn original_version_is_checked_and_only_successful_exports_change_the_next_target() {
    let folder = isolated("save-as");
    let c = AtomicBool::new(false);
    let start = SaveTarget::new_file(folder.join("sample"), F::Png)
        .unwrap()
        .save(&image(), &c)
        .unwrap();
    let mut doc = Document::open(start.path(), &c).unwrap();
    let first = doc.snapshot();
    let copies = SaveTarget::new_file(folder.join("copy.JPEG"), F::Jpeg).unwrap();
    let saved = first.save(&copies, &c).unwrap();
    assert!(doc.accept_save(&first, saved));
    assert_eq!(doc.target().unwrap().path(), copies.path());
    assert_eq!(doc.target().unwrap().format(), F::Jpeg);
    assert_eq!(
        decode(&fs::read(start.path()).unwrap(), &c).unwrap(),
        image()
    );
    doc.color(lexift_picture::image_color::Action::Invert);
    assert!(!doc.accept_save(&first, start));
    assert_eq!(doc.target().unwrap().path(), copies.path());
    assert!(matches!(
        SaveTarget::new_file(folder.join("CON.png"), F::Png),
        Err(Error::InvalidName)
    ));
    assert!(matches!(
        SaveTarget::new_file(folder.join("abc.png"), F::Jpeg),
        Err(Error::InvalidName)
    ));
    assert_eq!(F::Jpeg.switch("合成图.PNG").as_deref(), Some("合成图.jpg"));
}
