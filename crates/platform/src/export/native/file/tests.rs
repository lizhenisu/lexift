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

fn stage(root: &Path, bytes: &[u8]) -> Staging {
    let temp = Staging::new(root, ".part").unwrap();
    let mut writer = temp.writer().unwrap();
    writer.write_all(bytes).unwrap();
    writer.sync_all().unwrap();
    assert!(temp.writer().is_err());
    drop(writer);
    temp
}

#[test]
fn a_pinned_export_directory_cannot_be_renamed_until_the_operation_retires() {
    let container = directory();
    let path = container.path().join("pinned");
    let outside = container.path().join("moved");
    fs::create_dir(&path).unwrap();
    let lease = pin_directory(&path).unwrap();
    assert!(
        fs::rename(&path, &outside).is_err(),
        "directory was not pinned"
    );
    assert!(path.is_dir() && !outside.exists());
    drop(lease);
    fs::rename(&path, &outside).unwrap();
    assert!(!path.exists() && outside.is_dir());
}

#[test]
fn retained_publication_matches_the_next_open_and_guards_the_final_name() {
    let folder = directory();
    let root = folder.path();
    let target = root.join("history.dat");
    let mut previous = None;
    for _ in 0..4 {
        let mut pending = stage(root, b"same bytes")
            .lock(&target, previous.is_some())
            .unwrap();
        let existing = pending
            .existing()
            .map(|file| FileIdentity::read(file).unwrap());
        assert!(existing == previous);
        let committed = pending.publish_retained(&false.into()).unwrap();
        let current = FileIdentity::read(&committed).unwrap();
        assert!(previous != Some(current));
        assert!(fs::rename(&target, root.join("moved")).is_err());
        drop(committed);
        let fresh = fs::File::open(&target).unwrap();
        assert!(FileIdentity::read(&fresh).unwrap() == current);
        previous = Some(current);
    }
    assert_eq!(root.read_dir().unwrap().count(), 1);
}

#[test]
fn worker_output_rolls_back_cancellation_and_preserves_a_late_destination() {
    let folder = directory();
    let root = folder.path();
    let target = root.join("合成结果.png");
    let first = stage(root, b"one").lock(&target, false).unwrap();
    assert_eq!(first.publish(&true.into()), Err(Error::Cancelled));
    assert_eq!(root.read_dir().unwrap().count(), 0);
    let second = stage(root, b"two").lock(&target, false).unwrap();
    fs::write(&target, b"late").unwrap();
    assert_eq!(second.publish(&false.into()), Err(Error::Conflict));
    assert_eq!(fs::read(&target).unwrap(), b"late");
    let mut replace = stage(root, b"three").lock(&target, true).unwrap();
    assert_eq!(replace.existing().unwrap().metadata().unwrap().len(), 4);
    assert_eq!(replace.source().metadata().unwrap().len(), 5);
    replace.publish(&false.into()).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"three");
    assert_eq!(root.read_dir().unwrap().count(), 1);
}

#[test]
fn a_replaced_temporary_file_cannot_be_published_truncated_or_deleted() {
    let folder = directory();
    let root = folder.path();
    let incoming = stage(root, b"original");
    let replacement = incoming.path().to_path_buf();
    let moved = root.join("moved");
    fs::rename(&replacement, &moved).unwrap();
    fs::write(&replacement, b"unrelated").unwrap();
    assert!(matches!(incoming.writer(), Err(Error::Conflict)));
    assert!(matches!(
        incoming.lock(&root.join("name.png"), false),
        Err(Error::Conflict)
    ));
    assert_eq!(fs::read(&replacement).unwrap(), b"unrelated");
    assert_eq!(fs::read(&moved).unwrap(), b"original");
    assert_eq!(root.read_dir().unwrap().count(), 2);
}

