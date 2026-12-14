use lexift_commands::Hotkey;
use lexift_storage::{Accent, Change, Error, Language, Settings, Store, Theme};
use std::{fs, path::Path, thread};
use tempfile::tempdir;

fn store(root: &Path) -> Store {
    Store::new(root.to_owned(), Language::SimplifiedChinese)
}

#[test]
fn no_files_or_folders_until_the_first_write() {
    let root = tempdir().unwrap();
    let path = root.path().join("Lexift Next").join("简体中文");
    let mut store = store(&path);
    let settings = store.load().unwrap();
    assert_eq!(settings, Settings::defaults(Language::SimplifiedChinese));
    assert_eq!(settings.version(), 1);
    assert_eq!(settings.theme(), Theme::System);
    assert_eq!(settings.accent(), Accent::Lavender);
    assert_eq!(settings.hotkey().to_string(), "Alt+Space");
    assert!(!settings.first_tip_shown());
    assert!(settings.show_recent());
    assert_eq!(settings.recent_limit(), 5);
    assert_eq!(store.recent(usize::MAX), Ok(Vec::new()));
    store.clear_recent().unwrap();
    assert!(!path.exists());
    assert_eq!(
        store.apply(Change::RecentLimit(0)),
        Err(Error::InvalidChange)
    );
    assert!(!path.exists());
    store.apply(Change::FirstTipShown(true)).unwrap();
    assert!(path.join(Store::CONFIG_FILE).is_file());
    assert!(!path.join(Store::HISTORY_FILE).exists());
}

#[test]
fn independent_updates_survive_restart_and_reset_keeps_first_use_state() {
    let root = tempdir().unwrap();
    let mut first = store(root.path());
    let mut second = store(root.path());
    let hotkey: Hotkey = "Alt+Ctrl+F8".parse().unwrap();
    first.apply(Change::Theme(Theme::Dark)).unwrap();
    second.apply(Change::Accent(Accent::Lake)).unwrap();
    first.apply(Change::Hotkey(hotkey)).unwrap();
    second.apply(Change::FirstTipShown(true)).unwrap();
    first.apply(Change::Language(Language::English)).unwrap();
    second.apply(Change::ShowRecent(false)).unwrap();
    let committed = first
        .apply(Change::RecentLimit(Settings::MAX_RECENT))
        .unwrap();
    assert_eq!(committed.language(), Language::English);
    assert_eq!(committed.theme(), Theme::Dark);
    assert_eq!(committed.accent(), Accent::Lake);
    assert_eq!(committed.hotkey(), hotkey);
    assert!(committed.first_tip_shown());
    assert!(!committed.show_recent());
    assert_eq!(committed.recent_limit(), Settings::MAX_RECENT);

    let config = root.path().join(Store::CONFIG_FILE);
    let content = fs::read_to_string(&config).unwrap();
    let table: toml::Table = toml::from_str(&content).unwrap();
    assert_eq!(table["version"].as_integer(), Some(1));
    assert_eq!(table["language"].as_str(), Some("en"));
    assert_eq!(table["hotkey"].as_str(), Some("Ctrl+Alt+F8"));
    assert_eq!(table["theme"].as_str(), Some("dark"));
    assert_eq!(table["accent"].as_str(), Some("lake"));
    assert_eq!(table.len(), 8);
    assert_eq!(second.load(), Ok(committed));
    assert_eq!(
        second.apply(Change::RecentLimit(21)),
        Err(Error::InvalidChange)
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), content);

    let mut restarted = store(root.path());
    assert_eq!(restarted.load().unwrap(), committed);
    let reset = restarted.apply(Change::Reset).unwrap();
    assert!(reset.first_tip_shown());
    assert_eq!(reset.language(), Language::SimplifiedChinese);
    assert_eq!(reset.hotkey(), Hotkey::default());
    assert_eq!(reset.theme(), Theme::System);
    assert!(reset.show_recent());
    assert_eq!(store(root.path()).load(), Ok(reset));
}

#[test]
fn theme_and_accent_variants_round_trip_without_ui_dependencies() {
    let root = tempdir().unwrap();
    let mut writer = store(root.path());
    for theme in [Theme::Light, Theme::Dark, Theme::System] {
        writer.apply(Change::Theme(theme)).unwrap();
        for accent in [
            Accent::Lavender,
            Accent::Lake,
            Accent::Teal,
            Accent::Amber,
            Accent::Rose,
            Accent::Graphite,
        ] {
            let snapshot = writer.apply(Change::Accent(accent)).unwrap();
            assert_eq!(snapshot.theme(), theme);
            assert_eq!(snapshot.accent(), accent);
            assert_eq!(store(root.path()).load(), Ok(snapshot));
        }
    }
}

