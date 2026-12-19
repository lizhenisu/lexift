//! All text is synthetic. These tests cannot construct a USER32 listener.
use super::*;
use lexift_history::{
    EventOrder,
    clipboard::{EntryId, Preferences, Snapshot},
};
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
fn current_snapshot(service: &Service) -> Snapshot {
    service.flush().unwrap();
    service.updates().recv_blocking().unwrap().snapshot
}
fn front(service: &Service) -> EntryId {
    current_snapshot(service).entries()[0].id()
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
    service.clear(state.snapshot.confirm_clear()).unwrap();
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
        service.clear(state.snapshot.confirm_clear()).unwrap();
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
    let previous = current_snapshot(&service);
    let current = previous.entries()[0].id();
    let file = path(&dir);
    let prior = fs::read(&file).unwrap();
    fs::rename(&file, dir.path().join("old")).unwrap();
    fs::write(&file, &prior).unwrap();
    assert_eq!(
        service.delete(current, EventOrder::mark()),
        Err(Error::Changed)
    );
    assert_eq!(service.clear(previous.confirm_clear()), Err(Error::Changed));
    assert!(fs::read(&file).unwrap() == prior);
    service.shutdown().unwrap();
    let reopened = open(&dir, ENABLED);
    reopened
        .clear(current_snapshot(&reopened).confirm_clear())
        .unwrap();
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
    assert_eq!(
        second.clear(current_snapshot(&second).confirm_clear()),
        Err(Error::Changed)
    );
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
    let previous = current_snapshot(&service);
    let id = previous.entries()[0].id();
    let prior = fs::read(path(&dir)).unwrap();
    let lock = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(path(&dir))
        .unwrap();
    assert_eq!(
        service.delete(id, EventOrder::mark()),
        Err(Error::DeleteFailed)
    );
    assert_eq!(
        service.clear(previous.confirm_clear()),
        Err(Error::ClearFailed)
    );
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
    service.delete(id, EventOrder::mark()).unwrap();
    let remaining = service.updates().recv_blocking().unwrap().snapshot;
    assert_eq!(remaining.entries().len(), 1);
    service.clear(remaining.confirm_clear()).unwrap();
    service.shutdown().unwrap();
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
}

#[test]
fn a_locked_clear_must_keep_an_unrelated_copy_waiting_for_attribution() {
    failed_removal_with_temporary_copy(true);
}

#[test]
fn a_locked_delete_must_keep_a_new_copy_of_the_oldest_row() {
    failed_removal_with_temporary_copy(false);
}

fn failed_removal_with_temporary_copy(clear: bool) {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let service = open(&dir, ENABLED);
    service.insert_sample(1, "oldest".into()).unwrap();
    let oldest = front(&service);
    service.insert_sample(2, "newest".into()).unwrap();
    let previous = current_snapshot(&service);
    let newest = previous.entries()[0].id();
    let file = path(&dir);
    let prior = fs::read(&file).unwrap();
    let lock = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(&file)
        .unwrap();
    let operation = service.begin_temporary();
    service.insert_sample(3, "temporary".into()).unwrap();
    let copied = if clear { "pending" } else { "oldest" };
    service.insert_sample(4, copied.into()).unwrap();
    service.insert_sample(5, "restored".into()).unwrap();
    let outcome = if clear {
        service.clear(previous.confirm_clear())
    } else {
        service.delete(oldest, EventOrder::mark())
    };
    assert_eq!(
        outcome,
        Err(if clear {
            Error::ClearFailed
        } else {
            Error::DeleteFailed
        })
    );
    assert!(fs::read(&file).unwrap() == prior);
    drop(lock);
    operation.finish(Some(3), Some(5));
    service.shutdown().unwrap();
    let reopened = open(&dir, Preferences::default());
    let snapshot = reopened.updates().recv_blocking().unwrap().snapshot;
    let rows = snapshot.entries();
    assert_eq!(rows.len(), if clear { 3 } else { 2 });
    assert_eq!(rows[1].id(), newest);
    assert!(rows[0].text() == copied);
    assert_eq!(rows[if clear { 2 } else { 0 }].id(), oldest);
    reopened.shutdown().unwrap();
}

#[test]
fn delayed_clear_refuses_a_newer_snapshot_and_accepts_a_fresh_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let service = open(&dir, ENABLED);
    service.insert_sample(1, "first".into()).unwrap();
    let approved = current_snapshot(&service).confirm_clear();
    service.insert_sample(2, "second".into()).unwrap();
    let latest = current_snapshot(&service);
    let saved = fs::read(path(&dir)).unwrap();
    assert_eq!(service.clear(approved), Err(Error::Changed));
    assert!(fs::read(path(&dir)).unwrap() == saved);
    let after = service.updates().recv_blocking().unwrap();
    assert!(after.recording);
    assert_eq!(after.snapshot.entries().len(), 2);
    assert_eq!(after.snapshot.revision(), latest.revision());
    let retry = after.snapshot.confirm_clear();
    service.clear(retry).unwrap();
    assert_eq!(service.clear(retry), Err(Error::Changed));
    service.shutdown().unwrap();
    let reopened = open(&dir, ENABLED);
    assert!(current_snapshot(&reopened).entries().is_empty());
    reopened.shutdown().unwrap();
}

#[test]
fn copies_admitted_during_dispatch_survive_a_delayed_removal_of_the_same_text() {
    for clear in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let service = open(&dir, ENABLED);
        service.insert_sample(1, "same".into()).unwrap();
        let before = current_snapshot(&service);
        let id = before.entries()[0].id();
        let temporary = service.begin_temporary();
        service.insert_sample(2, "temporary".into()).unwrap();
        service.insert_sample(3, "older".into()).unwrap();
        let click = before.confirm_clear();
        service.insert_sample(4, "same".into()).unwrap();
        service.insert_sample(5, "newer".into()).unwrap();
        if clear {
            service.clear(click).unwrap();
        } else {
            service.delete(id, click.at).unwrap();
        }
        temporary.finish(Some(2), None);
        service.shutdown().unwrap();
        let reopened = open(&dir, Preferences::default());
        let snapshot = current_snapshot(&reopened);
        assert!(snapshot.get(id).is_none());
        let rows = snapshot.entries();
        assert_eq!(rows.len(), if clear { 2 } else { 3 });
        assert!(rows[0].text() == "newer" && rows[1].text() == "same");
        if !clear {
            assert!(rows[2].text() == "older");
        }
        reopened.shutdown().unwrap();
    }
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
    service.delete(id, EventOrder::mark()).unwrap();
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
    service.delete(id, EventOrder::mark()).unwrap();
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
