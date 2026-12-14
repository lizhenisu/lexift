//! Use a fake registration lease. No desktop, keystrokes, or real hotkeys.
use super::*;
use FeatureKey::{Capture, Ocr, Translate};

fn alt(key: &str) -> Shortcut {
    Shortcut::new(false, true, false, false, key).unwrap()
}
fn shared() -> Worker {
    Worker {
        thread: Mutex::new(None),
        stop: AtomicBool::new(false),
        active: Mutex::new(BTreeMap::new()),
    }
}
fn change(
    key: FeatureKey,
    next: Option<Shortcut>,
) -> (Change, Arc<AtomicU8>, Receiver<Result<()>>) {
    let (done, worker) = bounded(1);
    let decision = Arc::new(AtomicU8::new(HOLD));
    (
        Change {
            key,
            next,
            decision: decision.clone(),
            done,
        },
        decision,
        worker,
    )
}
fn issue(
    registry: &mut Registry<()>,
    state: &Worker,
    key: FeatureKey,
    chord: Option<Shortcut>,
    verdict: u8,
) {
    let (change, decision, done) = change(key, chord);
    registry.reserve(change, |_, _| Ok(())).unwrap();
    decision.store(verdict, Ordering::Release);
    registry.settle(state);
    done.recv_blocking().unwrap().unwrap();
}
fn pack(chord: Shortcut) -> isize {
    let (mods, key) = chord.parts();
    ((key << 16) | mods) as isize
}

#[test]
fn independent_transactions_hold_old_bindings_until_commit() {
    let state = shared();
    let mut keys = Registry::new();
    issue(&mut keys, &state, Translate, Some(alt("X")), COMMIT);
    issue(&mut keys, &state, Ocr, Some(alt("T")), COMMIT);
    let first = keys.active[&Translate].id as usize;
    let (request, decision, completion) = change(Translate, Some(alt("F2")));
    keys.reserve(request, |_, _| Ok(())).unwrap();
    let replacement = keys.pending[&Translate].lease.as_ref().unwrap().id as usize;
    assert_eq!(keys.dispatched(first, pack(alt("X"))), Some(Translate));
    assert_eq!(keys.dispatched(first, pack(alt("T"))), None);
    assert_eq!(keys.dispatched(replacement, pack(alt("F2"))), None);
    assert_eq!(
        keys.reserve(change(Translate, None).0, |_, _| Ok(()))
            .unwrap_err()
            .kind(),
        ErrorKind::WouldBlock
    );
    for chord in [alt("X"), alt("F2")] {
        assert_eq!(
            keys.reserve(change(Capture, Some(chord)).0, |_, _| Ok(()))
                .unwrap_err()
                .raw_os_error(),
            Some(1409)
        );
    }
    issue(&mut keys, &state, Ocr, Some(alt("Y")), COMMIT);
    decision.store(COMMIT, Ordering::Release);
    keys.settle(&state);
    completion.recv_blocking().unwrap().unwrap();
    assert_eq!(keys.dispatched(first, pack(alt("X"))), None);
    assert_eq!(
        keys.dispatched(replacement, pack(alt("F2"))),
        Some(Translate)
    );
    assert_eq!(state.active.lock().unwrap()[&Ocr], alt("Y"));
}

#[test]
fn rollback_conflict_and_cancel_never_consume_existing_key() {
    let state = shared();
    let mut keys = Registry::new();
    issue(&mut keys, &state, Translate, Some(alt("X")), COMMIT);
    let original = keys.active[&Translate].id;
    let change_to_y = || change(Translate, Some(alt("Y")));
    let e = keys
        .reserve(change_to_y().0, |_, _| {
            Err(io::Error::from_raw_os_error(1409))
        })
        .unwrap_err();
    assert_eq!(e.raw_os_error(), Some(1409));
    issue(&mut keys, &state, Translate, Some(alt("Y")), CANCEL);
    issue(&mut keys, &state, Translate, None, CANCEL);
    issue(&mut keys, &state, Translate, Some(alt("X")), COMMIT);
    let (aborted, stop, _) = change_to_y();
    stop.store(CANCEL, Ordering::Release);
    assert_eq!(
        keys.reserve(aborted, |_, _| unreachable!())
            .unwrap_err()
            .kind(),
        ErrorKind::Interrupted
    );
    assert_eq!(state.active.lock().unwrap()[&Translate], alt("X"));
    assert_eq!(keys.active[&Translate].id, original);
    issue(&mut keys, &state, Translate, None, COMMIT);
    assert!(state.active.lock().unwrap().is_empty() && keys.active.is_empty());
}

#[test]
fn wrap_avoids_active_and_reserved_ids_and_rejects_plain_letters() {
    let state = shared();
    let mut keys = Registry::new();
    issue(&mut keys, &state, Ocr, Some(alt("T")), COMMIT);
    let (reserved, _, _) = change(Translate, Some(alt("X")));
    keys.reserve(reserved, |_, _| Ok(())).unwrap();
    keys.last_id = 0xbfff;
    issue(&mut keys, &state, Capture, Some(alt("S")), COMMIT);
    assert_eq!(keys.active[&Capture].id, 3);
    let plain = Shortcut::new(false, false, false, false, "Z").unwrap();
    assert_eq!(
        keys.reserve(change(Capture, Some(plain)).0, |_, _| unreachable!())
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
}