#[test]
fn malformed_and_newer_files_never_become_defaults_or_get_replaced() {
    let root = tempdir().unwrap();
    let mut writer = store(root.path());
    let path = root.path().join(Store::CONFIG_FILE);
    writer.apply(Change::Theme(Theme::Light)).unwrap();
    let valid = fs::read_to_string(&path).unwrap();
    let sentinel = "sensitive-fixture-value";
    for (bytes, expected) in [
        (vec![], Error::InvalidConfig),
        (vec![0xff, 0], Error::InvalidConfig),
        (vec![b' '; 64 * 1024 + 1], Error::InvalidConfig),
        (
            format!("version = 2\nfuture = '{sentinel}'").into_bytes(),
            Error::UnsupportedVersion,
        ),
        (
            format!("version = 1\ninvalid = {sentinel}").into_bytes(),
            Error::InvalidConfig,
        ),
        (
            format!("{valid}unknown = '{sentinel}'\n").into_bytes(),
            Error::InvalidConfig,
        ),
        (
            valid.replace("Alt+Space", "X").into_bytes(),
            Error::InvalidConfig,
        ),
        (
            valid.replace("light", "unknown").into_bytes(),
            Error::InvalidConfig,
        ),
        (
            valid
                .replace("recent_limit = 5", "recent_limit = 0")
                .into_bytes(),
            Error::InvalidConfig,
        ),
        (
            valid
                .replace("recent_limit = 5", "recent_limit = 21")
                .into_bytes(),
            Error::InvalidConfig,
        ),
    ] {
        fs::write(&path, &bytes).unwrap();
        let failure = writer.load().unwrap_err();
        assert_eq!(failure, expected);
        let details = format!("{failure:?} {failure}");
        assert!(!details.contains(sentinel));
        assert!(!details.contains(root.path().to_str().unwrap()));
        for change in [
            Change::Theme(Theme::Dark),
            Change::Reset,
            Change::FirstTipShown(true),
        ] {
            assert_eq!(writer.apply(change), Err(expected));
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }
    fs::write(&path, valid).unwrap();
    assert_eq!(
        writer.apply(Change::Theme(Theme::Dark)).unwrap().theme(),
        Theme::Dark
    );
}

#[test]
fn concurrent_writers_do_not_lose_unrelated_changes() {
    let root = tempdir().unwrap();
    let mut first = store(root.path());
    let mut second = store(root.path());
    thread::scope(|scope| {
        scope.spawn(|| first.apply(Change::Accent(Accent::Teal)).unwrap());
        scope.spawn(|| second.apply(Change::ShowRecent(false)).unwrap());
    });
    let latest = first.load().unwrap();
    assert_eq!(latest.accent(), Accent::Teal);
    assert!(!latest.show_recent());
}

#[test]
fn unusable_directory_does_not_damage_a_file_at_that_path() {
    let root = tempdir().unwrap();
    let path = root.path().join("occupied");
    fs::write(&path, b"unchanged").unwrap();
    let mut store = store(&path);
    assert_eq!(
        store.apply(Change::Language(Language::English)),
        Err(Error::ConfigIo)
    );
    assert_eq!(fs::read(&path).unwrap(), b"unchanged");
}

#[cfg(windows)]
#[test]
fn sharing_violation_during_atomic_replace_keeps_previous_file_and_allows_retry() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempdir().unwrap();
    let mut store = store(root.path());
    store.apply(Change::Theme(Theme::Light)).unwrap();
    let path = root.path().join(Store::CONFIG_FILE);
    let before = fs::read(&path).unwrap();
    // Allow normal reads and writes, but not deletion/replacement.
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(&path)
        .unwrap();
    assert_eq!(
        store.apply(Change::Theme(Theme::Dark)),
        Err(Error::ConfigIo)
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    drop(lock);
    store.apply(Change::Theme(Theme::Dark)).unwrap();
    assert_eq!(store.load().unwrap().theme(), Theme::Dark);
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}

#[cfg(windows)]
#[test]
fn short_lived_reader_does_not_drop_a_rapid_field_change() {
    use std::{os::windows::fs::OpenOptionsExt, thread, time::Duration};
    let root = tempdir().unwrap();
    let mut store = store(root.path());
    store.apply(Change::Theme(Theme::Light)).unwrap();
    let path = root.path().join(Store::CONFIG_FILE);
    let reader = fs::OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(path)
        .unwrap();
    let closer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(12));
        drop(reader);
    });
    store.apply(Change::Accent(Accent::Lake)).unwrap();
    closer.join().unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.theme(), Theme::Light);
    assert_eq!(loaded.accent(), Accent::Lake);
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}
