//! Bounded control handoff. No idle polling. Even a full queue cannot hide
//! cancellation or a shutdown, and stale sessions cannot cancel a new task.
use crate::{Control, Error, Identity, Listener, Notice, Prepare, Result};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{SyncSender, sync_channel},
    },
    thread,
};

mod start;
pub(crate) use start::PresentationWait;
pub use start::StartPresentation;

pub(super) enum Message {
    Prepare {
        request: Prepare,
        listener: Listener,
        layer: Option<crate::layer::Active>,
        #[cfg(feature = "native-tests")]
        device_hold: Option<crate::windows::device_probe::Hold>,
        #[cfg(feature = "prepare-profile")]
        probe: Option<Box<crate::windows::preparation::Host>>,
    },
    Control(Identity, Control, u64, Option<PresentationWait>),
    Wake,
}
/// The private reader is the only strong owner. Waking it must be a
/// non-blocking send, never a native call or a wait on the recorder thread.
pub(super) trait CaptureWait: Send + Sync {
    fn interrupt(&self);
}

#[derive(Default)]
pub(super) struct Gate {
    capture_wait: Option<std::sync::Weak<dyn CaptureWait>>,
    presentation: Option<SyncSender<()>>,
    pub latest: Option<Identity>,
    pub cancelling: bool,
    pub closed: bool,
    cancel_layer: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub shutdown: Option<Box<dyn FnOnce() + Send>>,
    allowed: Allowed,
    window_epoch: u64,
    repaint: bool,
    windows: Windows,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Windows {
    #[default]
    Stable,
    Changing,
    Failed,
}
#[derive(Default, Clone, Copy)]
enum Allowed {
    #[default]
    Waiting,
    Ready,
    Recording,
    Paused,
    Interrupted,
}
impl Allowed {
    fn accepts(self, action: Control) -> bool {
        matches!(
            (self, action),
            (
                Self::Ready,
                Control::Start | Control::ConfigureVideo(_) | Control::ConfigureAudio(_)
            ) | (
                Self::Recording,
                Control::Pause | Control::Finish | Control::Interrupt(_)
            ) | (
                Self::Paused,
                Control::Resume | Control::Finish | Control::Interrupt(_)
            ) | (Self::Interrupted, Control::Finish | Control::Interrupt(_))
        )
    }
}
impl Gate {
    /// A frame may cross from the private WGC slot into the encoder only
    /// while the same request owns an uninterrupted exclusion interval.
    pub(super) fn window_ticket(&self, id: Identity) -> Result<Option<u64>> {
        if self.cancelling || self.closed || self.latest != Some(id) {
            return Ok(None);
        }
        match self.windows {
            Windows::Stable => Ok(Some(self.window_epoch)),
            Windows::Changing => Ok(None),
            Windows::Failed => Err(Error::PermissionDenied),
        }
    }
    pub(super) fn take_repaint(&mut self, id: Identity) -> Option<u64> {
        let epoch = self.window_ticket(id).ok()??;
        std::mem::take(&mut self.repaint).then_some(epoch)
    }

    pub(super) fn register_capture(
        &mut self,
        id: Identity,
        wait: std::sync::Weak<dyn CaptureWait>,
    ) -> Result<()> {
        if self.closed || self.cancelling || self.latest != Some(id) {
            return Err(Error::Stale);
        }
        if self
            .capture_wait
            .as_ref()
            .and_then(|current| current.upgrade())
            .is_some()
        {
            return Err(Error::Busy);
        }
        self.capture_wait = Some(wait);
        Ok(())
    }

    fn cancel_work(&mut self) {
        self.presentation.take();
        if let Some(wait) = self.capture_wait.take().and_then(|w| w.upgrade()) {
            wait.interrupt();
        }
        self.repaint = false;
        if let Some(cancel) = self.cancel_layer.take() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
        }
    }
    fn owns(&self, id: Identity) -> bool {
        self.latest.is_some_and(|previous| {
            previous.session == id.session
                && previous.operation == id.operation
                && previous.request <= id.request
        })
    }
    fn observed(&mut self, notice: &Notice) {
        let (id, next) = match notice {
            Notice::Prepared(id)
            | Notice::VideoConfigured { identity: id, .. }
            | Notice::AudioConfigured { identity: id, .. }
            | Notice::StartRejected { identity: id, .. } => (id, Allowed::Ready),
            Notice::Started(id) | Notice::Resumed(id) => (id, Allowed::Recording),
            Notice::Paused(id) => (id, Allowed::Paused),
            Notice::Interrupted { identity: id, .. } => (id, Allowed::Interrupted),
            Notice::Failed { identity: id, .. } | Notice::Finished { identity: id, .. } => {
                (id, Allowed::Waiting)
            }
            Notice::Progress(_) | Notice::Retired(_) => return,
        };
        if !self.cancelling && self.latest.as_ref() == Some(id) {
            self.allowed = next;
        }
    }
}

