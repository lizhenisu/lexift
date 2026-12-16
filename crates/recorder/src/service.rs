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

pub(super) enum Message {
    Prepare(Prepare, Listener),
    Control(Identity, Control),
    Wake,
}
#[derive(Default)]
pub(super) struct Gate {
    pub latest: Option<Identity>,
    pub cancelling: bool,
    pub closed: bool,
    pub shutdown: Option<Box<dyn FnOnce() + Send>>,
    allowed: Allowed,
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
        self.send(Message::Prepare(request, observed))?;
        gate.latest = Some(id);
        gate.allowed = Allowed::Waiting;
        gate.cancelling = false;
        Ok(())
    }
    pub fn control(&self, id: Identity, control: Control) -> Result<()> {
        if control == Control::Cancel {
            return self.release(id);
        }
        let mut gate = self.gate.lock().unwrap();
        if gate.shutdown.is_some() || gate.cancelling || !gate.owns(id) || gate.latest == Some(id) {
            return Err(Error::Stale);
        }
        if !gate.allowed.accepts(control) {
            return Err(Error::Busy);
        }
        self.send(Message::Control(id, control))?;
        gate.allowed = Allowed::Waiting;
        gate.latest = Some(id);
        Ok(())
    }
    pub fn release(&self, id: Identity) -> Result<()> {
        let mut gate = self.gate.lock().unwrap();
        if !gate.owns(id) || gate.cancelling {
            return Err(Error::Stale);
        }
        gate.latest = Some(id);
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
