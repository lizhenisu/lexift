//! Sequence numbers stay on the observer thread. A settings action refers
//! only to the particular failed read it was offered.
use crate::{Error, Result, gate::Gate};
use lexift_history::{EventOrder, clipboard::MAX_ENTRY_BYTES};
use lexift_platform::clipboard;
use std::time::Instant;

#[derive(Clone, Copy)]
struct Failure {
    id: EventOrder,
    epoch: u64,
    sequence: u32,
}

#[derive(Default)]
pub(super) struct Observer {
    completed: Option<u32>,
    failed: Option<Failure>,
}

impl Observer {
    pub(super) fn read(
        &mut self,
        gate: &Gate,
        retry: Option<(EventOrder, Instant)>,
        version: impl FnOnce() -> Option<u32>,
        payload: impl FnOnce(u32, usize) -> std::result::Result<Option<String>, clipboard::Error>,
    ) -> Result<()> {
        let epoch = gate.receiving_epoch().ok_or(Error::Cancelled)?;
        let expected = if let Some((id, deadline)) = retry {
            let prior = self
                .failed
                .filter(|f| f.id == id && f.epoch == epoch)
                .ok_or(Error::Changed)?;
            if Instant::now() >= deadline {
                return Err(Error::ReadFailed(id));
            }
            Some(prior.sequence)
        } else {
            None
        };
        let current = version();
        if expected.is_some_and(|seq| !clipboard::version_matches(seq, current)) {
            self.failed = None;
            return Err(Error::Changed);
        }
        let Some(sequence) = current.filter(|s| *s != 0) else {
            return Ok(());
        };
        if self.completed == Some(sequence)
            || retry.is_none()
                && self
                    .failed
                    .is_some_and(|f| f.epoch == epoch && f.sequence == sequence)
        {
            return Ok(());
        }
        if !gate.allows_read(epoch, sequence) {
            return Err(Error::Cancelled);
        }
        // The platform checks again under the clipboard lock, before and
        // after examining exclusion formats and materializing Unicode.
        let data = payload(sequence, MAX_ENTRY_BYTES);
        if let Some((id, deadline)) = retry
            && Instant::now() >= deadline
        {
            if let Ok(Some(text)) = data {
                drop(zeroize::Zeroizing::new(text));
            }
            return Err(Error::ReadFailed(id));
        }
        self.failed = None;
        match data {
            Ok(Some(text)) => gate.deliver(epoch, sequence, text)?,
            Ok(None) | Err(clipboard::Error::Sensitive) => {}
            Err(clipboard::Error::Changed) if retry.is_none() => {}
            Err(clipboard::Error::Changed) => return Err(Error::Changed),
            Err(clipboard::Error::TooLarge) => return Err(Error::TooLarge),
            Err(_) => {
                let id = EventOrder::mark();
                self.failed = Some(Failure {
                    id,
                    epoch,
                    sequence,
                });
                return Err(Error::ReadFailed(id));
            }
        }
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
                "guarded" => gate.begin().finish(Some(81), None),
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
