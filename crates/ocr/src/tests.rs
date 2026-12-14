use super::*;
use std::fs;

#[test]
fn fresh_state_is_read_only_missing_base_precedes_extension_and_cancel_precedes_load() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("ocr");
    let api = LocalOcr::new(root.clone());
    let report = api.resources().unwrap();
    assert_eq!(report.base.status, Status::Missing);
    assert_eq!(report.korean.installed_bytes, 0);
    assert_eq!(report.required(Strategy::AutomaticKorean), Some(Pack::Base));
    assert_eq!(api.refresh().unwrap(), report);
    assert_eq!(api.cleanup_pending().unwrap(), report);
    assert_eq!(
        api.install(Pack::Korean, &root, &NEVER, |_| panic!()),
        Err(Error::Required(Pack::Base))
    );
    let abort = AtomicBool::new(true);
    assert_eq!(
        api.download(Pack::Base, &abort, |_| panic!()),
        Err(Error::Cancelled)
    );
    assert_eq!(
        api.recognize(0, 0, &[], Strategy::Automatic, &abort).err(),
        Some(Error::Cancelled)
    );
    assert!(!root.exists());
    let locked = api.lock().unwrap();
    assert_eq!(api.clone().refresh(), Err(Error::Busy));
    assert_eq!(api.clone().remove(Pack::Base), Err(Error::Busy));
    drop(locked);
}

#[test]
fn version_scoping_marker_tampering_and_unknown_files_fail_closed() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("ocr");
    let api = LocalOcr::new(root.clone());
    let folder = root.join(Pack::Base.version());
    let other = root.join("v2");
    fs::create_dir_all(&folder).unwrap();
    fs::create_dir(&other).unwrap();
    fs::write(other.join("control"), b"next version").unwrap();
    let det = folder.join("det.onnx");
    fs::write(&det, b"broken").unwrap();
    let info = api.resources().unwrap();
    assert_eq!(info.base.status, Status::Damaged);
    assert_eq!(info.base.installed_bytes, 6);
    fs::write(&det, b"changed").unwrap();
    assert_eq!(api.resources().unwrap().base.installed_bytes, 7);
    let marker = root.join(files::MARKER);
    fs::write(&marker, b"../outside").unwrap();
    assert_eq!(api.cleanup_pending(), Err(Error::UnsafePath));
    assert!(marker.exists());
    fs::remove_file(&marker).unwrap();
    fs::write(folder.join("unrelated"), b"control").unwrap();
    assert_eq!(api.remove(Pack::Base), Err(Error::UnsafePath));
    assert!(!marker.exists() && det.exists());
    fs::remove_file(folder.join("unrelated")).unwrap();
    assert_eq!(api.remove(Pack::Base).unwrap().base.status, Status::Missing);
    assert_eq!(fs::read(other.join("control")).unwrap(), b"next version");
}

#[cfg(windows)]
#[test]
fn exclusive_lock_preserves_restart_marker_and_retry_after_close() {
    use std::os::windows::fs::OpenOptionsExt;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("ocr");
    let api = LocalOcr::new(root.clone());
    let folder = root.join(Pack::Base.version());
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("onnxruntime.dll");
    fs::write(&file, b"locked").unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    assert_eq!(api.remove(Pack::Base), Err(Error::Storage));
    assert_eq!(api.resources().unwrap().base.status, Status::PendingRemoval);
    assert_eq!(
        api.download(Pack::Base, &NEVER, |_| panic!()),
        Err(Error::PendingRemoval)
    );
    assert!(root.join(files::MARKER).exists());
    drop(held);
    assert_eq!(api.cleanup_pending().unwrap().base.status, Status::Missing);
    assert!(!folder.exists() && !root.join(files::MARKER).exists());
}

#[test]
fn straight_alpha_white_matte_and_input_limits() {
    let pixels = white_background(
        3,
        1,
        &[0, 255, 45, 0, 0, 40, 64, 128, 0, 32, 255, 255],
        &NEVER,
    )
    .unwrap();
    assert_eq!(pixels.as_raw(), &[255, 255, 255, 127, 147, 159, 0, 32, 255]);
    assert_eq!(validate(8000, 5000, &[]), Err(Error::InvalidImage));
    assert_eq!(validate(8000, 5001, &[]), Err(Error::TooLarge));
    assert_eq!(validate(u32::MAX, u32::MAX, &[]), Err(Error::TooLarge));
    assert_eq!(validate(0, 2, &[]), Err(Error::InvalidImage));
    assert_eq!(validate(1, 1, &[0; 5]), Err(Error::InvalidImage));
    assert!(white_background(1, 1, &[0; 4], &AtomicBool::new(true)).is_err());
}
