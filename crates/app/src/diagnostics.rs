//! Bounded, failure-only local diagnostics for the primary instance.
//! Worker processes and standalone previews do not install this writer.
pub(crate) use format::Event;
use lexift_storage::diagnostics::{self as format, Report};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicU32, AtomicUsize, Ordering},
        mpsc::{self, SyncSender},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[cfg(test)]
mod tests;

const CAPACITY: usize = 16;
const FINISH: Duration = Duration::from_millis(250);

struct Message {
    report: Report,
    done: Option<SyncSender<()>>,
}
#[derive(Default)]
struct Counts {
    handled: AtomicU32,
    failures: AtomicU32,
    skipped: AtomicU32,
    pending: AtomicUsize,
}

struct State {
    directory: PathBuf,
    started: Instant,
    counts: Arc<Counts>,
    writer: OnceLock<SyncSender<Message>>,
    starting: Mutex<()>,
}

static CURRENT: OnceLock<Weak<State>> = OnceLock::new();
thread_local! {
    static IN_REPORT:Cell<bool> = const { Cell::new(false) };
}

pub(crate) struct Guard(Arc<State>);

pub(crate) fn install(root: PathBuf) -> Option<Guard> {
    if !root.is_absolute() {
        return None;
    }
    let current = Arc::new(State::new(root));
    CURRENT.set(Arc::downgrade(&current)).ok()?;
    // Never format PanicHookInfo, a stack trace or a path, even on stderr.
    std::panic::set_hook(Box::new(|_| fault(Event::Panic)));
    Some(Guard(current))
}

fn increment(counter: &AtomicU32) {
    let _ = counter.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
        Some(n.saturating_add(1))
    });
}

pub(crate) fn handled() {
    if let Some(state) = CURRENT.get().and_then(Weak::upgrade) {
        increment(&state.counts.handled);
    }
}

pub(crate) fn fault(event: Event) {
    if let Some(state) = CURRENT.get().and_then(Weak::upgrade) {
        state.submit(event);
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if self.0.counts.failures.load(Ordering::Relaxed) != 0 && !std::thread::panicking() {
            self.0.submit(Event::Exit);
        }
    }
}

impl State {
    fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            started: Instant::now(),
            counts: Arc::default(),
            writer: OnceLock::new(),
            starting: Mutex::new(()),
        }
    }
    fn sender(&self) -> Option<&SyncSender<Message>> {
        if let Some(tx) = self.writer.get() {
            return Some(tx);
        }
        let _lock = self.starting.try_lock().ok()?;
        if let Some(tx) = self.writer.get() {
            return Some(tx);
        }
        let root = self.directory.clone();
        let counts = self.counts.clone();
        // Reserve two terminal messages even when ordinary faults fill the queue.
        let (tx, rx) = mpsc::sync_channel::<Message>(CAPACITY + 2);
        std::thread::Builder::new()
            .name("local-diagnostics".into())
            .spawn(move || {
                // A failure inside this writer must not recursively report to itself.
                IN_REPORT.with(|flag| flag.set(true));
                while let Ok(message) = rx.recv() {
                    if message.done.is_none() {
                        counts.pending.fetch_sub(1, Ordering::Relaxed);
                    }
                    let stored = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .ok()
                        .and_then(|now| u32::try_from(now.as_secs() / 86400).ok())
                        .and_then(|day| store(&root, day, message.report));
                    if stored.is_none() {
                        increment(&counts.skipped);
                    }
                    if let Some(done) = message.done {
                        let _ = done.try_send(());
                    }
                }
            })
            .ok()?;
        Some(self.writer.get_or_init(|| tx))
    }
    fn submit(&self, event: Event) {
        let _ = IN_REPORT.try_with(|flag| {
            if flag.replace(true) {
                return;
            }
            struct Leave<'a>(&'a Cell<bool>);
            impl Drop for Leave<'_> {
                fn drop(&mut self) {
                    self.0.set(false);
                }
            }
            let _guard = Leave(flag);
            self.send(event);
        });
    }
    fn send(&self, event: Event) {
        let counts = &self.counts;
        if event != Event::Exit {
            increment(&counts.failures);
        }
        let Some(tx) = self.sender() else {
            increment(&counts.skipped);
            return;
        };
        let terminal = matches!(event, Event::Panic | Event::Exit);
        if !terminal
            && counts
                .pending
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                    (n < CAPACITY).then_some(n + 1)
                })
                .is_err()
        {
            increment(&counts.skipped);
            return;
        }
        let report = Report {
            event,
            uptime_ms: u32::try_from(self.started.elapsed().as_millis()).unwrap_or(u32::MAX),
            handled: counts.handled.load(Ordering::Relaxed),
            failures: counts.failures.load(Ordering::Relaxed),
            skipped: counts.skipped.load(Ordering::Relaxed),
        };
        let wait = terminal.then(|| mpsc::sync_channel(1));
        let message = Message {
            report,
            done: wait.as_ref().map(|v| v.0.clone()),
        };
        if tx.try_send(message).is_err() {
            if !terminal {
                counts.pending.fetch_sub(1, Ordering::Relaxed);
            }
            increment(&counts.skipped);
        } else if let Some((_, rx)) = wait {
            // The ordinary UI path never waits. Bound the final flush even
            // if the volume is offline or the worker has stopped.
            let _ = rx.recv_timeout(FINISH);
        }
    }
}

#[cfg(windows)]
fn store(root: &Path, day: u32, report: Report) -> Option<()> {
    lexift_platform::export::update_document(root, format::file(day), format::LIMIT, |old| {
        format::append(day, old, report)
    })
    .ok()
}

#[cfg(not(windows))]
fn store(_: &Path, _: u32, _: Report) -> Option<()> {
    None
}
