//! All text is synthetic. These tests cannot construct a USER32 listener.
use super::*;
use lexift_history::clipboard::{EntryId, Preferences};
use std::{fs, sync::Arc};
use tempfile::TempDir;

const SENTINEL: &str = "isolated-这是测试-8842\r\n  ";
const ENABLED: Preferences = Preferences {
    enabled: true,
    limit: 50,
};

fn open(folder: &TempDir, prefs: Preferences) -> Service {
    Service::isolated(folder.path().to_owned(), prefs).unwrap()
}
fn path(folder: &TempDir) -> std::path::PathBuf {
    folder.path().join(archive_layout().0)
}
fn front(service: &Service) -> EntryId {
    service.flush().unwrap();
    service
        .updates()
        .recv_blocking()
        .unwrap()
        .snapshot
        .entries()[0]
        .id()
}

#[test]
fn paused_is_not_permission_and_encrypted_records_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        Service::open(dir.path().into(), ENABLED),
        Err(Error::Unavailable)
    ));
    let service = open(&dir, Preferences::default());
    let current = service.updates().recv_blocking().unwrap();
    assert!(!current.recording && current.snapshot.entries().is_empty());
    assert_eq!(
        service.insert_sample(13, SENTINEL.into()),
        Err(Error::Unavailable)
    );
    assert!(!path(&dir).exists());
    service.configure(ENABLED).unwrap();
    service.insert_sample(14, SENTINEL.into()).unwrap();
    let id = front(&service);
    service.configure(Preferences::default()).unwrap();
    assert_eq!(
        service.insert_sample(15, "ignored".into()),
        Err(Error::Unavailable)
    );
    service.shutdown().unwrap();
    let file = fs::read(path(&dir)).unwrap();
    let (name, prefix, max_file) = archive_layout();
    assert_eq!(name, "clipboard-history.dat");
    assert_eq!(prefix, b"LexiftNext:history\x01");
    assert_eq!(max_file, lexift_history::clipboard::MAX_TOTAL_BYTES + 65536);
    let envelope = file
        .strip_prefix(prefix)
        .expect("unexpected history envelope");
    let (size, encrypted) = envelope.split_first_chunk::<4>().unwrap();
    assert_eq!(u32::from_le_bytes(*size) as usize, encrypted.len());
    assert!(!encrypted.is_empty() && file.len() <= max_file);
    assert!(
        !file
            .windows(SENTINEL.len())
            .any(|part| part == SENTINEL.as_bytes())
    );
    let restarted = open(&dir, Preferences::default());
    let state = restarted.updates().recv_blocking().unwrap();
    assert!(!state.recording);
    assert!(state.snapshot.get(id).unwrap().text() == SENTINEL);
    restarted.shutdown().unwrap();
}

#[test]
fn only_owned_sequences_are_filtered_even_when_notifications_arrive_later() {
    let dir = tempfile::tempdir().unwrap();
    let service = open(&dir, ENABLED);
    let scope = service.begin_temporary();
    service.insert_sample(101, "temporary".into()).unwrap();
    service
        .insert_sample(102, "user intervened".into())
        .unwrap();
    service.insert_sample(103, "restored".into()).unwrap();
    scope.finish(Some(101), Some(103));
    service.insert_sample(101, "late temporary".into()).unwrap();
    let cancel = service.begin_temporary();
    service
        .insert_sample(104, "user during cancel".into())
        .unwrap();
    cancel.finish(None, None);
    service.flush().unwrap();
    let state = service.updates().recv_blocking().unwrap();
    assert_eq!(state.snapshot.entries().len(), 2);
    assert!(state.snapshot.entries()[0].text() == "user during cancel");
    assert!(state.snapshot.entries()[1].text() == "user intervened");
    let pending = service.begin_temporary();
    service.insert_sample(105, "before clear".into()).unwrap();
    service.clear().unwrap();
    pending.finish(None, None);
    service.flush().unwrap();
    let latest = service.updates().recv_blocking().unwrap();
    assert!(latest.snapshot.entries().is_empty() && latest.recording);
    service.shutdown().unwrap();
}

