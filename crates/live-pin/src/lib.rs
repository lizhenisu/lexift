//! Window-local capture for the single live pin. No desktop DC fallback,
//! foreground focus changes, clipboard, or durable frame storage.
use lexift_capture::{Rect, WindowCandidate};

mod geometry;
#[cfg(windows)]
mod native;
#[cfg(any(windows, test))]
mod protocol;
pub use geometry::{Geometry, Region, Slot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Changed,
    Selection,
    Limit,
    Unavailable,
    Cancelled,
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Changed => "The source window has changed",
            Self::Selection => "The selection is outside the client area",
            Self::Limit => "The live pin exceeds its frame budget",
            Self::Unavailable => "Window capture is unavailable",
            Self::Cancelled => "Window pin cancelled",
        })
    }
}
impl std::error::Error for Failure {}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pause {
    Minimized,
    OutsideClient,
    Limit,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub candidate: WindowCandidate,
    pub region: Option<Rect>,
}
impl Request {
    pub fn new(candidate: WindowCandidate, region: Option<Rect>) -> Result<Self, Failure> {
        if candidate.window.0 == 0
            || candidate.process_id == 0
            || candidate.process_id == std::process::id()
            || !candidate.bounds.valid()
        {
            return Err(Failure::Changed);
        }
        if region.is_some_and(|area| !candidate.bounds.contains_rect(area)) {
            return Err(Failure::Selection);
        }
        Ok(Self { candidate, region })
    }
}

pub const MAX_BYTES: u64 = 128 * 1024 * 1024;
pub const POOL_SIZE: u32 = 2;
pub const SLOT_BYTES: usize = (MAX_BYTES / (POOL_SIZE as u64 + 7)) as usize;

pub struct Frame {
    pub serial: u64,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}
pub enum Update {
    Frame(Frame),
    Pause(Pause),
    Ended(Failure),
}
pub struct Stream {
    receiver: async_channel::Receiver<Update>,
    #[cfg(windows)]
    control: std::sync::Arc<native::Control>,
}
impl Stream {
    pub fn start(request: Request) -> Result<Self, Failure> {
        let request = Request::new(request.candidate, request.region)?;
        #[cfg(windows)]
        return native::start(request);
        #[cfg(not(windows))]
        {
            let _ = request;
            Err(Failure::Unavailable)
        }
    }
    pub async fn receive(&self) -> Update {
        self.receiver
            .recv()
            .await
            .unwrap_or(Update::Ended(Failure::Changed))
    }
    #[cfg(feature = "native-tests")]
    pub fn try_receive(&self) -> Option<Update> {
        match self.receiver.try_recv() {
            Ok(value) => Some(value),
            Err(async_channel::TryRecvError::Closed) => Some(Update::Ended(Failure::Changed)),
            Err(async_channel::TryRecvError::Empty) => None,
        }
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.receiver.close();
        #[cfg(windows)]
        self.control.stop();
    }
}

const WORKER: &str = "--live-pin-worker";
/// Call before normal app parsing. The argument grants no capture rights.
/// Only a private anonymous channel from this exact image carries authority.
pub fn run_worker() -> Option<i32> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().as_deref() != Some(std::ffi::OsStr::new(WORKER)) {
        return None;
    }
    if arguments.next().is_some() {
        return Some(2);
    }
    #[cfg(windows)]
    if native::serve().is_ok() {
        return Some(0);
    }
    Some(1)
}
