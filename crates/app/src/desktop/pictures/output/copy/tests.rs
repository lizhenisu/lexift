use super::{
    ActionRequest, Arc, AtomicBool, Copies, Dispatch, Error, Input, Request, Ticket, forward,
    images,
};
use futures_lite::future::{block_on, poll_once};

fn request(window: u64, id: u64) -> Request {
    let mut history = images::History::new();
    let origin = history.origin().unwrap();
    Request {
        ticket: Ticket::new(window, id, Arc::new(AtomicBool::new(false))),
        history: history.begin(origin),
        origin,
    }
}

#[test]
fn close_and_late_cancel_do_not_retire_the_replacement() {
    let mut copies = Copies {
        current: Some(request(1, 12)),
        ..Default::default()
    };
    assert!(!copies.owns(1, 13));
    assert!(copies.cancel(2, None).is_none());
    assert!(copies.cancel(1, Some(11)).is_none());
    let first = copies.cancel(1, Some(12)).unwrap();
    assert!(first.ticket.cancelled());
    assert!(first.history.is_some());
    copies.current = Some(request(1, 13));
    assert!(copies.cancel(1, Some(12)).is_none());
    assert!(copies.owns(1, 13));
    let replacement = copies.cancel(1, None).unwrap();
    assert!(replacement.ticket.cancelled());
    assert!(copies.cancel(1, None).is_none());
    copies.current = Some(request(2, 13));
    assert!(copies.cancel(1, None).is_none());
    assert!(copies.owns(2, 13));
}

#[test]
fn copy_result_waits_for_saturated_dispatch_without_dropping_the_only_notification() {
    let (sender, receiver) = Dispatch::channel();
    let count = receiver.capacity().unwrap();
    for _ in 0..count {
        assert!(sender.try_send(ActionRequest::Suspend).is_ok());
    }
    let (tx, rx) = async_channel::bounded(1);
    block_on(async {
        let mut completion = std::pin::pin!(forward(
            sender,
            Input::Copied(8, 3),
            tx,
            Err(Error::Cancelled),
        ));
        assert!(poll_once(&mut completion).await.is_none());
        assert!(matches!(rx.try_recv(), Ok(Err(Error::Cancelled))));
        assert!(matches!(receiver.try_recv(), Ok(ActionRequest::Suspend)));
        assert!(poll_once(&mut completion).await.is_some());
    });
    let mut remaining = 0;
    while let Ok(event) = receiver.try_recv() {
        if matches!(event, ActionRequest::Pictures(Input::Copied(8, 3))) {
            remaining += 1;
        }
    }
    assert_eq!(remaining, 1);
}

#[test]
fn dropped_copy_receiver_suppresses_a_late_completion() {
    let (sender, inbox) = Dispatch::channel();
    let (tx, rx) = async_channel::bounded(1);
    drop(rx);
    block_on(forward(
        sender,
        Input::Copied(8, 3),
        tx,
        Err(Error::Cancelled),
    ));
    assert!(inbox.is_empty());
}

#[test]
fn queued_menu_outputs_keep_the_version_from_the_click() {
    use super::{CopyGuard, OutputKind, PinMenuEvent, ui::PinCommand};
    use std::cell::Cell;
    for kind in [OutputKind::Copy, OutputKind::Ocr] {
        let version = Cell::new(470_u32);
        let read = || Some(version.get());
        let (dispatch, inbox) = Dispatch::channel();
        let choice = PinMenuEvent::Choose(PinCommand::Output(kind));
        assert!(dispatch.try_send(ActionRequest::Suspend).is_ok());
        let guard = CopyGuard::menu(choice, None, true, read);
        assert!(
            dispatch
                .try_send(ActionRequest::Pictures(Input::Popup(3, choice, guard)))
                .is_ok()
        );
        version.set(471);
        assert!(matches!(inbox.try_recv(), Ok(ActionRequest::Suspend)));
        let Ok(ActionRequest::Pictures(Input::Popup(3, event, queued))) = inbox.try_recv() else {
            panic!("expected the original copy request");
        };
        assert_eq!(event, choice);
        assert_eq!(queued.version, Some(470));
        assert!(!lexift_platform::clipboard::version_matches(
            queued.version.unwrap(),
            read()
        ));
        let retry = CopyGuard::menu(choice, None, true, read);
        assert_eq!(retry.version, Some(471));
        let inactive = CopyGuard::menu(choice, None, false, || panic!("lost focus"));
        assert!(inactive.version.is_none());
        let other = CopyGuard::menu(PinMenuEvent::Dismiss, None, true, || panic!("no copy"));
        assert!(other.version.is_none());
    }
}

#[test]
fn the_menu_and_editor_read_versions_only_for_requested_writes() {
    use super::{CopyGuard, OutputKind, PinMenuEvent, ui::PinCommand};
    let view = PinMenuEvent::Choose(PinCommand::Output(OutputKind::ViewText));
    assert!(
        CopyGuard::menu(view, None, true, || panic!("view only"))
            .version
            .is_none()
    );
    for kind in OutputKind::ALL {
        for enabled in [false, true] {
            for supplied in [None, Some(0), Some(117)] {
                let mut read = false;
                let mut foreground = false;
                let guard = CopyGuard::input(
                    kind,
                    enabled,
                    || {
                        foreground = true;
                        None
                    },
                    || {
                        read = true;
                        supplied
                    },
                );
                let pin = kind == OutputKind::Pin && enabled;
                let copies = matches!(kind, OutputKind::Copy | OutputKind::Ocr) || pin;
                assert_eq!(
                    foreground,
                    !matches!(kind, OutputKind::Quick | OutputKind::Folder)
                );
                assert_eq!(read, copies);
                assert_eq!(guard.copy_pin, pin);
                assert_eq!(guard.version, supplied.filter(|&v| copies && v != 0));
            }
        }
    }
}