#[test]
fn tampering_truncation_and_extra_bytes_require_an_explicit_clear() {
    let dir = tempfile::tempdir().unwrap();
    let service = open(&dir, ENABLED);
    service.insert_sample(42, SENTINEL.into()).unwrap();
    service.shutdown().unwrap();
    let original = fs::read(path(&dir)).unwrap();
    let mut flipped = original.clone();
    let n = flipped.len() / 2;
    flipped[n] ^= 1;
    let mut extra = original.clone();
    extra.push(42);
    for bad in [original[..original.len() - 1].to_vec(), flipped, extra] {
        fs::write(path(&dir), &bad).unwrap();
        let service = open(&dir, ENABLED);
        let state = service.updates().recv_blocking().unwrap();
        assert_eq!(state.error, Some(Error::Corrupt));
        assert!(!state.recording && state.snapshot.entries().is_empty());
        assert_eq!(service.retry(), Err(Error::Corrupt));
        assert_eq!(
            service.insert_sample(45, "do not write".into()),
            Err(Error::Unavailable)
        );
        assert!(fs::read(path(&dir)).unwrap() == bad);
        service.clear().unwrap();
        service.insert_sample(46, SENTINEL.into()).unwrap();
        service.shutdown().unwrap();
        let reader = open(&dir, Preferences::default());
        assert!(reader.updates().recv_blocking().unwrap().snapshot.entries()[0].text() == SENTINEL);
        reader.shutdown().unwrap();
    }
}

#[test]
fn byte_identical_replacement_requires_a_new_clear_decision() {
    let dir = tempfile::tempdir().unwrap();
    let service = open(&dir, ENABLED);
    service.insert_sample(2, SENTINEL.into()).unwrap();
    let current = front(&service);
    let file = path(&dir);
    let prior = fs::read(&file).unwrap();
    fs::rename(&file, dir.path().join("old")).unwrap();
    fs::write(&file, &prior).unwrap();
    assert_eq!(service.delete(current), Err(Error::Changed));
    assert_eq!(service.clear(), Err(Error::Changed));
    assert!(fs::read(&file).unwrap() == prior);
    service.shutdown().unwrap();
    let reopened = open(&dir, ENABLED);
    reopened.clear().unwrap();
    reopened.shutdown().unwrap();
    assert_eq!(dir.path().read_dir().unwrap().count(), 2);
}

#[test]
fn stale_external_snapshot_is_not_overwritten_after_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let first = open(&dir, ENABLED);
    let second = open(&dir, ENABLED);
    first.insert_sample(2, SENTINEL.into()).unwrap();
    first.shutdown().unwrap();
    let file = fs::read(path(&dir)).unwrap();
    assert_eq!(second.clear(), Err(Error::Changed));
    second.shutdown().unwrap();
    assert!(file == fs::read(path(&dir)).unwrap());
}

#[test]
fn blocked_delete_and_clear_preserve_original_and_can_be_retried() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let service = open(&dir, ENABLED);
    service.insert_sample(1, "older".into()).unwrap();
    service.insert_sample(2, SENTINEL.into()).unwrap();
    let id = front(&service);
    let prior = fs::read(path(&dir)).unwrap();
    let lock = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(path(&dir))
        .unwrap();
    assert_eq!(service.delete(id), Err(Error::Storage));
    assert_eq!(service.clear(), Err(Error::Storage));
    assert!(fs::read(path(&dir)).unwrap() == prior);
    assert_eq!(
        service
            .updates()
            .recv_blocking()
            .unwrap()
            .snapshot
            .entries()
            .len(),
        2
    );
    drop(lock);
    service.delete(id).unwrap();
    assert_eq!(
        service
            .updates()
            .recv_blocking()
            .unwrap()
            .snapshot
            .entries()
            .len(),
        1
    );
    service.clear().unwrap();
    service.shutdown().unwrap();
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
}

