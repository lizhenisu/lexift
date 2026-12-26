use lexift_commands::OPEN_GUIDE;
use lexift_storage::{Language, RecentDatabase, Store};
use rusqlite::Connection;
use std::fs;
use tempfile::tempdir;

fn identify(data: &[u8]) -> Option<RecentDatabase> {
    RecentDatabase::identify(&data[..data.len().min(65_536)], data.len() as u64)
}

#[test]
fn purge_rejects_an_additional_application_table() {
    let dir = tempdir().unwrap();
    let file = dir.path().join(Store::HISTORY_FILE);
    let mut store = Store::new(dir.path().to_owned(), Language::English);
    store.record_success(OPEN_GUIDE, 1).unwrap();
    let clean = fs::read(&file).unwrap();
    assert!(identify(&clean).is_some());

    let conn = Connection::open(&file).unwrap();
    conn.execute_batch(
        "CREATE TABLE unrelated(k INTEGER PRIMARY KEY, v TEXT);
         INSERT INTO unrelated VALUES(1,'fixture');",
    )
    .unwrap();
    drop(conn);
    let mixed = fs::read(&file).unwrap();
    assert!(identify(&mixed).is_none());
    assert_eq!(fs::read(&file).unwrap(), mixed);
}

#[test]
fn stale_create_text_without_an_active_schema_cannot_claim_a_database() {
    let dir = tempdir().unwrap();
    let file = dir.path().join(Store::HISTORY_FILE);
    let mut store = Store::new(dir.path().to_owned(), Language::English);
    store.record_success(OPEN_GUIDE, 1).unwrap();
    let mut data = fs::read(&file).unwrap();
    assert!(identify(&data).is_some());
    data[103..105].fill(0);
    assert!(identify(&data).is_none());
}

#[test]
fn all_supported_page_sizes_and_nonempty_committed_history_are_recognized() {
    for page_size in [512, 1024, 2048, 4096, 8192, 16384, 32768, 65536] {
        let dir = tempdir().unwrap();
        let file = dir.path().join(Store::HISTORY_FILE);
        let mut store = Store::new(dir.path().to_owned(), Language::English);
        store.record_success(OPEN_GUIDE, 42).unwrap();
        let db = Connection::open(&file).unwrap();
        db.pragma_update(None, "page_size", page_size).unwrap();
        db.execute_batch("VACUUM").unwrap();
        db.execute_batch(
            "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<99)
            INSERT INTO recent_commands SELECT 'test.entry.' || n, n FROM seq;",
        )
        .unwrap();
        assert_eq!(
            db.query_row("PRAGMA page_size", [], |r| r.get::<_, i32>(0))
                .unwrap(),
            page_size
        );
        let data = fs::read(&file).unwrap();
        assert!(identify(&data).is_some(), "page size {page_size}");
        assert!(RecentDatabase::identify(&data, data.len() as u64 - 1).is_none());
        assert!(RecentDatabase::identify(&data, data.len() as u64 + page_size as u64).is_none());
        assert!(
            RecentDatabase::identify(&data[..page_size as usize - 1], data.len() as u64).is_none()
        );
        store.clear_recent().unwrap();
        assert!(identify(&fs::read(&file).unwrap()).is_some());
    }
}

#[test]
fn no_partial_page_or_detached_definition_is_accepted() {
    let dir = tempdir().unwrap();
    let file = dir.path().join(Store::HISTORY_FILE);
    let mut store = Store::new(dir.path().to_owned(), Language::English);
    store.record_success(OPEN_GUIDE, 42).unwrap();
    let data = fs::read(&file).unwrap();
    let pointer = usize::from(u16::from_be_bytes([data[108], data[109]]));
    for n in 0..110 {
        assert!(RecentDatabase::identify(&data[..n], data.len() as u64).is_none());
    }
    for offset in [
        0,
        16,
        18,
        20,
        24,
        31,
        44,
        56,
        60,
        68,
        75,
        92,
        100,
        102,
        104,
        106,
        107,
        108,
        109,
        pointer,
        pointer + 2,
        pointer + 3,
        pointer + 6,
        pointer + 8,
        pointer + 14,
        pointer + 40,
        pointer + 99,
    ] {
        let mut modified = data.clone();
        modified[offset] ^= 1;
        assert!(identify(&modified).is_none(), "unexpected field {offset}");
    }
}

#[test]
fn retained_wal_is_checked_without_a_checkpoint_or_opening_another_reader() {
    let dir = tempdir().unwrap();
    let file = dir.path().join(Store::HISTORY_FILE);
    let log = dir.path().join("recent.sqlite3-wal");
    let mut store = Store::new(dir.path().to_owned(), Language::English);
    store.record_success(OPEN_GUIDE, 42).unwrap();
    let rollback = identify(&fs::read(&file).unwrap()).unwrap();
    assert!(!rollback.uses_wal());
    let writer = Connection::open(&file).unwrap();
    writer
        .execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")
        .unwrap();
    for stamp in [43, 44] {
        writer
            .execute("UPDATE recent_commands SET unix_ms=?1", [stamp])
            .unwrap();
    }
    let original = fs::read(&file).unwrap();
    let owner = identify(&original).unwrap();
    assert!(owner.uses_wal());
    let wal = fs::read(&log).unwrap();
    assert!(owner.recognizes_wal(&wal));
    assert!(!rollback.recognizes_wal(&wal));
    for i in [0, 12, 16, 24, 31, 32, 40, 48, 80, wal.len() - 1] {
        let mut other = wal.clone();
        other[i] ^= 1;
        assert!(!owner.recognizes_wal(&other), "unexpected field {i}");
    }
    for n in [0, 1, 28, 33, 54, wal.len() - 1] {
        assert!(!owner.recognizes_wal(&wal[..n]));
    }
    writer
        .execute_batch("CREATE TABLE other(i INTEGER PRIMARY KEY)")
        .unwrap();
    let updated = fs::read(&log).unwrap();
    assert_ne!(wal, updated);
    assert_eq!(fs::read(&file).unwrap(), original);
    assert!(!owner.recognizes_wal(&updated));
    assert_eq!(fs::read(&log).unwrap(), updated);
}
