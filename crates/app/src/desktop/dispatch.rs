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
    SettingsExit,
    OcrEnd,
    StudioEnd,
    StudioFocus,
    RecordingLost,
    Parameters,
    SheetFocus,
    Regions,
    Offer,
    Delay,
    ScrollPreview,
    ScrollExit,
    PinMenuEnd(u64),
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
        // One pin menu is mounted at a time. Its serial increases across
        // all pin owners. Keep one terminal slot, and never let a late blur
        // or cancellation from a previous menu replace the current choice.
        if let Transition::PinMenuEnd(serial) = kind
            && let Some((Transition::PinMenuEnd(current), saved)) = pending
                .iter_mut()
                .find(|(key, _)| matches!(key, Transition::PinMenuEnd(_)))
        {
            if serial > *current {
                *current = serial;
                *saved = event;
            }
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
    fn settings_exit_receipts_survive_a_full_inbox_without_duplicate_wakes() {
        let (tx, rx) = Dispatch::channel();
        for _ in 0..rx.capacity().unwrap() {
            assert!(tx.try_send(ActionRequest::Suspend).is_ok());
        }
        for _ in 0..128 {
            tx.post(Transition::SettingsExit, ActionRequest::CheckSettingsExit);
        }
        tx.post(Transition::Closed, ActionRequest::Closed);
        let mut pending = tx.on_wake(rx.try_recv().unwrap());
        assert!(matches!(pending.next(), Some(ActionRequest::Suspend)));
        assert!(matches!(
            pending.next(),
            Some(ActionRequest::CheckSettingsExit)
        ));
        assert!(matches!(pending.next(), Some(ActionRequest::Closed)));
        assert!(pending.next().is_none());
        assert_eq!(rx.len(), 31);
    }

    #[test]
    fn recording_pins_loss_survives_a_full_inbox_independently_of_studio_close() {
        use super::super::recording::Input;
        let (tx, rx) = Dispatch::channel();
        for _ in 0..rx.capacity().unwrap() {
            assert!(tx.try_send(ActionRequest::Suspend).is_ok());
        }
        tx.post(Transition::StudioEnd, ActionRequest::Closed);
        for _ in 0..128 {
            tx.post(
                Transition::RecordingLost,
                ActionRequest::Recording(Input::Lost(42)),
            );
        }
        let mut pending = tx.on_wake(rx.try_recv().unwrap());
        assert!(matches!(pending.next(), Some(ActionRequest::Suspend)));
        assert!(matches!(pending.next(), Some(ActionRequest::Closed)));
        assert!(matches!(
            pending.next(),
            Some(ActionRequest::Recording(Input::Lost(42)))
        ));
        assert!(pending.next().is_none());
    }

    #[test]
    fn saturating_pin_menus_keeps_one_slot_and_never_replaces_a_newer_owner() {
        use super::super::pictures::{CopyGuard, Input};
        use lexift_picture_ui::{PinCommand, PinMenuEvent};
        let (tx, rx) = Dispatch::channel();
        for _ in 0..rx.capacity().unwrap() {
            assert!(tx.try_send(ActionRequest::Suspend).is_ok());
        }
        let post = |serial, event| {
            tx.post(
                Transition::PinMenuEnd(serial),
                ActionRequest::Pictures(Input::Popup(serial, event, CopyGuard::default())),
            );
        };
        for serial in 1..5000 {
            post(serial, PinMenuEvent::Choose(PinCommand::CancelCopy(1)));
        }
        post(5000, PinMenuEvent::Choose(PinCommand::CloseCopy(2)));
        post(4999, PinMenuEvent::Choose(PinCommand::CancelCopy(2)));
        post(5000, PinMenuEvent::Dismiss);
        tx.post(Transition::Closed, ActionRequest::Closed);
        assert_eq!(tx.pending.lock().unwrap().len(), 2);
        let mut events = tx.on_wake(rx.try_recv().unwrap());
        assert!(matches!(events.next(), Some(ActionRequest::Suspend)));
        assert!(matches!(
            events.next(),
            Some(ActionRequest::Pictures(Input::Popup(
                5000,
                PinMenuEvent::Choose(PinCommand::CloseCopy(2)),
                _
            )))
        ));
        assert!(matches!(events.next(), Some(ActionRequest::Closed)));
        assert!(events.next().is_none());
    }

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
