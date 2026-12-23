//! Synchronous facade for the host's background dispatcher. No UI thread
//! waits for the message pump, storage or a worker to join.
use crate::{Error, Result, TempScope, gate::Gate, store::Store, watch::Watch};
use async_channel::{Receiver, Sender};
use lexift_history::{
    EventOrder,
    clipboard::{ConfirmedClear, EntryId, History, Preferences, Snapshot},
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
};

#[derive(Clone)]
pub struct Update {
    pub snapshot: Snapshot,
    pub preferences: Preferences,
    pub recording: bool,
    pub error: Option<Error>,
}

pub(super) enum Request {
    Configure(Preferences),
    Delete(EntryId, EventOrder),
    Clear(ConfirmedClear),
    Retry,
    RetryRead(EventOrder),
    Flush,
    Finish(Arc<std::sync::atomic::AtomicBool>, Option<u64>),
}
pub(super) enum Command {
    Request(Request, mpsc::SyncSender<Result<()>>),
    Capture,
    #[cfg(all(test, windows))]
    Hold(mpsc::SyncSender<()>, mpsc::Receiver<()>),
    #[cfg(feature = "native-tests")]
    SlowWrite(mpsc::SyncSender<()>),
    #[cfg(all(windows, any(test, not(feature = "native-tests"))))]
    MonitorError(u64, Option<Error>),
}

type Register = fn(Arc<Gate>) -> Result<Watch>;

