//! The toolbar can receive Esc or WM_CLOSE while the desktop dispatcher
//! is waiting for another task. Cancel the one owned request synchronously.
use super::*;
use std::{cell::RefCell, rc::Rc, sync::Weak};

enum Status {
    Ready,
    Working(Weak<AtomicBool>),
    Exiting,
    Retired,
}

#[derive(Clone)]
pub(super) struct Gate {
    session: u64,
    copy_pin: bool,
    dispatch: Dispatch,
    state: Rc<RefCell<Status>>,
}

impl Gate {
    pub fn new(session: u64, copy_pin: bool, dispatch: Dispatch) -> Self {
        Self {
            session,
            copy_pin,
            dispatch,
            state: Rc::new(RefCell::new(Status::Ready)),
        }
    }

    pub fn accepts(&self) -> bool {
        matches!(*self.state.borrow(), Status::Ready | Status::Working(_))
    }

    pub fn exiting(&self) -> bool {
        matches!(*self.state.borrow(), Status::Exiting)
    }

    pub fn watch(&self, stop: &Arc<AtomicBool>) -> bool {
        let mut state = self.state.borrow_mut();
        match &*state {
            Status::Exiting | Status::Retired => return false,
            Status::Working(previous)
                if previous
                    .upgrade()
                    .is_some_and(|p| !p.load(Ordering::Acquire)) =>
            {
                return false;
            }
            _ => {}
        }
        *state = Status::Working(Arc::downgrade(stop));
        true
    }

    /// After a successful handoff the new window owns its own closure.
    /// Late messages from the hidden toolbar cannot cancel it.
    pub fn transfer(&self, request: &Arc<AtomicBool>) -> bool {
        let mut state = self.state.borrow_mut();
        if !matches!(&*state, Status::Working(token) if token.ptr_eq(&Arc::downgrade(request)))
            || request.load(Ordering::Acquire)
        {
            return false;
        }
        *state = Status::Retired;
        true
    }

    pub fn retire(&self) {
        *self.state.borrow_mut() = Status::Retired;
    }

    pub fn emit(&self, action: Action) {
        #[cfg(not(feature = "native-tests"))]
        self.emit_with(action, lexift_platform::clipboard::version);
        #[cfg(feature = "native-tests")]
        self.emit_with(action, || None);
    }

    fn emit_with(&self, action: Action, read_version: impl FnOnce() -> Option<u32>) {
        if !self.accepts() {
            return;
        }
        if action == Action::Exit {
            let previous = self.state.replace(Status::Exiting);
            if let Status::Working(request) = previous
                && let Some(stop) = request.upgrade()
            {
                stop.store(true, Ordering::Release);
            }
            self.dispatch.post(
                Transition::ScrollExit,
                ActionRequest::Scroll(Input::View(self.session, action, None)),
            );
            return;
        }
        let version = match action {
            Action::Finish(ui::Output::Copy | ui::Output::Ocr) => read_version(),
            Action::Finish(ui::Output::Pin) if self.copy_pin => read_version(),
            _ => None,
        };
        let input = Input::View(self.session, action, version.filter(|&n| n != 0));
        let _ = self.dispatch.try_send(ActionRequest::Scroll(input));
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, ActionRequest, Arc, AtomicBool, Dispatch, Gate, Input, Ordering, ui};
    use ui::Output;

    #[test]
    fn a_queued_action_keeps_its_original_version_or_explicit_absence() {
        let (tx, rx) = Dispatch::channel();
        for enabled in [false, true] {
            let gate = Gate::new(5, enabled, tx.clone());
            for version in [None, Some(0), Some(117)] {
                for kind in [
                    Output::Copy,
                    Output::Ocr,
                    Output::Pin,
                    Output::Edit,
                    Output::Quick,
                    Output::Save,
                ] {
                    let reads = matches!(kind, Output::Copy | Output::Ocr)
                        || kind == Output::Pin && enabled;
                    let mut recorded = false;
                    gate.emit_with(Action::Finish(kind), || {
                        recorded = true;
                        version
                    });
                    assert_eq!(recorded, reads);
                    let ActionRequest::Scroll(Input::View(5, Action::Finish(sent), stamp)) =
                        rx.try_recv().unwrap()
                    else {
                        panic!("missing versioned input");
                    };
                    assert_eq!(sent, kind);
                    assert_eq!(stamp, version.filter(|&v| reads && v != 0));
                }
            }
        }
    }

    #[test]
    fn saturated_close_stops_work_before_the_dispatcher_wakes() {
        let (tx, rx) = Dispatch::channel();
        let gate = Gate::new(10, true, tx.clone());
        for _ in 0..rx.capacity().unwrap() {
            assert!(tx.try_send(ActionRequest::Suspend).is_ok());
        }
        let stop = Arc::new(AtomicBool::new(false));
        assert!(gate.watch(&stop));
        for _ in 0..50 {
            gate.emit_with(Action::Exit, || {
                panic!("closure must not inspect clipboard")
            });
        }
        assert!(stop.load(Ordering::Acquire));
        assert!(gate.exiting());
        assert!(!gate.watch(&Arc::new(AtomicBool::new(false))));
        assert!(!gate.transfer(&stop));
        let mut wake = tx.on_wake(rx.try_recv().unwrap());
        assert!(matches!(wake.next(), Some(ActionRequest::Suspend)));
        assert!(matches!(
            wake.next(),
            Some(ActionRequest::Scroll(Input::View(10, Action::Exit, None)))
        ));
        assert!(wake.next().is_none());
    }

    #[test]
    fn only_the_current_request_can_transfer_and_retired_callbacks_are_inert() {
        let (tx, rx) = Dispatch::channel();
        let first = Gate::new(10, true, tx.clone());
        let old = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicBool::new(false));
        assert!(first.watch(&old));
        assert!(!first.watch(&active));
        old.store(true, Ordering::Release);
        assert!(first.watch(&active));
        assert!(!first.transfer(&old));
        assert!(first.transfer(&active));
        let next = Gate::new(11, false, tx);
        let current = Arc::new(AtomicBool::new(false));
        assert!(next.watch(&current));
        first.emit_with(Action::Exit, || panic!("expired callback"));
        first.emit_with(Action::Finish(Output::Copy), || panic!("expired callback"));
        assert!(!active.load(Ordering::Acquire));
        assert!(!current.load(Ordering::Acquire));
        assert!(rx.is_empty());
        next.emit_with(Action::Exit, || panic!("unexpected read"));
        assert!(current.load(Ordering::Acquire));
        assert!(matches!(
            rx.try_recv(),
            Ok(ActionRequest::Scroll(Input::View(11, Action::Exit, None)))
        ));
        assert!(!active.load(Ordering::Acquire));
    }
}
