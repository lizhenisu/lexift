//! The main inbox carries commands in arrival order. GPUI callbacks cannot
//! await capacity while borrowing their window. Keep at most one pending
//! notification for each independent single-owner transition when full.
//! A full inbox guarantees a wake, with no extra tasks, timers, or observers.
use super::ActionRequest;
use async_channel::{Receiver, Sender, TrySendError};
use std::{
    ops::Deref,
    sync::{Arc, Mutex},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Transition {
    Tray,
    ImageFocus,
    Closed,
    OcrEnd,
    StudioEnd,
    StudioFocus,
    Parameters,
    SheetFocus,
    Regions,
    Offer,
    Delay,
    ScrollPreview,
    ScrollExit,
    InkMode,
    InkRaise,
    InkFrame,
    InkFault,
    InkClose,
    InkRelease,
    InkLayout,
}

#[derive(Clone)]
pub(super) struct Dispatch {
    channel: Sender<ActionRequest>,
    pending: Arc<Mutex<Vec<(Transition, ActionRequest)>>>,
}

impl Deref for Dispatch {
    type Target = Sender<ActionRequest>;
    fn deref(&self) -> &Self::Target {
        &self.channel
    }
}

impl Dispatch {
    pub(super) fn channel() -> (Self, Receiver<ActionRequest>) {
        let (channel, receive) = async_channel::bounded(32);
        (
            Self {
                channel,
                pending: Default::default(),
            },
            receive,
        )
    }

    /// Only terminal events or state reconciliation may be coalesced.
    /// The consuming controller still checks request and session identities.
    pub(super) fn post(&self, kind: Transition, event: ActionRequest) {
        // Serialize observing a full channel with draining the overflow.
        // Otherwise the receiver can consume its last wake before insertion.
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if !matches!(self.channel.try_send(event), Err(TrySendError::Full(_))) {
            return;
        }
        if let Some((_, old)) = pending.iter_mut().find(|(key, _)| *key == kind) {
            *old = event;
        } else {
            pending.push((kind, event));
        }
    }

    /// Drain just the snapshot present on wake. Later arrivals cannot
    /// starve the ordinary queue, even when a provider fails repeatedly.
    pub(super) fn on_wake(
        &self,
        first: ActionRequest,
    ) -> impl Iterator<Item = ActionRequest> + use<> {
        let batch = std::mem::take(&mut *self.pending.lock().unwrap_or_else(|e| e.into_inner()));
        std::iter::once(first).chain(batch.into_iter().map(|(_, event)| event))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saturated_inbox_coalesces_floods_and_accepts_new_work_during_dispatch() {
        let (tx, rx) = Dispatch::channel();
        for _ in 0..32 {
            assert!(tx.try_send(ActionRequest::Suspend).is_ok());
        }
        for id in 1..=5000 {
            tx.post(Transition::InkFrame, ActionRequest::KeysLost(id));
            tx.post(Transition::Closed, ActionRequest::Closed);
        }
        tx.post(Transition::StudioEnd, ActionRequest::ReleasePages);
        assert_eq!(tx.pending.lock().unwrap().len(), 3);
        let mut pending = tx.on_wake(rx.try_recv().unwrap());
        assert!(matches!(pending.next(), Some(ActionRequest::Suspend)));
        tx.post(Transition::InkFrame, ActionRequest::KeysLost(5001));
        tx.post(Transition::InkFrame, ActionRequest::KeysLost(5002));
        assert!(matches!(
            pending.next(),
            Some(ActionRequest::KeysLost(5000))
        ));
        assert!(matches!(pending.next(), Some(ActionRequest::Closed)));
        assert!(matches!(pending.next(), Some(ActionRequest::ReleasePages)));
        assert!(pending.next().is_none());
        let mut next = tx.on_wake(rx.try_recv().unwrap());
        assert!(matches!(next.next(), Some(ActionRequest::Suspend)));
        assert!(matches!(next.next(), Some(ActionRequest::KeysLost(5002))));
        assert!(next.next().is_none());
        assert_eq!(rx.len(), 31);
        drop(rx);
        tx.post(Transition::Closed, ActionRequest::Closed);
        assert!(tx.pending.lock().unwrap().is_empty());
    }
}