struct Writer {
    preferences: Preferences,
    history: History,
    store: Store,
    gate: Arc<Gate>,
    watch: Option<Watch>,
    register: Option<Register>,
    dirty: bool,
    error: Option<Error>,
    output: Sender<Update>,
}
impl Writer {
    fn pending_read_error(&self) -> Option<Error> {
        let epoch = self.gate.receiving_epoch()?;
        self.gate.retry(epoch).map(|(id, _)| Error::ReadFailed(id))
    }
    fn lost_monitor(&self) -> bool {
        self.watch.as_ref().is_some_and(Watch::failed)
    }
    fn publish(&self) {
        // The observer can exit normally while the writer is still draining
        // a batch that preceded a committed pause. Do not offer a restart.
        let receiving = self.gate.receiving_epoch().is_some();
        let lost = (receiving && self.lost_monitor())
            || (self.preferences.enabled && self.register.is_some() && self.watch.is_none());
        let _ = self.output.force_send(Update {
            snapshot: self.history.snapshot(),
            preferences: self.preferences,
            recording: receiving && !lost,
            error: self.error.or_else(|| {
                if lost {
                    Some(Error::Monitoring)
                } else {
                    self.pending_read_error()
                }
            }),
        });
    }
    fn stop(&mut self) {
        self.gate.stop();
        self.watch = None;
    }
    fn flush(&mut self) -> Result<()> {
        if self.store.blocked() {
            return Err(Error::Corrupt);
        }
        if self.dirty {
            self.store.save(&self.history)?;
            self.dirty = false;
        }
        Ok(())
    }
    fn configure(&mut self, prefs: Preferences) -> Result<()> {
        if !prefs.valid() {
            return Err(Error::Invalid);
        }
        // Retire a failed generation before granting a fresh subscription.
        if !prefs.enabled || self.lost_monitor() {
            self.stop();
        }
        self.preferences = prefs;
        self.dirty |= self.history.trim(prefs.limit);
        self.flush()?;
        if prefs.enabled && self.gate.epoch().is_none() {
            self.gate.start();
            if let Some(register) = self.register {
                match register(self.gate.clone()) {
                    Ok(watch) => self.watch = Some(watch),
                    Err(error) => {
                        self.stop();
                        return Err(error);
                    }
                }
            }
        }
        Ok(())
    }
    fn request(&mut self, request: Request) -> Result<()> {
        match request {
            Request::Configure(prefs) => self.configure(prefs),
            Request::Retry => self.configure(self.preferences),
            Request::RetryRead(id) => {
                if self.pending_read_error() != Some(Error::ReadFailed(id))
                    || !self.preferences.enabled
                {
                    return Err(Error::Cancelled);
                }
                self.watch.as_ref().ok_or(Error::Cancelled)?.retry(id)
            }
            Request::Flush => self.flush(),
            Request::Finish(decided, discard) => {
                if self.dirty
                    && let Err(error) = self.flush()
                {
                    if discard != Some(self.history.revision()) {
                        return Err(error);
                    }
                    self.gate.close_if_idle(&decided)?;
                    self.dirty = false;
                    return Ok(());
                }
                self.gate.close_if_idle(&decided)
            }
            Request::Clear(review) => {
                if review.revision != self.history.revision() {
                    return Err(Error::Changed);
                }
                self.gate
                    .remove_on_success(None, review.at, || self.store.clear())
                    .map_err(|e| {
                        if e == Error::Storage {
                            Error::ClearFailed
                        } else {
                            e
                        }
                    })?;
                self.history.clear();
                self.dirty = false;
                self.configure(self.preferences)
            }
            Request::Delete(id, confirmed) => {
                // A failed deletion keeps the row and the last good file.
                // A retry uses the original entry ID even after a reordering.
                let mut candidate = self.history.clone();
                if !candidate.delete(id) {
                    return Err(Error::Changed);
                }
                let original = self.history.get(id).ok_or(Error::Changed)?;
                self.gate
                    .remove_on_success(Some(original.text()), confirmed, || {
                        self.store.save(&candidate)
                    })
                    .map_err(|e| {
                        if e == Error::Storage {
                            Error::DeleteFailed
                        } else {
                            e
                        }
                    })?;
                self.history = candidate;
                self.dirty = false;
                Ok(())
            }
        }
    }
    fn run(mut self, inbox: Receiver<Command>, ready: mpsc::SyncSender<()>) -> Result<()> {
        self.error = self.configure(self.preferences).err();
        self.publish();
        let _ = ready.send(());
        while let Ok(command) = inbox.recv_blocking() {
            match command {
                #[cfg(feature = "native-tests")]
                Command::SlowWrite(started) => {
                    let _ = started.send(());
                    thread::sleep(std::time::Duration::from_millis(1800));
                }
                #[cfg(all(test, windows))]
                Command::Hold(started, resume) => {
                    started.send(()).unwrap();
                    resume
                        .recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap();
                }
                Command::Request(request, tx) => {
                    let result = self.request(request);
                    if result != Err(Error::Cancelled) {
                        self.error = result.err().filter(|e| !matches!(e, Error::ReadFailed(_)));
                        self.publish();
                    }
                    let _ = tx.send(result);
                }
                Command::Capture => {
                    let revision = self.history.revision();
                    let epoch = self.gate.epoch();
                    let samples = self
                        .gate
                        .drain()
                        .into_iter()
                        .filter(|s| self.preferences.enabled && epoch == Some(s.epoch))
                        .map(|mut item| std::mem::take(&mut *item.text));
                    if self
                        .history
                        .record_batch(samples, self.preferences.limit)
                        .is_err()
                    {
                        self.error = Some(Error::Invalid);
                    } else {
                        self.dirty |= revision != self.history.revision();
                        self.error = self.flush().err();
                    }
                    self.publish();
                }
                #[cfg(all(windows, any(test, not(feature = "native-tests"))))]
                Command::MonitorError(epoch, error) => {
                    if self.gate.receiving_epoch() == Some(epoch) {
                        // A read token belongs to the observer. Do not make
                        // a queued failure outlive its exact clipboard version.
                        if !matches!(
                            self.error,
                            Some(
                                Error::Storage
                                    | Error::DeleteFailed
                                    | Error::ClearFailed
                                    | Error::Corrupt
                            )
                        ) {
                            self.error = error.filter(|e| !matches!(e, Error::ReadFailed(_)));
                        }
                        self.publish();
                    }
                }
            }
        }
        self.stop();
        if self.dirty {
            self.flush()?;
        }
        Ok(())
    }
}

