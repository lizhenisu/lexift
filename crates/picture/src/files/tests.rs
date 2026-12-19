use super::{CHUNK, Error, ImageFormat, Path, SaveTarget, fs};
use std::{
    cell::Cell,
    time::{SystemTime, UNIX_EPOCH},
};

#[test]
fn a_mid_write_cancellation_releases_the_writer_before_removing_the_stage() {
    let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/m12/io");
    fs::create_dir_all(&parent).unwrap();
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let folder = parent.join(format!("interrupt-{}-{unique}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let target = SaveTarget::new_file(folder.join("pending.png"), ImageFormat::Png).unwrap();
    let calls = Cell::new(0);
    let result = target.prepare_encoded(&vec![12; CHUNK + 3], || {
        calls.set(calls.get() + 1);
        if calls.get() == 2 {
            assert_eq!(folder.read_dir().unwrap().count(), 1);
            return Err(Error::Cancelled);
        }
        Ok(())
    });
    assert!(matches!(result, Err(Error::Cancelled)));
    assert_eq!(calls.get(), 2);
    assert_eq!(folder.read_dir().unwrap().count(), 0);
}
