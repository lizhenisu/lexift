//! Coordinate clipboard notifications with Lexift's own temporary copy.
//! The sequence number, not the text or its owner application, is the key.
use crate::{
    Error, Result,
    service::{Command, Request},
};
use async_channel::Sender;
use lexift_history::{
    EventOrder,
    clipboard::{MAX_ENTRY_BYTES, MAX_LIMIT, MAX_TOTAL_BYTES},
};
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
    admitted: EventOrder,
    independent: bool,
}

/// An explicit selection operation is serialized by the host. The source
/// identity lives only while that operation is outstanding. A different
/// version alone cannot prove that it was written by an independent owner.
#[derive(Clone, Copy)]
struct Acquisition {
    previous: u32,
    source: u32,
}
impl Acquisition {
    fn independent(self, sequence: u32, owner: Option<u32>) -> bool {
        sequence == self.previous
            || owner.is_some_and(|pid| pid != 0 && pid != self.source && pid != std::process::id())
    }
}

#[derive(Default)]
struct Pending {
    acquisition: Option<Acquisition>,
    // At most one observer, including its explicit retry. Retain no owner
    // HWND or PID in a notification or in the buffer of deferred samples.
    observed: Option<(u32, bool)>,
    retry: Option<(EventOrder, u32)>,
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
        if self.retry.is_some_and(|(_, sequence)| sequence == seq) {
            self.retry = None;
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
            if let Some(mut prior) = self.ready.remove(index) {
                // A repeated copy during publication is a new admission.
                prior.admitted = sample.admitted;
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
    // Pause admission immediately while preserving the previous epoch for a
    // Capture token already in front of the pause command.
    pausing: AtomicBool,
    epoch: AtomicU64,
    pending: Mutex<Pending>,
    queue: Sender<Command>,
}
impl Gate {
    pub fn new(queue: Sender<Command>) -> Arc<Self> {
        Arc::new(Self {
            queue,
            active: AtomicBool::new(false),
            pausing: AtomicBool::new(false),
            epoch: AtomicU64::new(1),
            pending: Mutex::default(),
        })
    }
    pub fn start(&self) {
        self.pausing.store(false, Ordering::Release);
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
        // Ordinary requests are serialized through their replies. Only exit
        // preflights can time out, leaving several abandoned tokens ahead of
        // a committed pause. Always reserve its control slot in that case.
        let preflight = matches!(&command, Command::Request(Request::Finish(..), _));
        let reserve = usize::from(!pending.signalled) + usize::from(preflight);
        if self
            .queue
            .capacity()
            .is_some_and(|limit| self.queue.len() + reserve >= limit)
        {
            return Err(Error::Busy);
        }
        if let Command::Request(Request::Configure(prefs), _) = &command
            && prefs.valid()
            && !prefs.enabled
        {
            // Serialized with observe/deliver. An in-flight read may return,
            // but it can no longer join a previously queued sample batch.
            self.pausing.store(true, Ordering::Release);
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
        let mut state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        self.epoch.fetch_add(1, Ordering::AcqRel);
        state.discard_buffered();
        state.retry = None;
        state.observed = None;
        state.ready.clear();
        state.ready_bytes = 0;
    }
    pub fn drain(&self) -> VecDeque<Sample> {
        let mut state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        state.ready_bytes = 0;
        state.signalled = false;
        std::mem::take(&mut state.ready)
    }
    /// The writer removes only copies admitted before the user's decision,
    /// and only if the corresponding encrypted publication succeeds.
    pub fn remove_on_success(
        &self,
        value: Option<&str>,
        confirmed: EventOrder,
        publish: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if value.is_none() {
            let mut state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            // Invalidate outstanding reads on clear, while keeping every
            // already admitted sample available if the file is locked.
            let next = self.epoch.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
            state.retry = None;
            state.observed = None;
            let Pending {
                buffered, ready, ..
            } = &mut *state;
            for sample in ready.iter_mut().chain(buffered.iter_mut().map(|(_, s)| s)) {
                sample.epoch = next;
            }
        }
        // Never hold the notification mutex during filesystem I/O.
        publish()?;
        let mut state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let keep =
            |s: &Sample| s.admitted >= confirmed || value.is_some_and(|v| v != s.text.as_str());
        state.buffered.retain(|(_, s)| keep(s));
        state.bytes = state.buffered.iter().map(|(_, s)| s.text.len()).sum();
        state.ready.retain(keep);
        state.ready_bytes = state.ready.iter().map(|s| s.text.len()).sum();
        Ok(())
    }
    pub fn epoch(&self) -> Option<u64> {
        let epoch = self.epoch.load(Ordering::Acquire);
        self.active.load(Ordering::Acquire).then_some(epoch)
    }
    /// A pause or shutdown ends admission before the writer drains the last
    /// accepted batch. Only a new start can grant fresh read permission.
    pub fn receiving_epoch(&self) -> Option<u64> {
        self.epoch()
            .filter(|_| !self.pausing.load(Ordering::Acquire) && !self.queue.is_closed())
    }
    /// Start a read before the (possibly delayed) provider is consulted.
    /// The metadata closure may only perform non-blocking scalar checks.
    #[cfg(all(windows, any(test, not(feature = "native-tests"))))]
    pub fn observe(
        &self,
        epoch: u64,
        sequence: u32,
        owner: impl FnOnce(u32) -> Option<u32>,
    ) -> bool {
        let mut state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if self.receiving_epoch() != Some(epoch) {
            return false;
        }
        // Even an excluded or textless newer version fences an older retry.
        if state
            .retry
            .is_some_and(|(_, previous)| previous != sequence)
        {
            state.retry = None;
        }
        if state.excluded.contains(&sequence) {
            return false;
        }
        state.observed = (state.depth != 0).then(|| {
            let independent = state
                .acquisition
                .is_some_and(|source| source.independent(sequence, owner(sequence)));
            (sequence, independent)
        });
        true
    }
    /// Retry is owned by the currently observed sequence, independently
    /// from the success of storage, preference and row commands.
    pub fn retry(&self, epoch: u64) -> Option<(EventOrder, u32)> {
        let state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        state
            .retry
            .filter(|_| self.receiving_epoch() == Some(epoch))
    }

    #[cfg(all(windows, any(test, not(feature = "native-tests"))))]
    pub fn set_retry(&self, epoch: u64, sequence: u32, id: Option<EventOrder>) -> bool {
        let mut state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if self.receiving_epoch() != Some(epoch) || state.excluded.contains(&sequence) {
            return false;
        }
        state.retry = id.map(|request| (request, sequence));
        true
    }

    #[cfg(all(windows, any(test, not(feature = "native-tests"))))]
    pub fn allows_read(&self, epoch: u64, sequence: u32) -> bool {
        let state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        self.receiving_epoch() == Some(epoch) && !state.excluded.contains(&sequence)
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
        let sample = Sample {
            epoch,
            text,
            admitted: EventOrder::mark(),
            independent: state.observed == Some((sequence, true)),
        };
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
            selection: false,
            terminal: None,
            finished: false,
        }
    }
    pub fn begin_selection(self: &Arc<Self>, previous: u32, source: u32) -> Result<TempScope> {
        if previous == 0 || source == 0 {
            return Err(Error::Invalid);
        }
        let mut state = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if self.queue.is_closed() {
            return Err(Error::Cancelled);
        }
        if state.acquisition.is_some() {
            return Err(Error::Busy);
        }
        state.acquisition = Some(Acquisition { previous, source });
        state.depth = state.depth.saturating_add(1);
        Ok(TempScope {
            gate: self.clone(),
            selection: true,
            terminal: None,
            finished: false,
        })
    }
    fn exclude_locked(&self, state: &mut Pending, sequence: u32) {
        #[cfg(all(windows, any(test, not(feature = "native-tests"))))]
        let previous = state.retry;
        state.exclude(sequence);
        #[cfg(all(windows, any(test, not(feature = "native-tests"))))]
        if previous.is_some()
            && state.retry.is_none()
            && let Some(epoch) = self.receiving_epoch()
        {
            self.notify_monitor_locked(epoch, None);
        }
    }
    #[cfg(all(windows, any(test, not(feature = "native-tests"))))]
    pub fn report(&self, epoch: u64, error: Error) {
        self.notify_monitor(epoch, Some(error));
    }

    #[cfg(all(windows, any(test, not(feature = "native-tests"))))]
    pub fn notify_monitor(&self, epoch: u64, error: Option<Error>) {
        let _guard = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        self.notify_monitor_locked(epoch, error);
    }
    #[cfg(all(windows, any(test, not(feature = "native-tests"))))]
    fn notify_monitor_locked(&self, epoch: u64, error: Option<Error>) {
        // A burst of monitor errors must not prevent a committed stop
        // request from reaching the writer, even with a sample in flight.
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
    selection: bool,
    terminal: Option<(u32, Option<u32>)>,
    finished: bool,
}
impl TempScope {
    pub fn exclude(&self, sequence: u32) {
        let mut state = self.gate.pending.lock().unwrap_or_else(|e| e.into_inner());
        self.gate.exclude_locked(&mut state, sequence);
    }
    /// WM_COPY was dispatched, but no attributable sequence was returned.
    /// Fence a delayed notification for the current unresolved version too.
    pub fn finish_unattributed(mut self) {
        if self.selection && self.gate.receiving_epoch().is_some() {
            self.terminal = crate::watch::current_owner();
        }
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
        let acquisition = self.selection.then(|| state.acquisition.take()).flatten();
        if !self.finished {
            // A provider may be blocked in a delayed read. Exclude the
            // unresolved sequence before letting that read finish.
            if let (Some(source), Some((seq, owner))) = (acquisition, self.terminal) {
                if source.independent(seq, owner) {
                    // The owner may become identifiable after the read
                    // began. A later proof applies to its exact stamp only.
                    if state.observed == Some((seq, false)) {
                        state.observed = Some((seq, true));
                    }
                    for (stamp, sample) in &mut state.buffered {
                        if *stamp == seq {
                            sample.independent = true;
                        }
                    }
                } else if state.observed != Some((seq, true)) {
                    self.gate.exclude_locked(&mut state, seq);
                }
            }
            if let Some((seq, false)) = state.observed {
                self.gate.exclude_locked(&mut state, seq);
            }
            state.buffered.retain(|(_, sample)| sample.independent);
            state.bytes = state
                .buffered
                .iter()
                .map(|(_, sample)| sample.text.len())
                .sum();
        }
        if state.depth == 0 {
            state.observed = None;
            while let Some((_, sample)) = state.buffered.pop_front() {
                state.enqueue(sample);
            }
            state.bytes = 0;
            let _ = state.signal(&self.gate.queue);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn late_owner_proof_applies_only_to_its_exact_stamp() {
        let app = std::process::id();
        let source = app + 1;
        let other = app + 2;
        for (terminal, keep) in [
            ((9, Some(other)), true),
            ((9, None), false),
            ((9, Some(source)), false),
            ((9, Some(app)), false),
            ((10, Some(other)), false),
        ] {
            let (sender, queue) = async_channel::bounded(4);
            let gate = Gate::new(sender);
            gate.start();
            let epoch = gate.receiving_epoch().unwrap();
            let mut scope = gate.begin_selection(7, source).unwrap();
            for seq in [8, 9] {
                assert!(gate.observe(epoch, seq, |_| None));
                gate.deliver(epoch, seq, seq.to_string()).unwrap();
            }
            scope.terminal = Some(terminal);
            drop(scope);
            let rows = gate.drain();
            assert_eq!(rows.len(), usize::from(keep));
            assert_eq!(queue.len(), rows.len());
            assert!(rows.iter().all(|s| s.text.as_str() == "9"));
        }
    }

    #[test]
    fn delayed_first_notification_for_a_disputed_sequence_never_reads_payload() {
        let (sender, _) = async_channel::bounded(4);
        let gate = Gate::new(sender);
        gate.start();
        assert!(matches!(
            gate.begin_selection(10, 17),
            Err(Error::Cancelled)
        ));
        let (sender, _inbox) = async_channel::bounded(4);
        let gate = Gate::new(sender);
        gate.start();
        let epoch = gate.receiving_epoch().unwrap();
        let mut scope = gate.begin_selection(11, 17).unwrap();
        scope.terminal = Some((12, None));
        drop(scope);
        assert!(!gate.observe(epoch, 12, |_| panic!("excluded metadata")));
        assert!(gate.observe(epoch, 13, |_| panic!("no active acquisition")));
    }
}
