//! Coordinate clipboard notifications with Lexift's own temporary copy.
//! The sequence number, not the text or its owner application, is the key.
use crate::{Error, Result, service::Command};
use async_channel::Sender;
use lexift_history::clipboard::{MAX_ENTRY_BYTES, MAX_LIMIT, MAX_TOTAL_BYTES};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use zeroize::Zeroizing;

pub(super) struct Sample {
    pub epoch: u64,
    pub text: Zeroizing<String>,
}

#[derive(Default)]
struct Pending {
    depth: usize,
    excluded: VecDeque<u32>,
    buffered: VecDeque<(u32, Sample)>,
    bytes: usize,
    ready: VecDeque<Sample>,
    ready_bytes: usize,
    signalled: bool,
}
impl Pending {
    fn exclude(&mut self, seq: u32) {
        if seq != 0 && !self.excluded.contains(&seq) {
            self.excluded.push_back(seq);
            if self.excluded.len() > 128 {
                self.excluded.pop_front();
            }
        }
        self.buffered.retain(|(id, _)| *id != seq);
        self.bytes = self.buffered.iter().map(|(_, s)| s.text.len()).sum();
    }
    fn discard_buffered(&mut self) {
        self.buffered.clear();
        self.bytes = 0;
    }
    fn enqueue(&mut self, sample: Sample) {
        // Only coalesce after attribution. Two equal strings can belong to
        // a temporary acquisition and to an unrelated copy respectively.
        if let Some(index) = self.ready.iter().rposition(|prior| {
            prior.epoch == sample.epoch && prior.text.as_str() == sample.text.as_str()
        }) {
            // Equal byte length. Move the retained allocation to the newest
            // position before applying either budget.
            if let Some(prior) = self.ready.remove(index) {
                self.ready.push_back(prior);
            }
            return;
        }
        // Retain the newest distinct values during a slow publication.
        while self.ready.len() >= usize::from(MAX_LIMIT)
            || self.ready_bytes + sample.text.len() > MAX_TOTAL_BYTES
        {
            let Some(old) = self.ready.pop_front() else {
                break;
            };
            self.ready_bytes -= old.text.len();
        }
        self.ready_bytes += sample.text.len();
        self.ready.push_back(sample);
    }
    fn signal(&mut self, queue: &Sender<Command>) -> Result<()> {
        if !self.signalled && !self.ready.is_empty() {
            queue.try_send(Command::Capture).map_err(|_| Error::Busy)?;
            self.signalled = true;
        }
        Ok(())
    }
}
pub(super) struct Gate {
    active: AtomicBool,
    epoch: AtomicU64,
    pending: Mutex<Pending>,
    queue: Sender<Command>,
}
impl Gate {
    pub fn new(queue: Sender<Command>) -> Arc<Self> {
        Arc::new(Self {
            queue,
            active: AtomicBool::new(false),
            epoch: AtomicU64::new(1),
            pending: Mutex::default(),
        })
    }
    pub fn start(&self) {
        self.active.store(true, Ordering::Release)
    }
    /// Serialize admissions with sample delivery. At most one capture token
    /// is pending. Always leave room for it, including when a temporary
    /// acquisition releases concurrent user samples into a full control queue.
    pub fn post(&self, command: Command) -> Result<()> {
        let pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if self.queue.is_closed() {
            return Err(Error::Cancelled);
        }
        if self
            .queue
            .capacity()
            .is_some_and(|limit| self.queue.len() + usize::from(!pending.signalled) >= limit)
        {
            return Err(Error::Busy);
        }
        self.queue.try_send(command).map_err(|_| Error::Cancelled)
    }
    pub fn close(&self) {
        let _guard = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        self.queue.close();
    }
    // Called on the writer after the previous durable update. A later
    // sample needs its own flush. A timed-out caller can revoke this close.
    pub fn close_if_idle(&self, decided: &AtomicBool) -> Result<()> {
        let state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if state.signalled || state.depth != 0 {
            return Err(Error::Busy);
        }
        if decided.swap(true, Ordering::AcqRel) {
            return Err(Error::Cancelled);
        }
        self.queue.close();
        Ok(())
    }
    pub fn stop(&self) {
        self.active.store(false, Ordering::Release);
        self.barrier();
    }
    pub fn barrier(&self) {
        let mut state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        self.epoch.fetch_add(1, Ordering::AcqRel);
        state.discard_buffered();
        state.ready.clear();
        state.ready_bytes = 0;
    }
    pub fn drain(&self) -> VecDeque<Sample> {
        let mut state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        state.ready_bytes = 0;
        state.signalled = false;
        std::mem::take(&mut state.ready)
    }
    pub fn discard_matching(&self, value: &str) {
        let mut state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        state.buffered.retain(|(_, s)| s.text.as_str() != value);
        state.bytes = state.buffered.iter().map(|(_, s)| s.text.len()).sum();
        state.ready.retain(|s| s.text.as_str() != value);
        state.ready_bytes = state.ready.iter().map(|s| s.text.len()).sum();
    }
    pub fn epoch(&self) -> Option<u64> {
        let epoch = self.epoch.load(Ordering::Acquire);
        self.active.load(Ordering::Acquire).then_some(epoch)
    }
    /// Shutdown closes admission immediately, while the writer can still
    /// drain the last accepted epoch until its command queue becomes empty.
    pub fn receiving_epoch(&self) -> Option<u64> {
        self.epoch().filter(|_| !self.queue.is_closed())
    }
    pub fn deliver(&self, epoch: u64, sequence: u32, text: String) -> Result<()> {
        let text = Zeroizing::new(text);
        if sequence == 0 || text.is_empty() || text.contains('\0') {
            return Err(Error::Invalid);
        }
        if text.len() > MAX_ENTRY_BYTES {
            return Err(Error::TooLarge);
        }
        let mut state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if self.receiving_epoch() != Some(epoch) || state.excluded.contains(&sequence) {
            return Ok(());
        }
        let sample = Sample { epoch, text };
        if state.depth > 0 {
            if state.bytes + sample.text.len() > MAX_TOTAL_BYTES
                || state.buffered.len() >= usize::from(MAX_LIMIT)
            {
                return Err(Error::Busy);
            }
            state.bytes += sample.text.len();
            state.buffered.push_back((sequence, sample));
            return Ok(());
        }
        state.enqueue(sample);
        state.signal(&self.queue)
    }
    pub fn begin(self: &Arc<Self>) -> TempScope {
        let mut state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        state.depth = state.depth.saturating_add(1);
        TempScope {
            gate: self.clone(),
            finished: false,
        }
    }
    #[cfg(all(windows, any(test, not(feature = "native-tests"))))]
    pub fn report(&self, epoch: u64, error: Error) {
        // A burst of monitor errors must not prevent a committed stop
        // request from reaching the writer, even with a sample in flight.
        let _guard = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if self
            .queue
            .capacity()
            .is_some_and(|limit| self.queue.len() + 2 < limit)
        {
            let _ = self.queue.try_send(Command::MonitorError(epoch, error));
        }
    }
}

/// Start before requesting the temporary copy. Finish once after the guarded
/// restoration, even if the copy failed or a user intervened.
pub struct TempScope {
    gate: Arc<Gate>,
    finished: bool,
}
impl TempScope {
    pub fn exclude(&self, sequence: u32) {
        self.gate
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .exclude(sequence);
    }
    pub fn finish(mut self, copied: Option<u32>, restored: Option<u32>) {
        if let Some(sequence) = copied {
            self.exclude(sequence)
        }
        if let Some(sequence) = restored {
            self.exclude(sequence)
        }
        self.finished = true;
    }
}
impl Drop for TempScope {
    fn drop(&mut self) {
        let mut state = self.gate.pending.lock().unwrap_or_else(|e| e.into_inner());
        state.depth = state.depth.saturating_sub(1);
        // If the operation unwinds without attributing its temporary sequence,
        // do not archive potentially private text. Normal cancellation always
        // calls finish(None,None), preserving concurrent user notifications.
        if !self.finished {
            state.discard_buffered();
        }
        if state.depth == 0 {
            while let Some((_, sample)) = state.buffered.pop_front() {
                state.enqueue(sample);
            }
            state.bytes = 0;
            let _ = state.signal(&self.gate.queue);
        }
    }
}