/// Can be shared with Arc. Open, configure, delete, clear, retry, flush and
/// shutdown run on a background executor. Only updates and begin_temporary
/// are synchronous UI-safe accessors.
pub struct Service {
    stream: Receiver<Update>,
    gate: Arc<Gate>,
    requests: Mutex<()>,
    task: Mutex<Option<thread::JoinHandle<Result<()>>>>,
    #[cfg(any(test, feature = "native-tests"))]
    isolated: bool,
}
impl Service {
    /// Pass only the application's committed, user-authorized preferences.
    pub fn open(directory: PathBuf, prefs: Preferences) -> Result<Self> {
        if cfg!(any(test, feature = "native-tests")) {
            return Err(Error::Unavailable);
        }
        Self::start(directory, prefs, Some(Watch::start))
    }
    /// Real user-scoped encryption on the caller's isolated test directory.
    /// No OS clipboard listener, clipboard content or injected input.
    pub fn isolated(directory: PathBuf, prefs: Preferences) -> Result<Self> {
        Self::start(directory, prefs, None)
    }
    fn start(directory: PathBuf, prefs: Preferences, register: Option<Register>) -> Result<Self> {
        if !prefs.valid() {
            return Err(Error::Invalid);
        }
        let (store, history) = Store::open(directory)?;
        let (queue, inbox) = async_channel::bounded(16);
        let (output, stream) = async_channel::bounded(1);
        let (ready, wait) = mpsc::sync_channel(1);
        let gate = Gate::new(queue);
        let actor = Writer {
            preferences: prefs,
            history,
            store,
            gate: gate.clone(),
            watch: None,
            register,
            dirty: false,
            error: None,
            output,
        };
        let task = thread::Builder::new()
            .name("Lexift encrypted history".into())
            .spawn(move || actor.run(inbox, ready))
            .map_err(|_| Error::Unavailable)?;
        wait.recv().map_err(|_| Error::Unavailable)?;
        Ok(Self {
            stream,
            gate,
            requests: Mutex::new(()),
            task: Mutex::new(Some(task)),
            #[cfg(any(test, feature = "native-tests"))]
            isolated: register.is_none(),
        })
    }
    /// One consumer. A blocked UI always receives the latest complete state.
    pub fn updates(&self) -> Receiver<Update> {
        self.stream.clone()
    }
    /// One explicit held selection. Do not dispatch a copy if another
    /// acquisition still owns the observer's attribution window.
    pub fn begin_selection(&self, previous: u32, source_pid: u32) -> Result<TempScope> {
        self.gate.begin_selection(previous, source_pid)
    }
    pub fn begin_temporary(&self) -> TempScope {
        self.gate.begin()
    }
    fn request(&self, request: Request) -> Result<()> {
        // Only background callers take this guard. Notification producers
        // and stop_accepting never wait for a slow disk operation.
        let _serial = self.requests.lock().unwrap_or_else(|e| e.into_inner());
        let (tx, rx) = mpsc::sync_channel(1);
        self.gate.post(Command::Request(request, tx))?;
        rx.recv().map_err(|_| Error::Unavailable)?
    }
    pub fn configure(&self, prefs: Preferences) -> Result<()> {
        self.request(Request::Configure(prefs))
    }
    pub fn delete(&self, id: EntryId, confirmed: EventOrder) -> Result<()> {
        self.request(Request::Delete(id, confirmed))
    }
    /// Only after an explicit confirmation. Does not disable recording.
    pub fn clear(&self, review: ConfirmedClear) -> Result<()> {
        self.request(Request::Clear(review))
    }
    pub fn retry(&self) -> Result<()> {
        self.request(Request::Retry)
    }
    pub fn retry_read(&self, id: EventOrder) -> Result<()> {
        self.request(Request::RetryRead(id))
    }
    pub fn flush(&self) -> Result<()> {
        self.request(Request::Flush)
    }
    /// Explicit app exit. Finish accepted updates before entering the UI
    /// framework's short shutdown callback. Failed saves must leave the
    /// writer and the in-memory rows available for retry.
    pub fn prepare_shutdown(&self, confirmed_discard: Option<u64>) -> Result<()> {
        self.prepare_within(std::time::Duration::from_secs(3), confirmed_discard)
    }
    fn prepare_within(
        &self,
        timeout: std::time::Duration,
        confirmed_discard: Option<u64>,
    ) -> Result<()> {
        use std::sync::atomic::{AtomicBool, Ordering};
        let _serial = self.requests.try_lock().map_err(|_| Error::Busy)?;
        let decided = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel(1);
        self.gate.post(Command::Request(
            Request::Finish(decided.clone(), confirmed_discard),
            tx,
        ))?;
        match rx.recv_timeout(timeout) {
            Ok(outcome) => outcome,
            Err(_) if decided.swap(true, Ordering::AcqRel) => Ok(()),
            Err(_) => Err(Error::Busy),
        }
    }
    #[cfg(feature = "native-tests")]
    pub fn delay_writer_for_test(&self) -> Result<()> {
        if !self.isolated {
            return Err(Error::Unavailable);
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.gate.post(Command::SlowWrite(tx))?;
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .map_err(|_| Error::Busy)
    }
    #[cfg(any(test, feature = "native-tests"))]
    pub fn insert_sample(&self, sequence: u32, text: String) -> Result<()> {
        if !self.isolated {
            return Err(Error::Unavailable);
        }
        let epoch = self.gate.receiving_epoch().ok_or(Error::Unavailable)?;
        self.gate.deliver(epoch, sequence, text)
    }
    /// Close the queue immediately without waiting on the UI thread.
    pub fn stop_accepting(&self) {
        self.gate.close();
    }
    /// Close admission, drain queued notifications, and wait for the final
    /// write. Closing twice or after another caller is safe.
    pub fn shutdown(&self) -> Result<()> {
        self.stop_accepting();
        let mut task = self.task.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(worker) = task.take() {
            worker.join().map_err(|_| Error::Unavailable)??;
        }
        Ok(())
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        // The host normally awaits shutdown off the UI thread. An unexpected
        // owner drop still closes the bounded queue and the worker retires.
        self.gate.close();
    }
}

#[cfg(all(test, windows))]
mod backlog {
    use super::*;
    use lexift_history::clipboard::{MAX_ENTRY_BYTES, MAX_TOTAL_BYTES};
    use std::time::Duration;