pub struct Recorder {
    sender: SyncSender<Message>,
    gate: Arc<Mutex<Gate>>,
}

struct WindowChange<'a> {
    recorder: &'a Recorder,
    owner: Identity,
    epoch: u64,
}
impl WindowChange<'_> {
    fn finish(&self, success: bool) -> Result<()> {
        let mut gate = self.recorder.gate.lock().unwrap();
        if gate.closed
            || gate.cancelling
            || gate.latest != Some(self.owner)
            || gate.window_epoch != self.epoch
            || gate.windows != Windows::Changing
        {
            return Err(Error::Stale);
        }
        gate.windows = if success {
            Windows::Stable
        } else {
            Windows::Failed
        };
        drop(gate);
        // A full mailbox already guarantees a wake. Never wait for the
        // native thread while dispatching an input or window callback.
        let _ = self.recorder.sender.try_send(Message::Wake);
        Ok(())
    }
}
impl Drop for WindowChange<'_> {
    fn drop(&mut self) {
        // Cancellation of the async update is also a failed transition.
        // The stable/epoch checks make drop after completion a no-op.
        let _ = self.finish(false);
    }
}
impl Recorder {
    /// One lazy capture owner. The scratch directory is created only when
    /// writing a confirmed recording, not while displaying the controls.
    pub fn new(scratch: PathBuf) -> Result<Self> {
        if !scratch.is_absolute() {
            return Err(Error::new("Expected private recording folder"));
        }
        let (sender, rx) = sync_channel(16);
        let gate = Arc::new(Mutex::new(Gate::default()));
        let owner = gate.clone();
        let notify = sender.clone();
        thread::Builder::new()
            .name("lexift-recorder".into())
            .spawn(move || crate::windows::run(rx, notify, owner, scratch))?;
        Ok(Self { sender, gate })
    }
    fn send(&self, message: Message) -> Result<()> {
        self.sender.try_send(message).map_err(|e| match e {
            std::sync::mpsc::TrySendError::Disconnected(_) => Error::Unavailable,
            std::sync::mpsc::TrySendError::Full(_) => Error::Busy,
        })
    }
    pub fn prepare(&self, request: Prepare, listener: Listener) -> Result<()> {
        self.begin(
            request,
            listener,
            None,
            #[cfg(feature = "native-tests")]
            None,
            #[cfg(feature = "prepare-profile")]
            None,
        )
    }

    /// Withhold a real device reply for one controlled window. Never grant
    /// frames to this worker. A subsequent retry gets a fresh capture.
    #[cfg(feature = "native-tests")]
    pub fn prepare_wait_for_test(
        &self,
        request: Prepare,
        listener: Listener,
    ) -> Result<crate::DeviceTicket> {
        let (hold, ticket) = crate::windows::device_probe::Hold::arm(&request)?;
        self.begin(
            request,
            listener,
            None,
            Some(hold),
            #[cfg(feature = "prepare-profile")]
            None,
        )?;
        Ok(ticket)
    }

    /// Only the explicit diagnostic can request the fixed timing reply.
    /// The ordinary authorization and request gates are retained.
    #[cfg(feature = "prepare-profile")]
    pub fn profile_prepare_for_test(
        &self,
        request: Prepare,
        listener: Listener,
    ) -> Result<crate::PreparationTicket> {
        let (probe, ticket) = crate::windows::preparation::Host::arm(&request)?;
        self.begin(request, listener, None, None, Some(probe))?;
        Ok(ticket)
    }

    /// A diagnostic producer can withhold its verified READY response.
    /// Only prepare-profile enables this test, without any frame grants.
    #[cfg(feature = "prepare-profile")]
    pub fn profile_wait_for_test(
        &self,
        request: Prepare,
        listener: Listener,
    ) -> Result<crate::PreparationWait> {
        let (mut probe, _) = crate::windows::preparation::Host::arm(&request)?;
        let wait = probe.withhold();
        self.begin(request, listener, None, None, Some(probe))?;
        Ok(wait)
    }

