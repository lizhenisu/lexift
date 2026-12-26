use lexift_commands::{CommandId, OPEN_SETTINGS, QUIT, TOGGLE_THEME};
use lexift_storage::{Change, Error, Language, Store, Theme};
use rusqlite::Connection;
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};
use tempfile::tempdir;

fn store(root: &Path) -> Store {
    Store::new(root.to_owned(), Language::English)
}

#[test]
fn successful_ids_are_unique_ordered_and_bounded_across_restarts() {
    let root = tempdir().unwrap();
    let path = root.path().join("Next").join("命令");
    let mut writer = store(&path);
    writer.record_success(QUIT, 300).unwrap();
    writer.record_success(OPEN_SETTINGS, 100).unwrap();
    writer.record_success(TOGGLE_THEME, 200).unwrap();
    writer.record_success(OPEN_SETTINGS, 400).unwrap();
    // A delayed callback with an earlier completion time must not demote this entry.
    writer.record_success(OPEN_SETTINGS, 150).unwrap();
    assert_eq!(writer.recent(0).unwrap().len(), 0);
    let mut reopened = store(&path);
    let records = reopened.recent(2).unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].id(), OPEN_SETTINGS.as_str());
    assert_eq!(records[0].unix_ms(), 400);
    assert_eq!(records[1].id(), QUIT.as_str());
    assert_eq!(records[1].unix_ms(), 300);
    let records = reopened.recent(usize::MAX).unwrap();
    assert_eq!(records.len(), 3);
    assert_eq!(records[2].id(), TOGGLE_THEME.as_str());
    assert!(!path.join(Store::CONFIG_FILE).exists());
}

#[test]
fn committed_order_matches_a_fresh_reader_after_ties_and_clock_rollback() {
    let root = tempdir().unwrap();
    let mut writer = store(root.path());
    for (id, stamp) in [
        (OPEN_SETTINGS, 500),
        (QUIT, 500),
        (TOGGLE_THEME, 300),
        (OPEN_SETTINGS, 100),
        (TOGGLE_THEME, 299),
    ] {
        let published = writer.record_success(id, stamp).unwrap();
        assert_eq!(
            published,
            store(root.path()).recent(Store::MAX_HISTORY).unwrap()
        );
    }
    let list = writer.recent(3).unwrap();
    let ids: Vec<_> = list
        .iter()
        .map(|item| (item.id(), item.unix_ms()))
        .collect();
    assert_eq!(
        ids,
        [
            (QUIT.as_str(), 500),
            (OPEN_SETTINGS.as_str(), 500),
            (TOGGLE_THEME.as_str(), 300)
        ]
    );
}

#[test]
fn retention_discards_oldest_and_uses_a_stable_tie_break() {
    let root = tempdir().unwrap();
    let mut writer = store(root.path());
    writer.record_success(OPEN_SETTINGS, 20).unwrap();
    writer.record_success(QUIT, 20).unwrap();
    let top = writer.recent(1).unwrap();
    assert_eq!(top[0].id(), QUIT.as_str());

    // Simulate a large catalog without leaking dynamic fixture strings into static IDs.
    let db = Connection::open(root.path().join(Store::HISTORY_FILE)).unwrap();
    db.execute_batch(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n + 1 FROM seq WHERE n < 100)
         INSERT INTO recent_commands(command_id, unix_ms)
         SELECT 'test.' || n, 1000 + n FROM seq;",
    )
    .unwrap();
    let retained = writer.record_success(TOGGLE_THEME, 2000).unwrap();
    let all = writer.recent(usize::MAX).unwrap();
    assert_eq!(retained, all);
    let expired = writer.record_success(OPEN_SETTINGS, 0).unwrap();
    assert_eq!(expired, retained);
    assert_eq!(
        store(root.path()).recent(Store::MAX_HISTORY).unwrap(),
        expired
    );
    assert_eq!(all.len(), Store::MAX_HISTORY);
    assert_eq!(all[0].id(), TOGGLE_THEME.as_str());
    assert_eq!(all.last().unwrap().id(), "test.2");
    let count: usize = db
        .query_row("SELECT count(*) FROM recent_commands", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, Store::MAX_HISTORY);
}

