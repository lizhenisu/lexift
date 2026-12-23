//! Sequence numbers stay within the observer and admission gate. Settings refer
//! only to the particular failed read they were offered.
use crate::{Error, Result, gate::Gate};
use lexift_history::{EventOrder, clipboard::MAX_ENTRY_BYTES};
use lexift_platform::clipboard;
use std::time::Instant;

pub(super) fn stable_owner(
    expected: u32,
    mut version: impl FnMut() -> Option<u32>,
    owner: impl FnOnce() -> Option<u32>,
) -> Option<u32> {
    if !clipboard::version_matches(expected, version()) {
        return None;
    }
    let pid = owner().filter(|pid| *pid != 0)?;
    clipboard::version_matches(expected, version()).then_some(pid)
}

#[derive(Default)]
pub(super) struct Observer {
    completed: Option<u32>,
}

impl Observer {
    #[cfg(test)]
    pub fn read(
        &mut self,
        gate: &Gate,
        retry: Option<(EventOrder, Instant)>,
        version: impl FnOnce() -> Option<u32>,
        payload: impl FnOnce(u32, usize) -> std::result::Result<Option<String>, clipboard::Error>,
    ) -> Result<()> {
        self.read_with_owner(gate, retry, version, |_| None, payload)
    }

    #[cfg(test)]
    pub fn read_with_owner(
        &mut self,
        gate: &Gate,
        retry: Option<(EventOrder, Instant)>,
        version: impl FnOnce() -> Option<u32>,
        owner: impl FnOnce(u32) -> Option<u32>,
        payload: impl FnOnce(u32, usize) -> std::result::Result<Option<String>, clipboard::Error>,
    ) -> Result<()> {
        let epoch = gate.receiving_epoch().ok_or(Error::Cancelled)?;
        self.read_at(gate, epoch, retry, version, owner, payload)
    }

