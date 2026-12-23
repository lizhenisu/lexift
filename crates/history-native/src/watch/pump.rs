//! One private message queue per registration. A stop never depends on a
//! posted message, a responding clipboard owner, or a free queue slot.
use crate::{Error, Result, gate::Gate};
use lexift_history::EventOrder;
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

const START: Duration = Duration::from_millis(1200);
const JOIN_MS: u32 = 250;
// A blocked owner may still be servicing one previous generation. A
// second stall leaves recording off and explicitly retryable. Both slots
// are released by the actual worker, never by a timed-out controller.
const LIMIT: usize = 2;
struct Permit(Arc<AtomicUsize>);
impl Permit {
    fn claim(slots: Arc<AtomicUsize>) -> Result<Self> {
        slots
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < LIMIT).then_some(n + 1)
            })
            .map_err(|_| Error::Monitoring)?;
        Ok(Self(slots))
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

type Ticket = (EventOrder, Instant);
struct Retry {
    request: Ticket,
    reply: mpsc::SyncSender<Result<()>>,
}

fn event(manual: bool) -> Result<OwnedHandle> {
    // SAFETY: Anonymous event, no inherited handles or borrowed storage.
    let raw = unsafe { CreateEventW(null(), manual.into(), 0, null()) };
    if raw.is_null() {
        return Err(Error::Monitoring);
    }
    // SAFETY: A successful CreateEventW transfers ownership of one handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

/// Each start creates fresh signals. A controller can never wake a thread
/// whose OS thread id was recycled, or donate a retry to a later generation.
struct Signals {
    cancelled: AtomicBool,
    stop: OwnedHandle,
    wake: OwnedHandle,
    retry: Mutex<Option<Retry>>,
}
impl Signals {
    fn new() -> Result<Self> {
        Ok(Self {
            cancelled: AtomicBool::new(false),
            stop: event(true)?,
            wake: event(false)?,
            retry: Mutex::default(),
        })
    }
    fn take(&self) -> Option<Retry> {
        self.retry.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
    fn epoch(&self, gate: &Gate) -> Option<u64> {
        // Bind the read to this sample's epoch BEFORE checking the thread
        // generation. A preempted observer must never fetch a later epoch.
        let epoch = gate.receiving_epoch()?;
        (!self.cancelled.load(Ordering::Acquire)).then_some(epoch)
    }
}

/// Only the production adapter subscribes to system clipboard changes.
/// The controlled source uses a private WM_APP message and synthetic reads.
pub(super) trait Source: Send + 'static {
    const UPDATE: u32;
    fn register(&mut self, hwnd: HWND) -> Result<()>;
    fn unregister(&mut self, hwnd: HWND);
    fn read(&mut self, gate: &Gate, epoch: u64, request: Option<Ticket>) -> Result<()>;
}

struct Window(HWND);
impl Window {
    fn create() -> Result<Self> {
        // SAFETY: Message-only built-in class owned by this worker. No
        // application pointers or custom window callbacks are installed.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if hwnd.is_null() {
            Err(Error::Monitoring)
        } else {
            Ok(Self(hwnd))
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: Confined to this window's creating thread.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
struct Registration<S: Source> {
    window: Window,
    source: S,
}
impl<S: Source> Drop for Registration<S> {
    fn drop(&mut self) {
        self.source.unregister(self.window.0);
    }
}

/// Report an unexpected loop exit even on unwinding, before unregistering
/// the source. Explicit shutdown has already revoked this generation.
struct Online<'a> {
    gate: &'a Gate,
    signals: &'a Signals,
}
impl Drop for Online<'_> {
    fn drop(&mut self) {
        let epoch = self.gate.receiving_epoch();
        if !self.signals.cancelled.swap(true, Ordering::AcqRel)
            && let Some(epoch) = epoch
        {
            self.gate.report(epoch, Error::Monitoring);
        }
        self.signals.take();
    }
}

fn sample(gate: &Gate, source: &mut impl Source, epoch: u64) {
    let prior = gate.retry(epoch);
    match source.read(gate, epoch, None) {
        Err(error) if error != Error::Cancelled => gate.report(epoch, error),
        // Empty or excluded data can retire a retry without queuing text.
        _ if prior.is_some() && gate.retry(epoch).is_none() => gate.notify_monitor(epoch, None),
        _ => {}
    }
}

fn run<S: Source>(
    gate: Arc<Gate>,
    signals: Arc<Signals>,
    mut source: S,
    ready: mpsc::SyncSender<()>,
) -> Result<()> {
    let window = Window::create()?;
    if signals.epoch(&gate).is_none() {
        return Err(Error::Cancelled);
    }
    source.register(window.0)?;
    let mut registered = Registration { window, source };
    // Zero-capacity handshake. A tardy registration cannot read a single
    // byte unless the controller actually accepted this generation.
    ready.send(()).map_err(|_| Error::Cancelled)?;
    let _online = Online {
        gate: &gate,
        signals: &signals,
    };
    let handles = [signals.stop.as_raw_handle(), signals.wake.as_raw_handle()];
    let Some(epoch) = signals.epoch(&gate) else {
        return Ok(());
    };
    sample(&gate, &mut registered.source, epoch);
    while signals.epoch(&gate).is_some() {
        // SAFETY: The Arc keeps both handles alive through the wait. Stop
        // has priority even if the window's message queue is saturated.
        let wait = unsafe {
            MsgWaitForMultipleObjectsEx(
                2,
                handles.as_ptr(),
                INFINITE,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        match wait {
            WAIT_OBJECT_0 => break,
            1 => {
                if let Some(request) = signals.take() {
                    let result = signals
                        .epoch(&gate)
                        .ok_or(Error::Cancelled)
                        .and_then(|epoch| {
                            registered.source.read(&gate, epoch, Some(request.request))
                        });
                    let _ = request.reply.send(result);
                }
            }
            2 => {
                let mut message = MSG::default();
                // SAFETY: This thread owns its queue. A system wake or a
                // sent message need not leave a posted message behind.
                if unsafe { PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) } == 0 {
                    continue;
                }
                if message.message == WM_QUIT {
                    return Err(Error::Monitoring);
                }
                if message.hwnd == registered.window.0 && message.message == S::UPDATE {
                    let Some(epoch) = signals.epoch(&gate) else {
                        break;
                    };
                    sample(&gate, &mut registered.source, epoch);
                } else {
                    // SAFETY: A message removed from this thread's queue.
                    unsafe {
                        DispatchMessageW(&message);
                    }
                }
            }
            _ => return Err(Error::Monitoring),
        }
    }
    Ok(())
}

pub(crate) struct Watch {
    task: Option<thread::JoinHandle<()>>,
    signals: Arc<Signals>,
}
impl Watch {
    #[cfg(not(test))]
    pub fn start(gate: Arc<Gate>) -> Result<Self> {
        use std::sync::OnceLock;
        static SLOTS: OnceLock<Arc<AtomicUsize>> = OnceLock::new();
        Self::launch(
            gate,
            super::windows::Clipboard::default(),
            SLOTS.get_or_init(Arc::default).clone(),
            START,
        )
    }
    #[cfg(test)]
    pub fn start(_: Arc<Gate>) -> Result<Self> {
        Err(Error::Unavailable)
    }

    fn launch(
        gate: Arc<Gate>,
        source: impl Source,
        slots: Arc<AtomicUsize>,
        timeout: Duration,
    ) -> Result<Self> {
        let permit = Permit::claim(slots)?;
        let signals = Arc::new(Signals::new()?);
        let thread_signals = signals.clone();
        let (ready, wait) = mpsc::sync_channel(0);
        let task = thread::Builder::new()
            .name("Lexift history notifications".into())
            .spawn(move || {
                let _permit = permit;
                let _ = run(gate, thread_signals, source, ready);
            })
            .map_err(|_| Error::Monitoring)?;
        let watch = Self {
            task: Some(task),
            signals,
        };
        let outcome = wait.recv_timeout(timeout);
        drop(wait);
        outcome.map_err(|_| Error::Monitoring)?;
        Ok(watch)
    }

    pub fn failed(&self) -> bool {
        self.signals.cancelled.load(Ordering::Acquire)
            || self.task.as_ref().is_none_or(|task| task.is_finished())
    }

    pub fn retry(&self, id: EventOrder) -> Result<()> {
        self.retry_with(id, signal)
    }

    fn retry_with(&self, id: EventOrder, notify: impl FnOnce(&OwnedHandle) -> bool) -> Result<()> {
        if self.failed() {
            return Err(Error::Monitoring);
        }
        let (reply, answer) = mpsc::sync_channel(1);
        let deadline = Instant::now() + Duration::from_secs(1);
        {
            let mut slot = self.signals.retry.lock().unwrap_or_else(|e| e.into_inner());
            if slot.is_some() {
                return Err(Error::Busy);
            }
            *slot = Some(Retry {
                request: (id, deadline),
                reply,
            });
        }
        if notify(&self.signals.wake)
            && let Ok(result) = answer.recv_timeout(Duration::from_millis(1200))
        {
            return result;
        }
        self.signals.take();
        Err(if self.failed() {
            Error::Monitoring
        } else {
            Error::ReadFailed(id)
        })
    }
}
fn signal(event: &OwnedHandle) -> bool {
    // SAFETY: The controller and worker share this private event by Arc.
    unsafe { SetEvent(event.as_raw_handle()) != 0 }
}

impl Watch {
    fn retire(&mut self, notify: impl FnOnce(&OwnedHandle) -> bool) {
        let Some(task) = self.task.take() else { return };
        self.signals.cancelled.store(true, Ordering::Release);
        self.signals.take();
        if !notify(&self.signals.stop) {
            // The retry slot is empty and this generation is already
            // revoked. One alternate wake cannot initiate a new read.
            signal(&self.signals.wake);
        }
        // SAFETY: Wait on the worker itself, including cleanup and TLS
        // destruction. Only join after the OS confirms thread exit.
        if unsafe { WaitForSingleObject(task.as_raw_handle(), JOIN_MS) } == WAIT_OBJECT_0 {
            let _ = task.join();
        }
        // A slow provider can still return and unwind on its own thread.
        // It holds a bounded permit but no future admission authority.
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.retire(signal);
    }
}

#[cfg(test)]
mod tests;