#[test]
fn path_encoders_can_reopen_the_original_before_a_guard_denies_another_writer() {
    let folder = directory();
    let root = folder.path();
    let target = root.join("media.mp4");
    let incoming = Staging::new(root, ".tmp.mp4").unwrap();
    let path = incoming.path().to_path_buf();
    let mut encoder = OpenOptions::new()
        .write(true)
        .truncate(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    encoder.write_all(b"payload").unwrap();
    drop(encoder);
    let lock = incoming
        .lock_with(&target, false, || {
            assert!(OpenOptions::new().write(true).open(&path).is_err());
            assert!(fs::remove_file(&path).is_err());
        })
        .unwrap();
    lock.publish(&false.into()).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"payload");
    assert!(!path.exists());
    let outsider = directory();
    let temp = stage(root, b"cancel");
    assert!(matches!(
        temp.lock(&outsider.path().join("out.mp4"), false),
        Err(Error::Permission)
    ));
    assert_eq!(root.read_dir().unwrap().count(), 1);
}

fn save(path: &Path, approved: Option<Stamp>) -> Result<(), Error> {
    Target::new(path.to_owned(), approved)?.publish(&image(), &Cancellation::default(), || true)
}

#[test]
fn long_names_are_normalized_before_verbatim_conversion() {
    let path = |value: &str| String::from_utf16(&rename_name(Path::new(value)).unwrap()).unwrap();
    let name = "文".repeat(128);
    let plain = format!(r"C:\{name}\{name}\out.png");
    let explicit = format!(r"\\?\{plain}");
    assert_eq!(path(&plain), explicit);
    assert_eq!(path(&explicit), explicit);
    assert_eq!(path(&format!("C:/{name}/skip/../{name}/out.png")), explicit);
    // Name conversion only. Never open or query a network directory.
    let unc = format!(r"\\example.invalid\share\{name}\{name}\out.png");
    let explicit_unc = format!(r"\\?\UNC\{}", &unc[2..]);
    assert_eq!(path(&unc), explicit_unc);
    assert_eq!(path(&explicit_unc), explicit_unc);
    let short = format!(r"C:\{name}\{}", "a".repeat(127));
    assert_eq!(short.encode_utf16().count(), 259);
    assert_eq!(path(&short), short);
    assert_eq!(path(&format!("{short}a")), format!(r"\\?\{short}a"));
    for invalid in [
        "x.png",
        "C:\\forbidden\0.png",
        &format!(r"C:\{}", "x".repeat(32766)),
    ] {
        assert_eq!(rename_name(Path::new(invalid)), Err(Error::Permission));
    }
}

#[test]
fn long_unicode_paths_support_dialog_and_worker_publication_without_losing_the_original() {
    let root = directory();
    let mut nested = root.path().to_path_buf();
    for _ in 0..5 {
        nested.push("测试-报表-2026-12-19-导出文件-".repeat(3));
    }
    fs::create_dir_all(&nested).unwrap();
    let extended = nested.canonicalize().unwrap();
    let plain = std::path::absolute(&nested).unwrap();
    for (index, path) in [plain, extended].into_iter().enumerate() {
        assert!(path.as_os_str().encode_wide().count() > 320);
        let name = path.join(format!("第 {index} 份 📄.png"));
        save(&name, None).unwrap();
        assert_eq!(fs::read(&name).unwrap(), image());
        let stale = observe(&name).unwrap();
        let first = stage(&path, b"cancel").lock(&name, true).unwrap();
        assert_eq!(first.publish(&true.into()), Err(Error::Cancelled));
        assert_eq!(fs::read(&name).unwrap(), image());
        let second = stage(&path, b"replaced").lock(&name, true).unwrap();
        second.publish(&false.into()).unwrap();
        assert_eq!(save(&name, Some(stale)), Err(Error::Conflict));
        assert_eq!(fs::read(&name).unwrap(), b"replaced");
        save(&name, Some(observe(&name).unwrap())).unwrap();
        assert_eq!(fs::read(&name).unwrap(), image());
        assert_eq!(path.read_dir().unwrap().count(), index + 1);
    }
    root.close().unwrap();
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
