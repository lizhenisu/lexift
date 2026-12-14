//! Synchronous facade for the host's background dispatcher. No UI thread
//! waits for the message pump, storage or a worker to join.
use crate::{Error, Result, TempScope, gate::Gate, store::Store, watch::Watch};
use async_channel::{Receiver, Sender};
use lexift_history::clipboard::{EntryId, History, Preferences, Snapshot};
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
    Delete(EntryId),
    Clear,
    Retry,
    Flush,
}
pub(super) enum Command {
    Request(Request, mpsc::SyncSender<Result<()>>),
    Capture,
    #[cfg(all(windows, not(any(test, feature = "native-tests"))))]
    MonitorError(u64, Error),
}

struct Writer {
    preferences: Preferences,
    history: History,
    store: Store,
    gate: Arc<Gate>,
    watch: Option<Watch>,
    isolated: bool,
    dirty: bool,
    error: Option<Error>,
    output: Sender<Update>,
}
impl Writer {
    fn publish(&self) {
        let _ = self.output.force_send(Update {
            snapshot: self.history.snapshot(),
            preferences: self.preferences,
            recording: self.gate.epoch().is_some(),
            error: self.error,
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
        if !prefs.enabled {
            self.stop();
        }
        self.preferences = prefs;
        self.dirty |= self.history.trim(prefs.limit);
        self.flush()?;
        if prefs.enabled && self.gate.epoch().is_none() {
            self.gate.start();
            if !self.isolated {
                match Watch::start(self.gate.clone()) {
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
            Request::Flush => self.flush(),
            Request::Clear => {
                self.gate.barrier();
                self.store.clear()?;
                self.history.clear();
                self.dirty = false;
                self.configure(self.preferences)
            }
            Request::Delete(id) => {
                // A failed deletion keeps the row and the last good file.
                // A retry uses the original entry ID even after a reordering.
                let mut candidate = self.history.clone();
                if !candidate.delete(id) {
                    return Err(Error::Changed);
                }
                if let Some(original) = self.history.get(id) {
                    self.gate.discard_matching(original.text());
                }
                self.store.save(&candidate)?;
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
                Command::Request(request, tx) => {
                    let result = self.request(request);
                    self.error = result.err();
                    self.publish();
                    let _ = tx.send(result);
                }
                Command::Capture => {
                    let revision = self.history.revision();
                    let mut invalid = false;
                    for mut sample in self.gate.drain() {
                        if !self.preferences.enabled || self.gate.epoch() != Some(sample.epoch) {
                            continue;
                        }
                        invalid |= self
                            .history
                            .record(std::mem::take(&mut sample.text), self.preferences.limit)
                            .is_err();
                    }
                    if invalid {
                        self.error = Some(Error::Invalid);
                    } else {
                        self.dirty |= revision != self.history.revision();
                        self.error = self.flush().err();
                    }
                    self.publish();
                }
                #[cfg(all(windows, not(any(test, feature = "native-tests"))))]
                Command::MonitorError(epoch, error) => {
                    if self.gate.epoch() == Some(epoch) {
                        self.error = Some(error);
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
    queue: Sender<Command>,
    stream: Receiver<Update>,
    gate: Arc<Gate>,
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
        Self::start(directory, prefs, false)
    }
    /// Real user-scoped encryption on the caller's isolated test directory.
    /// No OS clipboard listener, clipboard content or injected input.
    pub fn isolated(directory: PathBuf, prefs: Preferences) -> Result<Self> {
        Self::start(directory, prefs, true)
    }
    fn start(directory: PathBuf, prefs: Preferences, isolated: bool) -> Result<Self> {
        if !prefs.valid() {
            return Err(Error::Invalid);
        }
        let (store, history) = Store::open(directory)?;
        let (queue, inbox) = async_channel::bounded(16);
        let (output, stream) = async_channel::bounded(1);
        let (ready, wait) = mpsc::sync_channel(1);
        let gate = Gate::new(queue.clone());
        let actor = Writer {
            preferences: prefs,
            history,
            store,
            gate: gate.clone(),
            watch: None,
            isolated,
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
            queue,
            stream,
            gate,
            task: Mutex::new(Some(task)),
            #[cfg(any(test, feature = "native-tests"))]
            isolated,
        })
    }
    /// One consumer. A blocked UI always receives the latest complete state.
    pub fn updates(&self) -> Receiver<Update> {
        self.stream.clone()
    }
    pub fn begin_temporary(&self) -> TempScope {
        self.gate.begin()
    }
    fn request(&self, request: Request) -> Result<()> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.queue
            .send_blocking(Command::Request(request, tx))
            .map_err(|_| Error::Cancelled)?;
        rx.recv().map_err(|_| Error::Unavailable)?
    }
    pub fn configure(&self, prefs: Preferences) -> Result<()> {
        self.request(Request::Configure(prefs))
    }
    pub fn delete(&self, id: EntryId) -> Result<()> {
        self.request(Request::Delete(id))
    }
    /// Only after an explicit confirmation. Does not disable recording.
    pub fn clear(&self) -> Result<()> {
        self.request(Request::Clear)
    }
    pub fn retry(&self) -> Result<()> {
        self.request(Request::Retry)
    }
    pub fn flush(&self) -> Result<()> {
        self.request(Request::Flush)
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
        self.queue.close();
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
        self.queue.close();
    }
}