#[test]
fn failed_exit_preserves_pending_changes_until_retry_or_explicit_matching_discard() {
    use std::os::windows::fs::OpenOptionsExt;
    for discard in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let service = open(&dir, ENABLED);
        service.insert_sample(1, "persisted".into()).unwrap();
        let key = front(&service);
        let prior = fs::read(path(&dir)).unwrap();
        let lock = fs::File::options()
            .read(true)
            .share_mode(1)
            .open(path(&dir))
            .unwrap();
        service.insert_sample(2, "pending".into()).unwrap();
        assert_eq!(service.prepare_shutdown(None), Err(Error::Storage));
        let revision = service
            .updates()
            .recv_blocking()
            .unwrap()
            .snapshot
            .revision();
        service.insert_sample(3, "newest".into()).unwrap();
        assert_eq!(
            service.prepare_shutdown(Some(revision)),
            Err(Error::Storage)
        );
        let state = service.updates().recv_blocking().unwrap();
        assert_eq!(state.snapshot.entries().len(), 3);
        assert!(state.recording);
        assert!(fs::read(path(&dir)).unwrap() == prior);
        if discard {
            service
                .prepare_shutdown(Some(state.snapshot.revision()))
                .unwrap();
            drop(lock);
        } else {
            drop(lock);
            service.retry().unwrap();
            service.prepare_shutdown(None).unwrap();
        }
        service.shutdown().unwrap();
        let reopened = open(&dir, ENABLED);
        let state = reopened.updates().recv_blocking().unwrap();
        assert_eq!(state.snapshot.entries().len(), if discard { 1 } else { 3 });
        assert!(state.snapshot.get(key).unwrap().text() == "persisted");
        if discard {
            assert!(fs::read(path(&dir)).unwrap() == prior);
        } else {
            assert!(state.snapshot.entries()[0].text() == "newest");
        }
        reopened.shutdown().unwrap();
    }
}

#[test]
fn backlog_shutdown_and_duplicate_shutdown_cannot_revive_a_removed_record() {
    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(open(&dir, ENABLED));
    for sample in 1..=15 {
        service.insert_sample(sample, sample.to_string()).unwrap();
    }
    let id = front(&service);
    service
        .configure(Preferences {
            limit: 10,
            ..ENABLED
        })
        .unwrap();
    service.delete(id).unwrap();
    service.insert_sample(16, "last".into()).unwrap();
    service.stop_accepting();
    assert_eq!(
        service.insert_sample(17, "late".into()),
        Err(Error::Unavailable)
    );
    let other = service.clone();
    let shutdown = std::thread::spawn(move || other.shutdown());
    service.shutdown().unwrap();
    shutdown.join().unwrap().unwrap();
    let reader = open(&dir, Preferences::default());
    let state = reader.updates().recv_blocking().unwrap();
    assert_eq!(state.snapshot.entries().len(), 10);
    assert!(state.snapshot.get(id).is_none());
    assert!(state.snapshot.entries()[0].text() == "last");
    reader.shutdown().unwrap();
}

#[test]
fn a_full_temporary_batch_preserves_all_unrelated_copies_and_excludes_removed_entries() {
    let dir = tempfile::tempdir().unwrap();
    let service = open(
        &dir,
        Preferences {
            enabled: true,
            limit: 200,
        },
    );
    service.insert_sample(1, "deleted".into()).unwrap();
    let id = front(&service);
    let scope = service.begin_temporary();
    for i in 0..198 {
        service.insert_sample(100 + i, i.to_string()).unwrap();
    }
    service.insert_sample(900, "temporary".into()).unwrap();
    service.insert_sample(901, "deleted".into()).unwrap();
    service.delete(id).unwrap();
    scope.finish(Some(900), None);
    service.flush().unwrap();
    let state = service.updates().recv_blocking().unwrap();
    assert_eq!(state.snapshot.entries().len(), 198);
    assert!(
        state
            .snapshot
            .entries()
            .iter()
            .enumerate()
            .all(|(i, item)| item.text() == (197 - i).to_string())
    );
    service.shutdown().unwrap();
}
