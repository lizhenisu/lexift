use super::*;
use std::fs;

fn directory() -> tempfile::TempDir {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/m6/export-tests");
    fs::create_dir_all(&root).unwrap();
    tempfile::tempdir_in(root).unwrap()
}

fn image() -> Vec<u8> {
    let mut output = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut output, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&[244, 97, 133, 128, 22, 14, 9, 0])
            .unwrap();
    }
    output
}

fn save(path: &Path, approved: Option<Stamp>) -> Result<(), Error> {
    Target::new(path.to_owned(), approved)?.publish(&image(), &Cancellation::default(), || true)
}

#[test]
fn publish_unicode_name_and_replace_only_confirmed_file() {
    let root = directory();
    let name = root.path().join("影像 01.PNG");
    save(&name, None).unwrap();
    assert_eq!(fs::read(&name).unwrap(), image());
    fs::write(&name, b"old").unwrap();
    assert_eq!(save(&name, None), Err(Error::Conflict));
    assert_eq!(fs::read(&name).unwrap(), b"old");
    save(&name, Some(observe(&name).unwrap())).unwrap();
    assert_eq!(fs::read(&name).unwrap(), image());
    assert_eq!(root.path().read_dir().unwrap().count(), 1);
}

#[test]
fn locked_changed_or_removed_file_survives_the_attempt() {
    let root = directory();
    let name = root.path().join("test.png");
    fs::write(&name, b"old").unwrap();
    let approved = observe(&name).unwrap();
    let guard = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&name)
        .unwrap();
    assert_eq!(save(&name, Some(approved)), Err(Error::Locked));
    drop(guard);
    fs::write(&name, b"newer contents").unwrap();
    assert_eq!(save(&name, Some(approved)), Err(Error::Conflict));
    assert_eq!(fs::read(&name).unwrap(), b"newer contents");
    let before = observe(&name).unwrap();
    fs::rename(&name, root.path().join("moved.png")).unwrap();
    fs::write(&name, b"newer contents").unwrap();
    assert_eq!(save(&name, Some(before)), Err(Error::Conflict));
    fs::remove_file(&name).unwrap();
    assert_eq!(save(&name, Some(before)), Err(Error::Conflict));
    assert!(!name.exists());
    assert_eq!(root.path().read_dir().unwrap().count(), 1);
}

#[test]
fn stale_owner_and_interrupted_writes_clean_up_staging_files() {
    let root = directory();
    let name = root.path().join("test.png");
    let token = Cancellation::default();
    let calls = std::cell::Cell::new(0);
    let result = Target::new(name.clone(), None)
        .unwrap()
        .publish(&image(), &token, || {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                token.cancel();
            }
            true
        });
    assert_eq!(result, Err(Error::Cancelled));
    let old = Target::new(name.clone(), None).unwrap();
    assert_eq!(
        old.publish(&image(), &Cancellation::default(), || false),
        Err(Error::Stale)
    );
    let bad = Target::new(name, None).unwrap();
    assert_eq!(
        bad.publish(&[], &Cancellation::default(), || true),
        Err(Error::InvalidData)
    );
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}

#[test]
fn racing_first_writers_publish_exactly_once() {
    let root = directory();
    let name = root.path().join("new.png");
    let barrier = std::sync::Barrier::new(2);
    let publish = || {
        let target = Target::new(name.clone(), None).unwrap();
        barrier.wait();
        target.publish(&image(), &Cancellation::default(), || true)
    };
    let results = std::thread::scope(|scope| {
        let other = scope.spawn(publish);
        [publish(), other.join().unwrap()]
    });
    assert!(results.contains(&Ok(())));
    assert!(results.contains(&Err(Error::Conflict)));
    assert_eq!(fs::read(&name).unwrap(), image());
    assert_eq!(root.path().read_dir().unwrap().count(), 1);
}

#[test]
fn cancellation_at_final_check_protects_approved_contents() {
    let root = directory();
    let name = root.path().join("existing.png");
    fs::write(&name, b"original").unwrap();
    let approved = observe(&name).unwrap();
    let target = Target::new(name.clone(), Some(approved)).unwrap();
    let token = Cancellation::default();
    let calls = std::cell::Cell::new(0);
    let result = target.publish(&image(), &token, || {
        calls.set(calls.get() + 1);
        if calls.get() == 4 {
            token.cancel();
        }
        true
    });
    assert_eq!(result, Err(Error::Cancelled));
    assert_eq!(fs::read(&name).unwrap(), b"original");
    assert_eq!(root.path().read_dir().unwrap().count(), 1);
}
