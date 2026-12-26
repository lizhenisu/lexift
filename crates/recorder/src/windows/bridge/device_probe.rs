//! Drop only the second, real device acknowledgement for an approved
//! synthetic window. A ticket is bound to one capture, never to a process
//! global, so its retry goes through the ordinary worker and pipe.
use super::{CAN_BIND, READY, capture};
use crate::{Error, Prepare, Result};
use std::{
    io,
    os::windows::io::{AsHandle, AsRawHandle, OwnedHandle},
    process::Child,
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::WaitForSingleObject,
};

enum Step {
    Held(OwnedHandle),
    Bound,
    Waiting,
    Expired,
    Invalid,
}

#[derive(Clone)]
pub(crate) struct Hold(SyncSender<Step>);

pub struct DeviceTicket {
    events: Receiver<Step>,
    worker: Option<OwnedHandle>,
}

impl Hold {
    pub(crate) fn arm(request: &Prepare) -> Result<(Self, DeviceTicket)> {
        if !crate::recording_fixture_for_test(request.monitor_bounds) {
            return Err(Error::PermissionDenied);
        }
        let (tx, events) = sync_channel(5);
        Ok((
            Self(tx),
            DeviceTicket {
                events,
                worker: None,
            },
        ))
    }

    pub(super) fn reader(&self, child: &Child) -> io::Result<Reader> {
        Ok(Reader {
            worker: Some(child.as_handle().try_clone_to_owned()?),
            armed: None,
            hold: self.clone(),
        })
    }

    pub(super) fn bound(&self) {
        let _ = self.0.try_send(Step::Bound);
    }

    pub(super) fn waiting(&self) {
        let _ = self.0.try_send(Step::Waiting);
    }

    pub(super) fn expired(&self) {
        let _ = self.0.try_send(Step::Expired);
    }

    pub(super) fn invalid(&self) {
        let _ = self.0.try_send(Step::Invalid);
    }
}

pub(super) struct Reader {
    worker: Option<OwnedHandle>,
    armed: Option<i64>,
    hold: Hold,
}
impl Reader {
    /// Pass CAN_BIND unmodified. Withhold only a valid READY. An unexpected
    /// packet invalidates the proof and terminates the reader.
    pub(super) fn withhold(&mut self, message: [i64; 3]) -> Option<bool> {
        let now = capture::qpc_100ns().unwrap_or_default();
        match message {
            [CAN_BIND, 0, at] if at > 0 && at <= now && self.armed.is_none() => {
                self.armed = Some(at);
                Some(false)
            }
            [READY, 0, at]
                if self.worker.is_some() && self.armed.is_some_and(|t| at >= t && at <= now) =>
            {
                self.hold.0.try_send(Step::Held(self.worker.take()?)).ok()?;
                Some(true)
            }
            _ => {
                self.hold.invalid();
                None
            }
        }
    }
}

impl DeviceTicket {
    fn step(&self) -> Result<Step> {
        self.events
            .recv_timeout(Duration::from_secs(3))
            .map_err(|_| Error::Stale)
    }
    fn status(&self) -> Result<u32> {
        let worker = self.worker.as_ref().ok_or(Error::Stale)?;
        // SAFETY: Private duplicate of the exact worker's process handle.
        Ok(unsafe { WaitForSingleObject(worker.as_raw_handle(), 0) })
    }
    pub fn held(&mut self) -> Result<()> {
        let Step::Held(worker) = self.step()? else {
            return Err(Error::Stale);
        };
        self.worker = Some(worker);
        if self.status()? != WAIT_TIMEOUT {
            return Err(Error::SourceLost);
        }
        Ok(())
    }
    /// Binding must be possible while the presentation is deliberately
    /// pending. Entering the device wait now would bypass the UI fence.
    pub fn pending_presentation(&self) -> Result<()> {
        if !matches!(self.step()?, Step::Bound)
            || !matches!(
                self.events.recv_timeout(Duration::from_millis(300)),
                Err(RecvTimeoutError::Timeout)
            )
            || self.status()? != WAIT_TIMEOUT
        {
            return Err(Error::Stale);
        }
        Ok(())
    }

    pub fn presented(&self) -> Result<()> {
        if !matches!(self.step()?, Step::Waiting) || self.status()? != WAIT_TIMEOUT {
            return Err(Error::Stale);
        }
        Ok(())
    }

    pub fn waiting(&self) -> Result<()> {
        if !matches!(self.step()?, Step::Bound)
            || !matches!(self.step()?, Step::Waiting)
            || self.status()? != WAIT_TIMEOUT
        {
            return Err(Error::Stale);
        }
        Ok(())
    }
    /// A host can submit Start before the driver finishes. Accept the
    /// two pipe directions in either order, with Bound before Waiting.
    pub(crate) fn rejected(mut self) -> Result<()> {
        let mut bound = false;
        let mut waiting = false;
        for _ in 0..3 {
            match self.step()? {
                Step::Held(worker) if self.worker.is_none() => self.worker = Some(worker),
                Step::Bound if !bound => bound = true,
                Step::Waiting if bound && !waiting => waiting = true,
                _ => return Err(Error::Stale),
            }
        }
        self.retired(true)
    }

    /// After failure or cancellation there must be no command, frame,
    /// surviving pump, worker process or pending deadline.
    pub fn retired(self, expired: bool) -> Result<()> {
        if (expired && !matches!(self.step()?, Step::Expired))
            || self.status()? != WAIT_OBJECT_0
            || !matches!(
                self.events.recv_timeout(Duration::from_millis(100)),
                Err(RecvTimeoutError::Disconnected)
            )
        {
            return Err(Error::Stale);
        }
        Ok(())
    }
}
