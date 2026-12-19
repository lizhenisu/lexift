use super::{Error, Target};
use lexift_capture::{Image, Rect};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::AtomicBool,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

fn directory(name: &str) -> PathBuf {
    let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/m10/style/publications");
    fs::create_dir_all(&parent).unwrap();
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let folder = parent.join(format!("{name}-{}-{unique}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    folder
}

fn sample(value: u8) -> Image {
    Image::new(
        Rect::new(-18, -21, -16, -20),
        vec![value, 20, 11, 128, 37, 19, 40, 0],
    )
    .unwrap()
}

#[test]
fn a_competing_first_writer_keeps_the_chosen_name_and_quick_save_uses_the_next_suffix() {
    let folder = directory("race");
    let first = folder.join("图 2.0-20261216-080000-001.png");
    let second = folder.join("图 2.0-20261216-080000-001-2.png");
    let call = Cell::new(0);
    let image = sample(44);
    let cancel = AtomicBool::new(false);
    let status = Target::publish_unique(
        &folder,
        "图 2.0-20261216-080000-001.png".into(),
        &image,
        &cancel,
        || {
            call.set(call.get() + 1);
            if call.get() == 2 {
                // The export is staged but not yet committed.
                assert!(!first.exists());
                fs::write(&first, b"separate writer").unwrap();
            }
            true
        },
    );
    assert_eq!(status, Ok(()));
    assert_eq!(fs::read(first).unwrap(), b"separate writer");
    let decoded = lexift_picture::decode(&fs::read(second).unwrap(), &cancel).unwrap();
    assert_eq!(decoded.pixels, image.pixels);
    assert_eq!(folder.read_dir().unwrap().count(), 2);
}

#[test]
fn two_frozen_results_with_the_same_timestamp_publish_distinct_lossless_images() {
    let folder = directory("simultaneous");
    let (a_tx, a_rx) = sync_channel(1);
    let (b_tx, b_rx) = sync_channel(1);
    let cancel = AtomicBool::new(false);
    let publish = |value, tx: SyncSender<()>, rx: Receiver<()>| {
        let call = Cell::new(0);
        Target::publish_unique(&folder, "stamp.png".into(), &sample(value), &cancel, || {
            call.set(call.get() + 1);
            if call.get() == 2 {
                tx.try_send(()).unwrap();
                rx.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            true
        })
    };
    std::thread::scope(|scope| {
        let other = scope.spawn(move || publish(13, a_tx, b_rx));
        assert_eq!(publish(27, b_tx, a_rx), Ok(()));
        assert_eq!(other.join().unwrap(), Ok(()));
    });
    let mut colors = ["stamp.png", "stamp-2.png"].map(|name| {
        let bytes = fs::read(folder.join(name)).unwrap();
        let decoded = lexift_picture::decode(&bytes, &cancel).unwrap();
        let original = sample(decoded.pixels[0]);
        assert_eq!(decoded.pixels, original.pixels);
        decoded.pixels[0]
    });
    colors.sort_unstable();
    assert_eq!(colors, [13, 27]);
    assert_eq!(folder.read_dir().unwrap().count(), 2);
}

#[test]
fn a_full_collision_range_and_retired_work_never_leave_a_partial_or_overwrite_a_file() {
    let folder = directory("limit");
    let names: Vec<_> = (1..=100)
        .map(|index| {
            if index == 1 {
                "fixed.png".to_owned()
            } else {
                format!("fixed-{index}.png")
            }
        })
        .collect();
    for name in &names {
        fs::write(folder.join(name), name.as_bytes()).unwrap();
    }
    let stop = AtomicBool::new(false);
    let image = sample(14);
    assert_eq!(
        Target::publish_unique(&folder, "fixed.png".into(), &image, &stop, || true),
        Err(Error::File)
    );
    let active = Cell::new(true);
    assert_eq!(
        Target::publish_unique(&folder, "cancel.png".into(), &image, &stop, || active
            .replace(false)),
        Err(Error::Stale)
    );
    assert_eq!(folder.read_dir().unwrap().count(), names.len());
    for name in names {
        assert_eq!(fs::read(folder.join(&name)).unwrap(), name.as_bytes());
    }
}