#[test]
fn metadata_only_schema_rejects_input_text_and_clear_does_not_reset_settings() {
    let root = tempdir().unwrap();
    let mut writer = store(root.path());
    writer.apply(Change::Theme(Theme::Dark)).unwrap();
    let config = root.path().join(Store::CONFIG_FILE);
    let serialized = fs::read(&config).unwrap();
    assert_eq!(
        writer.record_success(OPEN_SETTINGS, -1),
        Err(Error::InvalidRecord)
    );
    for untrusted in [
        "",
        "a/b",
        r"test\private",
        "text with spaces",
        "Clipboard-fixture!secret",
        "测试原文",
        "key\0value",
    ] {
        let error = writer
            .record_success(CommandId::new(untrusted), 12)
            .unwrap_err();
        assert_eq!(error, Error::InvalidRecord);
        if !untrusted.is_empty() {
            assert!(!format!("{error:?} {error}").contains(untrusted));
        }
    }
    let history = root.path().join(Store::HISTORY_FILE);
    assert!(!history.exists());
    writer.record_success(OPEN_SETTINGS, 12345).unwrap();
    let db = Connection::open(&history).unwrap();
    let mut statement = db
        .prepare("SELECT name FROM pragma_table_info('recent_commands') ORDER BY cid")
        .unwrap();
    let columns = statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(columns, ["command_id", "unix_ms"]);
    drop(statement);
    drop(db);
    for entry in fs::read_dir(root.path()).unwrap() {
        let data = fs::read(entry.unwrap().path()).unwrap();
        for text in [
            "Clipboard-fixture!secret",
            "测试原文",
            "Open settings…",
            "打开设置…",
        ] {
            assert!(
                !data
                    .windows(text.len())
                    .any(|bytes| bytes == text.as_bytes())
            );
        }
    }
    writer.clear_recent().unwrap();
    assert!(store(root.path()).recent(100).unwrap().is_empty());
    assert_eq!(fs::read(config).unwrap(), serialized);
    let bytes = fs::read(history).unwrap();
    assert!(
        !bytes
            .windows(OPEN_SETTINGS.as_str().len())
            .any(|b| b == OPEN_SETTINGS.as_str().as_bytes())
    );
}

#[test]
fn invalid_retained_row_aborts_publication_and_does_not_commit_the_next_command() {
    let root = tempdir().unwrap();
    let mut writer = store(root.path());
    writer.record_success(OPEN_SETTINGS, 1).unwrap();
    let db = Connection::open(root.path().join(Store::HISTORY_FILE)).unwrap();
    db.execute_batch(
        "PRAGMA ignore_check_constraints=ON;
         INSERT INTO recent_commands VALUES ('test.bad', -1);
         PRAGMA ignore_check_constraints=OFF;",
    )
    .unwrap();
    assert_eq!(writer.record_success(QUIT, 2), Err(Error::InvalidHistory));
    let count: usize = db
        .query_row(
            "SELECT count(*) FROM recent_commands WHERE command_id='app.quit'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    writer.clear_recent().unwrap();
    let fresh = writer.record_success(QUIT, 3).unwrap();
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].id(), QUIT.as_str());
}

#[test]
fn bounded_sqlite_lock_failures_are_retriable_and_independent_of_preferences() {
    let root = tempdir().unwrap();
    let mut writer = store(root.path());
    writer.record_success(OPEN_SETTINGS, 1).unwrap();
    let lock = Connection::open(root.path().join(Store::HISTORY_FILE)).unwrap();
    lock.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let start = Instant::now();
    assert_eq!(writer.record_success(QUIT, 2), Err(Error::HistoryBusy));
    assert_eq!(writer.recent(2), Err(Error::HistoryBusy));
    assert_eq!(writer.clear_recent(), Err(Error::HistoryBusy));
    assert!(start.elapsed() < Duration::from_secs(3));
    writer.apply(Change::Theme(Theme::Dark)).unwrap();
    lock.execute_batch("ROLLBACK").unwrap();
    let before = writer.recent(2).unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].id(), OPEN_SETTINGS.as_str());
    writer.record_success(QUIT, 2).unwrap();
    assert_eq!(writer.recent(1).unwrap()[0].id(), QUIT.as_str());
    writer.clear_recent().unwrap();
    assert_eq!(writer.load().unwrap().theme(), Theme::Dark);
}

#[test]
fn unknown_and_damaged_databases_are_not_reinitialized() {
    let root = tempdir().unwrap();
    let mut store = store(root.path());
    let path = root.path().join(Store::HISTORY_FILE);
    fs::write(&path, b"invalid database fixture").unwrap();
    let before = fs::read(&path).unwrap();
    assert_eq!(store.record_success(QUIT, 10), Err(Error::InvalidHistory));
    assert_eq!(store.clear_recent(), Err(Error::InvalidHistory));
    assert_eq!(fs::read(&path).unwrap(), before);

    let other = tempdir().unwrap();
    let path = other.path().join(Store::HISTORY_FILE);
    let mut store = Store::new(other.path().to_owned(), Language::English);
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch("CREATE TABLE unrelated (value TEXT); PRAGMA user_version=2")
        .unwrap();
    drop(connection);
    let before = fs::read(&path).unwrap();
    assert_eq!(store.record_success(QUIT, 10), Err(Error::InvalidHistory));
    assert_eq!(store.recent(2), Err(Error::InvalidHistory));
    assert_eq!(store.clear_recent(), Err(Error::InvalidHistory));
    assert_eq!(fs::read(&path).unwrap(), before);
}
