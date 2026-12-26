//! An explicit Start has two independent prerequisites. The recorder can
//! prepare the writer and bind the target while the UI finishes presenting.
//! A single-use confirmation is still mandatory before authorizing frames.
use super::{Allowed, Gate, Recorder, Windows};
use crate::{Control, Error, Identity, Result};
use std::{
    sync::{
        Arc, Mutex, Weak,
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    time::Duration,
};

/// Dropping this object closes the wait without granting access. The
/// recording task is the sole receiver. No user input thread ever waits.
#[must_use = "confirm presentation or drop to cancel this start"]
pub struct StartPresentation {
    gate: Weak<Mutex<Gate>>,
    owner: Identity,
    epoch: u64,
}

impl StartPresentation {
    fn take(&self) -> Result<SyncSender<()>> {
        let gate = self.gate.upgrade().ok_or(Error::Stale)?;
        let mut gate = gate.lock().unwrap();
        if gate.closed
            || gate.cancelling
            || gate.latest != Some(self.owner)
            || gate.window_epoch != self.epoch
            || gate.windows != Windows::Stable
            || !matches!(gate.allowed, Allowed::Waiting)
        {
            return Err(Error::Stale);
        }
        gate.presentation.take().ok_or(Error::Stale)
    }

    /// Call only after validating the painted scene and its owners.
    pub fn presented(self) -> Result<()> {
        self.take()?.try_send(()).map_err(|_| Error::Stale)
    }
}

impl Drop for StartPresentation {
    fn drop(&mut self) {
        // Never touch the sender belonging to a newer request.
        let _ = self.take();
    }
}

pub(crate) struct PresentationWait(Receiver<()>);

impl PresentationWait {
    pub(crate) fn confirm(self, gate: &Mutex<Gate>, id: Identity, epoch: u64) -> Result<()> {
        // In particular, cancellation and shutdown drop the only sender.
        // Do not hold the service lock while waiting for the UI thread.
        self.0
            .recv_timeout(Duration::from_secs(8))
            .map_err(|error| match error {
                RecvTimeoutError::Timeout => Error::PermissionDenied,
                RecvTimeoutError::Disconnected => Error::Stale,
            })?;
        match gate.lock().unwrap().window_ticket(id)? {
            Some(current) if current == epoch => Ok(()),
            _ => Err(Error::Stale),
        }
    }
}

impl Recorder {
    /// Starts work only for the current ready operation. No capture pool,
    /// session, frame or audio segment is opened by this request alone.
    pub fn start_pending_presentation(&self, id: Identity) -> Result<StartPresentation> {
        let (tx, rx) = sync_channel(1);
        let epoch = self.enqueue_control(id, Control::Start, Some((tx, PresentationWait(rx))))?;
        Ok(StartPresentation {
            gate: Arc::downgrade(&self.gate),
            owner: id,
            epoch,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::Message;
    use std::sync::mpsc::TryRecvError;

    fn ready() -> (Recorder, Receiver<Message>, Identity) {
        let (sender, commands) = sync_channel(1);
        let id = Identity {
            session: 77,
            operation: 3,
            request: 2,
        };
        let gate = Arc::new(Mutex::new(Gate {
            allowed: Allowed::Ready,
            latest: Some(Identity { request: 1, ..id }),
            window_epoch: 7,
            ..Gate::default()
        }));
        (Recorder { sender, gate }, commands, id)
    }

    fn pending(
        service: &Recorder,
        commands: &Receiver<Message>,
        id: Identity,
    ) -> (StartPresentation, PresentationWait) {
        let confirmation = service.start_pending_presentation(id).unwrap();
        let Message::Control(actual, Control::Start, 7, Some(wait)) = commands.try_recv().unwrap()
        else {
            panic!("expected an unconfirmed start")
        };
        assert_eq!(id, actual);
        assert_eq!(wait.0.try_recv(), Err(TryRecvError::Empty));
        (confirmation, wait)
    }

    #[test]
    fn only_a_presented_start_can_pass_with_the_original_window_epoch() {
        for (cancel, epoch, success) in [(false, 7, true), (false, 8, false), (true, 7, false)] {
            let (service, commands, id) = ready();
            let (confirm, wait) = pending(&service, &commands, id);
            assert!(matches!(
                service.start_pending_presentation(id),
                Err(Error::Stale)
            ));
            let next = Identity { request: 3, ..id };
            assert_eq!(service.control(next, Control::Start), Err(Error::Busy));
            assert!(matches!(service.begin_window_change(id), Err(Error::Busy)));
            confirm.presented().unwrap();
            if cancel {
                service.release(next).unwrap()
            }
            assert_eq!(wait.confirm(&service.gate, id, epoch).is_ok(), success);
        }
    }

    #[test]
    fn abandoned_presentation_release_and_shutdown_disconnect_the_waiter() {
        for choice in 0..3 {
            let (service, commands, id) = ready();
            let (confirm, wait) = pending(&service, &commands, id);
            match choice {
                0 => drop(confirm),
                1 => {
                    service.release(id).unwrap();
                    assert_eq!(confirm.presented(), Err(Error::Stale));
                }
                _ => {
                    service.shutdown(Box::new(|| {})).unwrap();
                    assert_eq!(confirm.presented(), Err(Error::Stale));
                }
            }
            assert_eq!(wait.0.try_recv(), Err(TryRecvError::Disconnected));
            assert_eq!(wait.confirm(&service.gate, id, 7), Err(Error::Stale));
        }
    }

    #[test]
    fn delayed_confirmation_cannot_complete_or_discard_a_replacement() {
        let (service, commands, id) = ready();
        let (stale, closed) = pending(&service, &commands, id);
        // Model retirement followed by another request on the same service.
        service.release(id).unwrap();
        assert!(matches!(commands.try_recv(), Ok(Message::Wake)));
        {
            let mut gate = service.gate.lock().unwrap();
            gate.cancelling = false;
            gate.allowed = Allowed::Ready;
            gate.latest = Some(Identity {
                operation: 4,
                request: 1,
                ..id
            });
        }
        let current = Identity { operation: 4, ..id };
        let (confirm, wait) = pending(&service, &commands, current);
        assert_eq!(stale.presented(), Err(Error::Stale));
        assert_eq!(closed.0.try_recv(), Err(TryRecvError::Disconnected));
        assert_eq!(wait.0.try_recv(), Err(TryRecvError::Empty));
        confirm.presented().unwrap();
        wait.confirm(&service.gate, current, 7).unwrap();
    }

    #[test]
    fn full_mailbox_never_installs_a_confirmation_or_loses_cancellation() {
        let (service, commands, id) = ready();
        service.sender.try_send(Message::Wake).unwrap();
        assert!(matches!(
            service.start_pending_presentation(id),
            Err(Error::Busy)
        ));
        assert!(service.gate.lock().unwrap().presentation.is_none());
        assert!(matches!(commands.try_recv(), Ok(Message::Wake)));
        let (confirm, wait) = pending(&service, &commands, id);
        service.sender.try_send(Message::Wake).unwrap();
        service.release(id).unwrap();
        assert_eq!(wait.0.try_recv(), Err(TryRecvError::Disconnected));
        assert_eq!(confirm.presented(), Err(Error::Stale));
    }
}
