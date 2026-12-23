use super::{Admission, Next, SaveState, admission, outcome};
use lexift_translation::Error;

#[test]
fn an_early_timer_cannot_consume_the_only_settings_deadline() {
    use super::{Duration, Instant, WAIT, await_deadline};
    use std::cell::Cell;

    let start = Instant::now();
    let end = start + WAIT;
    let now = Cell::new(start);
    let mut delays = Vec::new();
    futures_lite::future::block_on(await_deadline(
        end,
        || now.get(),
        |delay| {
            delays.push(delay);
            now.set(match delays.len() {
                1 => end - Duration::from_millis(6),
                2 => end - Duration::from_micros(70),
                3 => end,
                _ => panic!("timer scheduled after the deadline"),
            });
            std::future::ready(())
        },
    ));
    assert_eq!(
        delays,
        [WAIT, Duration::from_millis(6), Duration::from_millis(1)]
    );
    for at in [end, end + WAIT] {
        futures_lite::future::block_on(await_deadline(
            end,
            || at,
            |_| -> std::future::Ready<()> { panic!("expired wait must post immediately") },
        ));
    }
}

#[test]
fn only_the_original_durable_commit_can_continue_quit() {
    let receipt = SaveState::Committed(8);
    assert_eq!(outcome(8, SaveState::Writing(8), false), Next::Waiting);
    assert_eq!(outcome(8, receipt, false), Next::RetryQuit);
    assert_eq!(outcome(8, receipt, true), Next::Timeout);
    assert_eq!(outcome(8, SaveState::Writing(8), true), Next::Timeout);
    for state in [
        SaveState::Idle,
        SaveState::Writing(9),
        SaveState::Committed(7),
        SaveState::Failed(9, Error::Storage),
    ] {
        assert_eq!(outcome(8, state, false), Next::Superseded);
    }
    assert_eq!(
        outcome(8, SaveState::Failed(8, Error::Busy), false),
        Next::Failed
    );
}

#[test]
fn approval_does_not_consume_an_inflight_write_or_a_newer_draft() {
    for approved in [false, true] {
        for dirty in [false, true] {
            assert_eq!(
                admission(SaveState::Writing(4), None, dirty, false, approved),
                Admission::Watch(4)
            );
        }
        assert_eq!(
            admission(SaveState::Committed(4), None, true, false, approved),
            Admission::Confirm
        );
    }
    assert_eq!(
        admission(SaveState::Idle, None, true, true, false),
        Admission::Hold
    );
    assert_eq!(
        admission(SaveState::Idle, None, true, true, true),
        Admission::Finish
    );
}

#[test]
fn a_queued_quit_after_failure_or_timeout_cannot_silently_exit() {
    let failure = SaveState::Failed(2, Error::Storage);
    assert_eq!(
        admission(failure, None, false, false, false),
        Admission::Warn(2)
    );
    assert_eq!(
        admission(SaveState::Writing(2), Some(2), false, false, false),
        Admission::Hold
    );
    for state in [failure, SaveState::Committed(2)] {
        assert_eq!(
            admission(state, Some(2), false, false, false),
            Admission::Confirm
        );
    }
    assert_eq!(
        admission(SaveState::Writing(3), Some(2), false, false, false),
        Admission::Watch(3)
    );
    assert_eq!(
        admission(SaveState::Committed(3), Some(2), false, false, false),
        Admission::Finish
    );
}