    pub fn read_at(
        &mut self,
        gate: &Gate,
        epoch: u64,
        retry: Option<(EventOrder, Instant)>,
        version: impl FnOnce() -> Option<u32>,
        owner: impl FnOnce(u32) -> Option<u32>,
        payload: impl FnOnce(u32, usize) -> std::result::Result<Option<String>, clipboard::Error>,
    ) -> Result<()> {
        if gate.receiving_epoch() != Some(epoch) {
            return Err(Error::Cancelled);
        }
        let failed = gate.retry(epoch);
        let expected = if let Some((id, deadline)) = retry {
            let (_, sequence) = failed
                .filter(|(token, _)| *token == id)
                .ok_or(Error::Changed)?;
            if Instant::now() >= deadline {
                return Err(Error::ReadFailed(id));
            }
            Some(sequence)
        } else {
            None
        };
        let current = version();
        if let Some(seq) = expected
            && !clipboard::version_matches(seq, current)
        {
            gate.set_retry(epoch, seq, None);
            return Err(Error::Changed);
        }
        let Some(sequence) = current.filter(|s| *s != 0) else {
            return Ok(());
        };
        if self.completed == Some(sequence)
            || retry.is_none() && failed.is_some_and(|(_, seq)| seq == sequence)
        {
            return Ok(());
        }
        if !gate.observe(epoch, sequence, owner) {
            return Err(Error::Cancelled);
        }
        // The platform checks again under the clipboard lock, before and
        // after examining exclusion formats and materializing Unicode.
        let data = payload(sequence, MAX_ENTRY_BYTES);
        let revoked = !gate.allows_read(epoch, sequence);
        if revoked || retry.is_some_and(|(_, deadline)| Instant::now() >= deadline) {
            if let Ok(Some(text)) = data {
                drop(zeroize::Zeroizing::new(text));
            }
            return Err(match retry {
                Some((id, _)) if !revoked => Error::ReadFailed(id),
                _ => Error::Cancelled,
            });
        }
        let result = match data {
            Ok(Some(text)) => gate.deliver(epoch, sequence, text),
            Ok(None) | Err(clipboard::Error::Sensitive) => Ok(()),
            Err(clipboard::Error::Changed) if retry.is_none() => Ok(()),
            Err(clipboard::Error::Changed) => Err(Error::Changed),
            Err(clipboard::Error::TooLarge) => Err(Error::TooLarge),
            Err(_) => Err(Error::ReadFailed(EventOrder::mark())),
        };
        let token = if let Err(Error::ReadFailed(id)) = result {
            Some(id)
        } else {
            None
        };
        if !gate.set_retry(epoch, sequence, token) {
            return Err(Error::Cancelled);
        }
        result?;
        self.completed = Some(sequence);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn rejected(observer: &mut Observer, gate: &Gate, version: u32) -> EventOrder {
        let result = observer.read(
            gate,
            None,
            || Some(version),
            |seq, limit| {
                assert_eq!(seq, version);
                assert_eq!(limit, MAX_ENTRY_BYTES);
                Err(clipboard::Error::Busy)
            },
        );
        let Err(Error::ReadFailed(token)) = result else {
            panic!("missing read error")
        };
        token
    }

    fn retry(token: EventOrder) -> Option<(EventOrder, Instant)> {
        Some((token, Instant::now() + Duration::from_secs(1)))
    }

    #[test]
    fn owner_is_usable_only_between_equal_nonzero_versions() {
        for start in [None, Some(0), Some(4)] {
            assert_eq!(
                stable_owner(5, || start, || panic!("invalid version")),
                None
            );
        }
        for (last, pid, expected) in [
            (None, Some(22), None),
            (Some(6), Some(22), None),
            (Some(5), None, None),
            (Some(5), Some(0), None),
            (Some(5), Some(22), Some(22)),
        ] {
            let mut versions = [Some(5), last].into_iter();
            assert_eq!(
                stable_owner(5, || versions.next().unwrap(), || pid),
                expected
            );
        }
    }

    #[test]
    fn uncertain_acquisition_preserves_proven_foreign_copies_and_original_sequence() {
        let (queue, inbox) = async_channel::bounded(4);
        let gate = Gate::new(queue);
        gate.start();
        let app = std::process::id();
        let target = app + 1;
        let foreign = app + 2;
        let scope = gate.begin_selection(5, target).unwrap();
        assert!(matches!(gate.begin_selection(5, target), Err(Error::Busy)));
        let mut observer = Observer::default();
        for (sequence, owner, data) in [
            (5, None, "original"),
            (6, Some(target), "pending"),
            (7, Some(foreign), "same"),
            (8, Some(app), "own"),
            (9, Some(target), "same"),
            (10, Some(0), "invalid"),
            (11, None, "missing"),
            (12, Some(foreign), "other"),
        ] {
            observer
                .read_with_owner(
                    &gate,
                    None,
                    || Some(sequence),
                    |_| owner,
                    |_, _| Ok(Some(data.into())),
                )
                .unwrap();
        }
        assert!(inbox.is_empty());
        scope.finish_unattributed();
        assert_eq!(inbox.len(), 1);
        let rows = gate.drain();
        assert_eq!(rows.len(), 3);
        assert!(
            rows[0].text.as_str() == "original"
                && rows[1].text.as_str() == "same"
                && rows[2].text.as_str() == "other"
        );
        gate.begin_selection(12, target).unwrap().finish(None, None);
    }

    #[test]
    fn ownership_and_current_session_must_both_survive_a_delayed_read() {
        let app = std::process::id();
        let target = app + 1;
        let foreign = app + 2;
        for (owner, stop, allowed) in [
            (None, false, false),
            (Some(target), false, false),
            (Some(app), false, false),
            (Some(foreign), true, false),
            (Some(foreign), false, true),
        ] {
            let (queue, inbox) = async_channel::bounded(4);
            let gate = Gate::new(queue);
            gate.start();
            let mut observer = Observer::default();
            let scope = gate.begin_selection(11, target).unwrap();
            let result = observer.read_with_owner(
                &gate,
                None,
                || Some(12),
                |_| owner,
                |_, _| {
                    if stop {
                        gate.stop();
                        gate.start();
                    }
                    scope.finish_unattributed();
                    Ok(Some("delayed".into()))
                },
            );
            assert_eq!(result.is_ok(), allowed);
            assert_eq!(inbox.len(), usize::from(allowed));
            assert_eq!(gate.drain().len(), usize::from(allowed));
            if !stop {
                let duplicate =
                    observer.read(&gate, None, || Some(12), |_, _| panic!("late repeat"));
                assert_eq!(duplicate.is_ok(), allowed);
            }
        }
    }

    #[test]
    fn retry_for_an_unresolved_sample_cannot_outlive_its_copy() {
        let (queue, inbox) = async_channel::bounded(4);
        let gate = Gate::new(queue);
        gate.start();
        let epoch = gate.receiving_epoch().unwrap();
        let mut observer = Observer::default();
        let scope = gate.begin_selection(11, 17).unwrap();
        let token = rejected(&mut observer, &gate, 12);
        assert_eq!(gate.retry(epoch), Some((token, 12)));
        scope.finish_unattributed();
        assert!(gate.retry(epoch).is_none());
        assert!(
            matches!(inbox.try_recv(),Ok(crate::service::Command::MonitorError(e,None)) if e==epoch)
        );
        assert!(
            observer
                .read(
                    &gate,
                    retry(token),
                    || Some(12),
                    |_, _| panic!("unresolved")
                )
                .is_err()
        );
        assert!(inbox.is_empty());
    }

    #[test]
    fn abandoned_copy_cancels_its_pending_notification_before_publication() {
        let (queue, inbox) = async_channel::bounded(4);
        let gate = Gate::new(queue);
        let mut observer = Observer::default();
        gate.start();
        let scope = gate.begin();
        let result = observer.read(
            &gate,
            None,
            || Some(42),
            |_, _| {
                drop(scope);
                Ok(Some("temporary".into()))
            },
        );
        assert!(inbox.is_empty());
        assert_eq!(result, Err(Error::Cancelled));
        assert!(gate.drain().is_empty());
    }

    #[test]
    fn retry_is_bound_to_the_observer_generation_and_failed_version() {
        for mode in [
            "next",
            "unavailable",
            "paused",
            "resumed",
            "guarded",
            "superseded",
            "expired",
        ] {
            let (queue, inbox) = async_channel::bounded(4);
            let gate = Gate::new(queue);
            let mut observer = Observer::default();
            gate.start();
            let token = rejected(&mut observer, &gate, 81);
            let mut request = retry(token);
            let mut version = Some(81);
            match mode {
                "next" => version = Some(82),
                "unavailable" => version = None,
                "paused" => gate.stop(),
                "resumed" => {
                    gate.stop();
                    gate.start();
                }
                "guarded" => {
                    gate.begin().finish(Some(81), None);
                    assert!(matches!(
                        inbox.try_recv(),
                        Ok(crate::service::Command::MonitorError(_, None))
                    ));
                }
                "superseded" => {
                    rejected(&mut observer, &gate, 82);
                }
                _ => request = Some((token, Instant::now())),
            }
            let result = observer.read(
                &gate,
                request,
                || version,
                |_, _| panic!("stale payload requested"),
            );
            assert!(result.is_err());
            assert!(inbox.is_empty());
        }
    }

    #[test]
    fn duplicate_notifications_and_stale_retries_do_not_replay_a_copy() {
        let (queue, inbox) = async_channel::bounded(4);
        let gate = Gate::new(queue);
        let mut observer = Observer::default();
        assert_eq!(
            observer.read(
                &gate,
                None,
                || panic!("inactive observer"),
                |_, _| unreachable!()
            ),
            Err(Error::Cancelled)
        );
        gate.start();
        let token = rejected(&mut observer, &gate, 71);
        observer
            .read(&gate, None, || Some(71), |_, _| panic!("implicit retry"))
            .unwrap();
        observer
            .read(
                &gate,
                retry(token),
                || Some(71),
                |_, _| Ok(Some("accepted".into())),
            )
            .unwrap();
        observer
            .read(&gate, None, || Some(71), |_, _| panic!("duplicate"))
            .unwrap();
        assert_eq!(
            observer.read(&gate, retry(token), || Some(71), |_, _| panic!("replay")),
            Err(Error::Changed)
        );
        assert_eq!(inbox.len(), 1);
        let pending = gate.drain();
        assert_eq!(pending.len(), 1);
        assert!(pending[0].text.as_str() == "accepted");
    }

    #[test]
    fn retry_checks_the_same_failure_after_contention_and_drops_late_results() {
        let (queue, inbox) = async_channel::bounded(4);
        let gate = Gate::new(queue);
        gate.start();
        let mut observer = Observer::default();
        let original = rejected(&mut observer, &gate, 45);
        let failed = observer.read(
            &gate,
            retry(original),
            || Some(45),
            |_, _| Err(clipboard::Error::Busy),
        );
        let Err(Error::ReadFailed(current)) = failed else {
            panic!("second denial must stay retryable")
        };
        assert_ne!(original, current);
        assert_eq!(
            observer.read(
                &gate,
                retry(original),
                || Some(45),
                |_, _| panic!("replaced request")
            ),
            Err(Error::Changed)
        );
        let expiry = Instant::now() + Duration::from_millis(10);
        let late = observer.read(
            &gate,
            Some((current, expiry)),
            || Some(45),
            |_, _| {
                std::thread::sleep(Duration::from_millis(18));
                Ok(Some("late result".into()))
            },
        );
        assert_eq!(late, Err(Error::ReadFailed(current)));
        assert!(inbox.is_empty());
        observer
            .read(
                &gate,
                retry(current),
                || Some(45),
                |_, _| Ok(Some("requested".into())),
            )
            .unwrap();
        assert_eq!(inbox.len(), 1);
        let rows = gate.drain();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].text.as_str() == "requested");
    }

    #[test]
    fn excluded_or_changed_data_is_never_admitted_by_a_retry() {
        for error in [
            clipboard::Error::Sensitive,
            clipboard::Error::Changed,
            clipboard::Error::TooLarge,
        ] {
            let (queue, inbox) = async_channel::bounded(4);
            let gate = Gate::new(queue);
            gate.start();
            let mut observer = Observer::default();
            let token = rejected(&mut observer, &gate, 3);
            let outcome = observer.read(&gate, retry(token), || Some(3), |_, _| Err(error));
            assert_eq!(outcome.is_ok(), error == clipboard::Error::Sensitive);
            assert!(inbox.is_empty());
            assert!(
                observer
                    .read(
                        &gate,
                        retry(token),
                        || Some(3),
                        |_, _| panic!("stale retry")
                    )
                    .is_err()
            );
        }
    }
}