    #[test]
    fn recording_recovers_from_denied_start_and_a_dead_pump_only_on_retry() {
        fn register(gate: Arc<Gate>) -> Result<Watch> {
            // A fresh writer owns this entire progression. No test-only
            // registration has a route to the system clipboard adapter.
            thread_local! { static STEP:std::cell::Cell<u32>=const{std::cell::Cell::new(0)}; }
            let step = STEP.get();
            STEP.set(step + 1);
            match step {
                0 => Watch::denied_for_test(gate),
                1 => Watch::dead_for_test(gate),
                _ => Watch::ready_for_test(gate),
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let prefs = Preferences {
            enabled: true,
            limit: 50,
        };
        let service = Service::start(dir.path().into(), prefs, Some(register)).unwrap();
        let snapshot = || {
            service.flush().unwrap();
            service.updates().try_recv().unwrap()
        };
        let failed = snapshot();
        assert!(!failed.recording && failed.preferences.enabled);
        assert_eq!(failed.error, Some(Error::Monitoring));
        service.retry().unwrap();
        let lost = snapshot();
        assert!(!lost.recording && lost.preferences.enabled);
        assert_eq!(lost.error, Some(Error::Monitoring));
        service.retry().unwrap();
        let live = snapshot();
        assert!(live.recording && live.error.is_none());
        assert_eq!(live.snapshot.entries().len(), 1);
        service.configure(Preferences::default()).unwrap();
        let paused = snapshot();
        assert!(!paused.recording && paused.error.is_none());
        service.shutdown().unwrap();
    }

    #[test]
    fn same_preferences_cannot_hide_the_first_retryable_read_error() {
        let dir = tempfile::tempdir().unwrap();
        let prefs = Preferences {
            enabled: true,
            limit: 50,
        };
        let service = Service::isolated(dir.path().into(), prefs).unwrap();
        let epoch = service.gate.epoch().unwrap();
        let id = EventOrder::mark();
        let error = Error::ReadFailed(id);
        assert!(service.gate.set_retry(epoch, 82, Some(id)));
        service.gate.report(epoch, error);
        service.configure(prefs).unwrap();
        let state = service.updates().recv_blocking().unwrap();
        assert_eq!(state.error, Some(error));
        service.flush().unwrap();
        service
            .configure(Preferences {
                limit: 100,
                ..prefs
            })
            .unwrap();
        assert_eq!(
            service.updates().recv_blocking().unwrap().error,
            Some(error)
        );
        service.configure(Preferences::default()).unwrap();
        let state = service.updates().recv_blocking().unwrap();
        assert_eq!(state.error, None);
        assert_eq!(service.retry_read(id), Err(Error::Cancelled));
        service.shutdown().unwrap();
    }

    #[test]
    fn late_exit_preflight_cannot_close_the_active_writer_after_a_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let prefs = Preferences {
            enabled: true,
            limit: 50,
        };
        let service = Service::isolated(dir.path().into(), prefs).unwrap();
        let (start, ready) = mpsc::sync_channel(1);
        let (release, held) = mpsc::sync_channel(1);
        service.gate.post(Command::Hold(start, held)).unwrap();
        ready.recv_timeout(Duration::from_secs(3)).unwrap();
        service.insert_sample(1, "first".into()).unwrap();
        assert_eq!(
            service.prepare_within(Duration::from_millis(1), None),
            Err(Error::Busy)
        );
        release.send(()).unwrap();
        service.flush().unwrap();
        let transfer = service.begin_temporary();
        assert_eq!(service.prepare_shutdown(None), Err(Error::Busy));
        transfer.finish(None, None);
        service.insert_sample(2, "second".into()).unwrap();
        service.prepare_shutdown(None).unwrap();
        assert_eq!(
            service.insert_sample(3, "late".into()),
            Err(Error::Unavailable)
        );
        service.shutdown().unwrap();
        let reopened = Service::isolated(dir.path().into(), prefs).unwrap();
        let state = reopened.updates().recv_blocking().unwrap();
        assert_eq!(state.snapshot.entries().len(), 2);
        assert!(state.snapshot.entries()[0].text() == "second");
        reopened.shutdown().unwrap();
    }

    #[test]
    fn repeated_megabyte_values_preserve_the_entire_pending_byte_budget() {
        let (queue, inbox) = async_channel::bounded(4);
        let gate = Gate::new(queue);
        gate.start();
        let epoch = gate.receiving_epoch().unwrap();
        let limit = MAX_TOTAL_BYTES / MAX_ENTRY_BYTES;
        let item = |i: usize| format!("{i:04}{}", "🙂".repeat((MAX_ENTRY_BYTES - 4) / 4));
        for i in 1..=limit {
            gate.deliver(epoch, i as u32, item(i)).unwrap();
        }
        for sequence in 100..130 {
            gate.deliver(epoch, sequence, item(1)).unwrap();
        }
        assert_eq!(inbox.len(), 1);
        let rows = gate.drain();
        assert_eq!(rows.len(), limit);
        assert_eq!(
            rows.iter().map(|s| s.text.len()).sum::<usize>(),
            MAX_TOTAL_BYTES
        );
        assert!(rows.front().unwrap().text.starts_with("0002"));
        assert!(rows.back().unwrap().text.starts_with("0001"));
    }

    #[test]
    fn equal_user_and_temporary_text_is_filtered_by_sequence_before_deduplication() {
        let (queue, inbox) = async_channel::bounded(4);
        let gate = Gate::new(queue);
        gate.start();
        let epoch = gate.receiving_epoch().unwrap();
        let scope = gate.begin();
        for (seq, value) in [(1, "same"), (2, "other"), (3, "same"), (4, "private")] {
            gate.deliver(epoch, seq, value.into()).unwrap();
        }
        scope.finish(Some(3), Some(4));
        let cancelled = gate.begin();
        gate.deliver(epoch, 5, "other".into()).unwrap();
        gate.deliver(epoch, 6, "other ".into()).unwrap();
        cancelled.finish(None, None);
        let abandoned = gate.begin();
        gate.deliver(epoch, 7, "unattributed".into()).unwrap();
        drop(abandoned);
        assert_eq!(inbox.len(), 1);
        let rows = gate.drain();
        assert_eq!(rows.len(), 3);
        assert!(rows[0].text.as_str() == "same");
        assert!(rows[1].text.as_str() == "other");
        assert!(rows[2].text.as_str() == "other ");
    }

    #[test]
    fn publications_keep_new_copies_and_filter_temporary_sequences_across_the_cut() {
        for clear in [false, true] {
            for succeed in [false, true] {
                for finish_inside in [false, true] {
                    let (queue, inbox) = async_channel::bounded(4);
                    let gate = Gate::new(queue);
                    gate.start();
                    let epoch = gate.receiving_epoch().unwrap();
                    gate.deliver(epoch, 1, "older".into()).unwrap();
                    gate.deliver(epoch, 2, "same".into()).unwrap();
                    let mut temporary = Some(gate.begin());
                    gate.deliver(epoch, 3, "temporary".into()).unwrap();
                    gate.deliver(epoch, 4, "before".into()).unwrap();
                    let result = gate.remove_on_success(
                        (!clear).then_some("same"),
                        EventOrder::mark(),
                        || {
                            let live = gate.receiving_epoch().unwrap();
                            assert_eq!(live != epoch, clear);
                            if clear {
                                gate.deliver(epoch, 55, "stale".into())?;
                            }
                            gate.deliver(live, 5, "restored".into())?;
                            gate.deliver(live, 6, "same".into())?;
                            if finish_inside {
                                temporary.take().unwrap().finish(Some(3), Some(5));
                            }
                            gate.deliver(live, 7, "after".into())?;
                            if succeed { Ok(()) } else { Err(Error::Storage) }
                        },
                    );
                    assert_eq!(result.is_ok(), succeed);
                    if let Some(temporary) = temporary {
                        temporary.finish(Some(3), Some(5));
                    }
                    assert_eq!(inbox.len(), 1);
                    let rows = gate.drain();
                    let expected = if clear && succeed {
                        &["same", "after"][..]
                    } else {
                        &["older", "before", "same", "after"][..]
                    };
                    assert_eq!(rows.len(), expected.len());
                    assert!(rows.iter().all(|s| Some(s.epoch) == gate.epoch()));
                    assert!(
                        rows.iter()
                            .map(|s| s.text.as_str())
                            .eq(expected.iter().copied())
                    );
                }
            }
        }
    }

    #[test]
    fn failed_clear_then_successful_delete_only_removes_the_authorized_value() {
        let (queue, inbox) = async_channel::bounded(4);
        let gate = Gate::new(queue);
        gate.start();
        let epoch = gate.receiving_epoch().unwrap();
        for n in 1..=200 {
            gate.deliver(epoch, n, n.to_string()).unwrap();
        }
        let denied = gate.remove_on_success(None, EventOrder::mark(), || Err(Error::Storage));
        assert_eq!(denied, Err(Error::Storage));
        gate.remove_on_success(Some("7"), EventOrder::mark(), || Ok(()))
            .unwrap();
        gate.deliver(gate.receiving_epoch().unwrap(), 201, "201".into())
            .unwrap();
        assert_eq!(inbox.len(), 1);
        let rows = gate.drain();
        assert_eq!(rows.len(), 200);
        assert!(rows.iter().all(|s| Some(s.epoch) == gate.epoch()));
        assert!(
            rows.iter()
                .zip((1..=201).filter(|n| *n != 7))
                .all(|(s, n)| { s.text.as_str() == n.to_string() })
        );
    }

    #[test]
    fn duplicate_bursts_while_writing_preserve_distinct_samples_and_record_ids() {
        let dir = tempfile::tempdir().unwrap();
        let prefs = Preferences {
            enabled: true,
            limit: 200,
        };
        let service = Service::isolated(dir.path().into(), prefs).unwrap();
        service.insert_sample(1, "repeated".into()).unwrap();
        service.flush().unwrap();
        let id = service
            .updates()
            .recv_blocking()
            .unwrap()
            .snapshot
            .entries()[0]
            .id();
        let (start, ready) = mpsc::sync_channel(1);
        let (release, held) = mpsc::sync_channel(1);
        service.gate.post(Command::Hold(start, held)).unwrap();
        ready.recv_timeout(Duration::from_secs(3)).unwrap();
        for i in 2..=200 {
            service.insert_sample(i, format!("sample-{i}")).unwrap();
        }
        for i in 201..=650 {
            service.insert_sample(i, "repeated".into()).unwrap();
        }
        service.stop_accepting();
        release.send(()).unwrap();
        service.shutdown().unwrap();
        let reader = Service::isolated(dir.path().into(), prefs).unwrap();
        let state = reader.updates().recv_blocking().unwrap();
        let rows = state.snapshot.entries();
        assert_eq!(rows.len(), 200);
        assert_eq!(rows[0].id(), id);
        assert!(rows[0].text() == "repeated");
        assert!(rows[1].text() == "sample-200");
        assert!(rows[199].text() == "sample-2");
        reader.shutdown().unwrap();
    }

    #[test]
    fn a_slow_writer_drains_the_final_accepted_samples_on_shutdown() {
        let dir = tempfile::tempdir().unwrap();
        let prefs = Preferences {
            enabled: true,
            limit: 50,
        };
        let service = Arc::new(Service::isolated(dir.path().into(), prefs).unwrap());
        let (start, ready) = mpsc::sync_channel(1);
        let (release, held) = mpsc::sync_channel(1);
        service.gate.post(Command::Hold(start, held)).unwrap();
        ready.recv_timeout(Duration::from_secs(3)).unwrap();
        for i in 1..=51 {
            service.insert_sample(i, format!("test-{i}")).unwrap();
        }
        service.stop_accepting();
        assert_eq!(
            service.insert_sample(52, "late".into()),
            Err(Error::Unavailable)
        );
        let worker = thread::spawn(move || service.shutdown());
        assert!(!worker.is_finished());
        release.send(()).unwrap();
        worker.join().unwrap().unwrap();
        let reopened = Service::isolated(dir.path().into(), Preferences::default()).unwrap();
        let state = reopened.updates().recv_blocking().unwrap();
        assert_eq!(state.snapshot.entries().len(), 50);
        assert_eq!(state.snapshot.entries()[0].text(), "test-51");
        assert_eq!(state.snapshot.entries()[49].text(), "test-2");
        reopened.shutdown().unwrap();
    }

    #[test]
    fn a_queued_pause_revokes_admission_before_the_pending_capture_drains() {
        // The writer is deliberately parked until after both deliveries.
        // A pre-existing Capture token must not absorb post-consent data.
        let (queue, inbox) = async_channel::bounded(4);
        let gate = Gate::new(queue);
        gate.start();
        let old = gate.receiving_epoch().unwrap();
        gate.deliver(old, 1, "before".into()).unwrap();
        assert!(gate.observe(old, 2, |_| None));
        assert!(gate.set_retry(old, 2, Some(EventOrder::mark())));
        gate.post(Command::Request(
            Request::Configure(Preferences::default()),
            mpsc::sync_channel(1).0,
        ))
        .unwrap();
        gate.deliver(old, 2, "delayed".into()).unwrap();
        gate.deliver(old, 3, "after".into()).unwrap();
        assert!(matches!(inbox.try_recv(), Ok(Command::Capture)));
        let rows = gate.drain();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].text.as_str() == "before");
        assert_eq!(Some(rows[0].epoch), gate.epoch());
        assert!(gate.receiving_epoch().is_none());
        assert!(!gate.allows_read(old, 2));
        assert!(!gate.observe(old, 3, |_| None));
        assert!(gate.retry(old).is_none());
        assert!(matches!(inbox.try_recv(), Ok(Command::Request(..))));
        gate.stop();
        gate.start();
        let next = gate.receiving_epoch().unwrap();
        assert_ne!(next, old);
        gate.deliver(old, 4, "retired".into()).unwrap();
        gate.deliver(next, 5, "resumed".into()).unwrap();
        assert!(matches!(inbox.try_recv(), Ok(Command::Capture)));
        assert!(inbox.is_empty());
        let rows = gate.drain();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].text.as_str() == "resumed");
        assert_eq!(rows[0].epoch, next);
    }

    #[test]
    fn monitor_error_flood_preserves_the_pause_boundary_in_either_order() {
        for capture_first in [false, true] {
            let (queue, inbox) = async_channel::bounded(4);
            let gate = Gate::new(queue);
            gate.start();
            let epoch = gate.receiving_epoch().unwrap();
            for _ in 0..32 {
                gate.report(epoch, Error::Monitoring);
            }
            assert_eq!(inbox.len(), 2);
            if capture_first {
                gate.deliver(epoch, 1, "accepted".into()).unwrap();
            }
            let (reply, _) = mpsc::sync_channel(1);
            gate.post(Command::Request(
                Request::Configure(Preferences::default()),
                reply,
            ))
            .unwrap();
            if !capture_first {
                gate.deliver(epoch, 1, "accepted".into()).unwrap();
            }
            assert_eq!(inbox.len(), 3 + usize::from(capture_first));
            gate.close();
            assert!(matches!(inbox.try_recv(), Ok(Command::MonitorError(..))));
            assert!(matches!(inbox.try_recv(), Ok(Command::MonitorError(..))));
            if capture_first {
                assert!(matches!(inbox.try_recv(), Ok(Command::Capture)));
            }
            assert!(matches!(
                inbox.try_recv().unwrap(),
                Command::Request(Request::Configure(_), _)
            ));
            assert!(inbox.is_empty());
            assert_eq!(gate.drain().len(), usize::from(capture_first));
        }
    }

    #[test]
    fn a_rejected_pause_or_a_limit_change_cannot_cancel_live_reads() {
        let (queue, inbox) = async_channel::bounded(4);
        let gate = Gate::new(queue);
        gate.start();
        let epoch = gate.receiving_epoch().unwrap();
        let failed = EventOrder::mark();
        assert!(gate.set_retry(epoch, 5, Some(failed)));
        for prefs in [
            Preferences {
                enabled: false,
                limit: 0,
            },
            Preferences {
                enabled: true,
                limit: 200,
            },
        ] {
            gate.post(Command::Request(
                Request::Configure(prefs),
                mpsc::sync_channel(1).0,
            ))
            .unwrap();
            assert_eq!(gate.receiving_epoch(), Some(epoch));
            assert_eq!(gate.retry(epoch), Some((failed, 5)));
            assert!(matches!(inbox.try_recv(), Ok(Command::Request(..))));
        }
    }

    #[test]
    fn abandoned_exit_requests_never_consume_the_pause_slot() {
        for capture_first in [false, true] {
            let (queue, inbox) = async_channel::bounded(4);
            let gate = Gate::new(queue);
            gate.start();
            let epoch = gate.receiving_epoch().unwrap();
            if capture_first {
                gate.deliver(epoch, 5, "kept".into()).unwrap();
            }
            let preflight = || {
                Command::Request(
                    Request::Finish(Arc::new(std::sync::atomic::AtomicBool::new(true)), None),
                    mpsc::sync_channel(1).0,
                )
            };
            gate.post(preflight()).unwrap();
            gate.post(preflight()).unwrap();
            assert_eq!(gate.post(preflight()), Err(Error::Busy));
            if !capture_first {
                gate.deliver(epoch, 5, "kept".into()).unwrap();
            }
            gate.post(Command::Request(
                Request::Configure(Preferences::default()),
                mpsc::sync_channel(1).0,
            ))
            .unwrap();
            assert_eq!(inbox.len(), 4);
            assert!(gate.receiving_epoch().is_none());
            gate.deliver(epoch, 6, "late".into()).unwrap();
            assert_eq!(gate.drain().len(), 1);
        }
    }

    #[test]
    fn a_full_command_backlog_reserves_the_capture_notification() {
        let (queue, inbox) = async_channel::bounded(3);
        let gate = Gate::new(queue);
        gate.start();
        let epoch = gate.receiving_epoch().unwrap();
        let temporary = gate.begin();
        gate.deliver(epoch, 6, "hidden".into()).unwrap();
        gate.deliver(epoch, 7, "concurrent".into()).unwrap();
        let flush = || Command::Request(Request::Flush, mpsc::sync_channel(1).0);
        gate.post(flush()).unwrap();
        gate.post(flush()).unwrap();
        assert_eq!(gate.post(flush()), Err(Error::Busy));
        temporary.finish(Some(6), None);
        gate.deliver(epoch, 8, "last".into()).unwrap();
        gate.close();
        assert!(matches!(inbox.try_recv(), Ok(Command::Request(..))));
        assert!(matches!(inbox.try_recv(), Ok(Command::Request(..))));
        assert!(matches!(inbox.try_recv(), Ok(Command::Capture)));
        assert!(inbox.try_recv().is_err());
        let entries = gate.drain();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text.as_str(), "concurrent");
        assert_eq!(entries[1].text.as_str(), "last");
    }
}