    /// The compositor owns both the recording ink and the system pointer.
    /// The WGC producer must return clean, pointer-free region pixels.
    pub fn prepare_with_layer(
        &self,
        request: Prepare,
        listener: Listener,
        layer: Box<dyn crate::FrameLayer>,
    ) -> Result<()> {
        self.begin(
            request,
            listener,
            Some(crate::layer::Active::new(layer)),
            #[cfg(feature = "native-tests")]
            None,
            #[cfg(feature = "prepare-profile")]
            None,
        )
    }

    fn begin(
        &self,
        request: Prepare,
        listener: Listener,
        layer: Option<crate::layer::Active>,
        #[cfg(feature = "native-tests")] device_hold: Option<crate::windows::device_probe::Hold>,
        #[cfg(feature = "prepare-profile")] mut probe: Option<
            Box<crate::windows::preparation::Host>,
        >,
    ) -> Result<()> {
        request.validate()?;
        let mut gate = self.gate.lock().unwrap();
        if gate.closed {
            return Err(Error::Unavailable);
        }
        if gate.latest.is_some() {
            return Err(Error::Busy);
        }
        let id = request.identity;
        let tracker = self.gate.clone();
        let observed = Arc::new(move |notice: Notice| {
            let mut gate = tracker.lock().unwrap();
            if gate.cancelling && !matches!(notice, Notice::Retired(_)) {
                return;
            }
            gate.observed(&notice);
            drop(gate);
            listener(notice)
        });
        let epoch = gate.window_epoch.checked_add(1).ok_or(Error::Unavailable)?;
        let stop = layer.as_ref().map(|v| v.cancelled.clone());
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut probe {
            profile.stamp(crate::windows::preparation::Phase::Submit);
        }
        self.send(Message::Prepare {
            request,
            listener: observed,
            layer,
            #[cfg(feature = "native-tests")]
            device_hold,
            #[cfg(feature = "prepare-profile")]
            probe,
        })?;
        gate.cancel_layer = stop;
        gate.repaint = false;
        gate.window_epoch = epoch;
        gate.windows = Windows::Stable;
        gate.latest = Some(id);
        gate.allowed = Allowed::Waiting;
        gate.cancelling = false;
        Ok(())
    }
    /// Pause frame admission before the first HWND style change. The caller
    /// completes the future only after presentation and affinity validation.
    /// No service lock is held during a native call or across an await.
    pub async fn update_exclusions<E: From<Error>>(
        &self,
        id: Identity,
        update: impl Future<Output = std::result::Result<(), E>>,
    ) -> std::result::Result<(), E> {
        let change = self.begin_window_change(id)?;
        update.await?;
        change.finish(true)?;
        Ok(())
    }
    fn begin_window_change(&self, id: Identity) -> Result<WindowChange<'_>> {
        let mut gate = self.gate.lock().unwrap();
        if gate.closed || gate.cancelling || gate.latest != Some(id) {
            return Err(Error::Stale);
        }
        if gate.windows != Windows::Stable
            || !matches!(
                gate.allowed,
                Allowed::Ready | Allowed::Recording | Allowed::Paused
            )
        {
            return Err(Error::Busy);
        }
        gate.window_epoch = gate.window_epoch.checked_add(1).ok_or(Error::Unavailable)?;
        gate.windows = Windows::Changing;
        Ok(WindowChange {
            recorder: self,
            owner: id,
            epoch: gate.window_epoch,
        })
    }
    /// A paused edit never reopens the capture source. Queue one wake at
    /// most, keeping all document data outside the command channel.
    pub fn refresh_layer(&self, owner: Identity) {
        let mut gate = self.gate.lock().unwrap();
        if !gate.closed
            && !gate.cancelling
            && !gate.repaint
            && gate.cancel_layer.is_some()
            && gate
                .latest
                .is_some_and(|id| id.operation == owner.operation && id.session == owner.session)
            && matches!(gate.allowed, Allowed::Paused | Allowed::Waiting)
        {
            gate.repaint = true;
            let _ = self.sender.try_send(Message::Wake);
        }
    }

    pub fn control(&self, id: Identity, control: Control) -> Result<()> {
        if control == Control::Cancel {
            return self.release(id);
        }
        self.enqueue_control(id, control, None).map(|_| ())
    }
    fn enqueue_control(
        &self,
        id: Identity,
        control: Control,
        fence: Option<(SyncSender<()>, PresentationWait)>,
    ) -> Result<u64> {
        let mut gate = self.gate.lock().unwrap();
        if gate.shutdown.is_some() || gate.cancelling || !gate.owns(id) || gate.latest == Some(id) {
            return Err(Error::Stale);
        }
        if !gate.allowed.accepts(control)
            || (gate.windows != Windows::Stable && !matches!(control, Control::Interrupt(_)))
        {
            return Err(Error::Busy);
        }
        let (confirmation, wait) = fence.unzip();
        self.send(Message::Control(id, control, gate.window_epoch, wait))?;
        gate.presentation = confirmation;
        gate.allowed = Allowed::Waiting;
        gate.latest = Some(id);
        Ok(gate.window_epoch)
    }
    pub fn release(&self, id: Identity) -> Result<()> {
        let mut gate = self.gate.lock().unwrap();
        if !gate.owns(id) || gate.cancelling {
            return Err(Error::Stale);
        }
        gate.latest = Some(id);
        gate.cancel_work();
        gate.cancelling = true;
        let _ = self.sender.try_send(Message::Wake);
        Ok(())
    }
    pub fn shutdown(&self, done: Box<dyn FnOnce() + Send>) -> Result<()> {
        let mut gate = self.gate.lock().unwrap();
        if gate.closed {
            return Err(Error::Stale);
        }
        gate.closed = true;
        gate.shutdown = Some(done);
        gate.cancel_work();
        gate.cancelling = true;
        let _ = self.sender.try_send(Message::Wake);
        Ok(())
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.shutdown(Box::new(|| {}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Poll, Waker};

    fn recording() -> (Recorder, std::sync::mpsc::Receiver<Message>, Identity) {
        let (sender, rx) = sync_channel(4);
        let owner = Identity {
            session: 17,
            operation: 36,
            request: 45,
        };
        let gate = Arc::new(Mutex::new(Gate {
            latest: Some(owner),
            allowed: Allowed::Recording,
            ..Gate::default()
        }));
        (Recorder { sender, gate }, rx, owner)
    }

    #[test]
    fn only_the_active_reader_may_be_woken_on_release_or_shutdown() {
        struct Signal(SyncSender<()>);
        impl CaptureWait for Signal {
            fn interrupt(&self) {
                self.0.try_send(()).unwrap();
            }
        }
        for shutdown in [false, true] {
            let (service, _commands, id) = recording();
            let (tx, rx) = sync_channel(1);
            let current: Arc<dyn CaptureWait> = Arc::new(Signal(tx));
            let stale = Identity {
                operation: id.operation + 1,
                ..id
            };
            let mut gate = service.gate.lock().unwrap();
            assert_eq!(
                gate.register_capture(stale, Arc::downgrade(&current)),
                Err(Error::Stale)
            );
            gate.register_capture(id, Arc::downgrade(&current)).unwrap();
            assert_eq!(
                gate.register_capture(id, Arc::downgrade(&current)),
                Err(Error::Busy)
            );
            drop(gate);
            assert_eq!(service.release(stale), Err(Error::Stale));
            assert!(rx.try_recv().is_err());
            if shutdown {
                service.shutdown(Box::new(|| {})).unwrap();
            } else {
                service.release(id).unwrap();
            }
            rx.try_recv().unwrap();
            let mut gate = service.gate.lock().unwrap();
            assert!(gate.capture_wait.is_none());
            assert_eq!(
                gate.register_capture(id, Arc::downgrade(&current)),
                Err(Error::Stale)
            );
        }
    }

    #[test]
    fn changing_windows_excludes_pause_finish_and_stale_change_requests() {
        for command in [Control::Pause, Control::Finish] {
            let (service, rx, id) = recording();
            let next = Identity {
                request: id.request + 1,
                ..id
            };
            assert!(matches!(
                service.begin_window_change(next),
                Err(Error::Stale)
            ));
            assert!(matches!(
                service.begin_window_change(Identity { operation: 9, ..id }),
                Err(Error::Stale)
            ));
            let guard = service.begin_window_change(id).unwrap();
            assert_eq!(service.gate.lock().unwrap().window_ticket(id), Ok(None));
            assert!(matches!(service.begin_window_change(id), Err(Error::Busy)));
            assert_eq!(service.control(next, command), Err(Error::Busy));
            guard.finish(true).unwrap();
            drop(guard);
            assert_eq!(service.gate.lock().unwrap().window_ticket(id), Ok(Some(1)));
            service.control(next, command).unwrap();
            assert_eq!(service.gate.lock().unwrap().window_ticket(id), Ok(None));
            assert!(matches!(
                service.begin_window_change(next),
                Err(Error::Busy)
            ));
            assert!(matches!(rx.try_recv(), Ok(Message::Wake)));
            assert!(
                matches!(rx.try_recv(),Ok(Message::Control(owner,c,1,None)) if owner==next&&c==command)
            );
        }
    }

    #[test]
    fn cancelled_or_rejected_composition_cannot_reopen_the_capture_pool() {
        for cancel in [true, false] {
            let (service, _rx, id) = recording();
            let mut cx = Context::from_waker(Waker::noop());
            if cancel {
                let mut change =
                    Box::pin(service.update_exclusions(id, std::future::pending::<Result<()>>()));
                assert!(change.as_mut().poll(&mut cx).is_pending());
                assert_eq!(service.gate.lock().unwrap().window_ticket(id), Ok(None));
                drop(change);
            } else {
                let mut change = std::pin::pin!(
                    service.update_exclusions(id, std::future::ready(Err(Error::PermissionDenied)))
                );
                assert_eq!(
                    change.as_mut().poll(&mut cx),
                    Poll::Ready(Err(Error::PermissionDenied))
                );
            }
            assert_eq!(
                service.gate.lock().unwrap().window_ticket(id),
                Err(Error::PermissionDenied)
            );
            let next = Identity {
                request: id.request + 1,
                ..id
            };
            assert_eq!(service.control(next, Control::Finish), Err(Error::Busy));
            assert!(matches!(service.begin_window_change(id), Err(Error::Busy)));
            service
                .control(
                    next,
                    Control::Interrupt(crate::Interruption::CaptureUnavailable),
                )
                .unwrap();
        }
    }

    #[test]
    fn shutdown_or_replacement_during_composition_invalidates_the_old_guard() {
        let (service, _rx, id) = recording();
        let guard = service.begin_window_change(id).unwrap();
        service.shutdown(Box::new(|| {})).unwrap();
        assert_eq!(guard.finish(true), Err(Error::Stale));
        assert_eq!(service.gate.lock().unwrap().window_ticket(id), Ok(None));

        let (recorder, _rx, id) = recording();
        let old = recorder.begin_window_change(id).unwrap();
        recorder.release(id).unwrap();
        assert_eq!(old.finish(true), Err(Error::Stale));
        // Simulate the worker's retirement followed by a newly issued
        // Prepare. Even reuse of the same identity cannot revive an old lock.
        recorder.gate.lock().unwrap().latest = None;
        let region = lexift_capture::Rect::new(0, 0, 640, 360);
        recorder
            .prepare(
                Prepare {
                    identity: id,
                    bounds: region,
                    monitor_bounds: region,
                    excluded_windows: Vec::new(),
                    video: Default::default(),
                },
                Arc::new(|_| {}),
            )
            .unwrap();
        recorder
            .gate
            .lock()
            .unwrap()
            .observed(&Notice::Prepared(id));
        let new = recorder.begin_window_change(id).unwrap();
        drop(old);
        assert_eq!(recorder.gate.lock().unwrap().window_ticket(id), Ok(None));
        new.finish(true).unwrap();
        assert_eq!(recorder.gate.lock().unwrap().window_ticket(id), Ok(Some(3)));
    }

    #[test]
    fn bounded_queue_rejects_stale_controls_but_never_loses_cancel() {
        let (sender, _rx) = sync_channel(1);
        let first = Identity {
            session: 2,
            operation: 4,
            request: 1,
        };
        let gate = Arc::new(Mutex::new(Gate {
            latest: Some(first),
            allowed: Allowed::Ready,
            ..Default::default()
        }));
        let service = Recorder {
            sender,
            gate: gate.clone(),
        };
        let newer = Identity {
            request: 2,
            ..first
        };
        assert_eq!(service.control(first, Control::Start), Err(Error::Stale));
        service.control(newer, Control::Start).unwrap();
        let third = Identity {
            request: 3,
            ..newer
        };
        gate.lock().unwrap().observed(&Notice::Started(newer));
        assert_eq!(
            service.control(third, Control::ConfigureAudio(crate::AudioMode::Mixed)),
            Err(Error::Busy)
        );
        assert_eq!(service.control(third, Control::Pause), Err(Error::Busy));
        assert_eq!(
            service.release(Identity {
                operation: 9,
                ..third
            }),
            Err(Error::Stale)
        );
        service.release(third).unwrap();
        assert!(gate.lock().unwrap().cancelling);
        assert!(service.shutdown(Box::new(|| {})).is_ok());
        assert!(gate.lock().unwrap().shutdown.is_some());
    }
}
