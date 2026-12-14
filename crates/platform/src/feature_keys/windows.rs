use super::{FeatureHotkeyEvent, FeatureKey};
use crate::{Invocation, Shortcut};
use async_channel::{Receiver, Sender, TrySendError, bounded};
use std::{
    collections::BTreeMap,
    io::{self, ErrorKind, Result},
    ptr::null_mut,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, ERROR_NOT_ENOUGH_QUOTA},
    System::Threading::{GetCurrentProcessId, GetCurrentThreadId},
    UI::{
        Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey},
        WindowsAndMessaging::*,
    },
};

#[cfg(test)]
mod tests;

const WAKE: u32 = WM_APP + 42;
const HOLD: u8 = 0;
const COMMIT: u8 = 1;
const CANCEL: u8 = 2;
const CAPACITY: usize = 16;
type Reply = Sender<Result<()>>;

struct Change {
    key: FeatureKey,
    next: Option<Shortcut>,
    decision: Arc<AtomicU8>,
    done: Reply,
}
struct Worker {
    thread: Mutex<Option<u32>>,
    stop: AtomicBool,
    active: Mutex<BTreeMap<FeatureKey, Shortcut>>,
}
impl Worker {
    fn wake(&self) -> Result<()> {
        let thread = self.thread.lock().unwrap();
        let id = thread.ok_or(ErrorKind::BrokenPipe)?;
        // SAFETY: Only this worker owns this thread queue. The thread ID
        // remains guarded through PostThreadMessageW. No pointers are sent.
        if unsafe { PostThreadMessageW(id, WAKE, 0, 0) } == 0 {
            let error = io::Error::last_os_error();
            // A full queue already guarantees an iteration of the pump.
            if error.raw_os_error() != Some(ERROR_NOT_ENOUGH_QUOTA as i32) {
                return Err(error);
            }
        }
        Ok(())
    }
}

struct Controller {
    worker: Arc<Worker>,
    commands: Sender<(Change, Reply)>,
    events: Receiver<FeatureHotkeyEvent>,
    handle: Mutex<Option<JoinHandle<()>>>,
}
impl Controller {
    fn stop(&self) {
        let mut slot = self.handle.lock().unwrap();
        if let Some(handle) = slot.take() {
            self.commands.close();
            self.worker.stop.store(true, Ordering::Release);
            let _ = self.worker.wake();
            let _ = handle.join();
            while self.events.try_recv().is_ok() {}
        }
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.stop()
    }
}

/// One native registration thread per application, independent of the tray.
/// Start with no bindings. An individual conflict never stops other features.
#[derive(Clone)]
pub struct FeatureHotkeys(Arc<Controller>);
impl FeatureHotkeys {
    pub fn start() -> Result<Self> {
        let (commands, receiver) = bounded(CAPACITY);
        let (sender, events) = bounded(32);
        let (init, ready) = mpsc::sync_channel(1);
        let worker = Arc::new(Worker {
            thread: Mutex::new(None),
            stop: AtomicBool::new(false),
            active: Mutex::new(BTreeMap::new()),
        });
        let shared = worker.clone();
        let handle = thread::Builder::new()
            .name("lexift-features".into())
            .spawn(move || {
                let mut message = MSG::default();
                // SAFETY: Create this thread's own queue before exposing its ID.
                let id = unsafe {
                    PeekMessageW(&mut message, null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
                    GetCurrentThreadId()
                };
                *shared.thread.lock().unwrap() = Some(id);
                if init.send(()).is_ok() {
                    run(&shared, receiver, sender);
                }
                shared.active.lock().unwrap().clear();
                *shared.thread.lock().unwrap() = None;
            })?;
        if ready.recv().is_err() {
            let _ = handle.join();
            return Err(ErrorKind::BrokenPipe.into());
        }
        Ok(Self(Arc::new(Controller {
            worker,
            commands,
            events,
            handle: Mutex::new(Some(handle)),
        })))
    }

    pub fn events(&self) -> Receiver<FeatureHotkeyEvent> {
        self.0.events.clone()
    }

    /// A snapshot of actual registrations only. No draft or failed intent.
    pub fn active(&self, key: FeatureKey) -> Option<Shortcut> {
        self.0.worker.active.lock().unwrap().get(&key).copied()
    }

    pub async fn bind(&self, key: FeatureKey, shortcut: Shortcut) -> Result<()> {
        self.begin_rebind(key, Some(shortcut)).await?.commit().await
    }

    pub async fn unbind(&self, key: FeatureKey) -> Result<()> {
        self.begin_rebind(key, None).await?.commit().await
    }

    /// Reserve before changing the configuration. A registration conflict
    /// retains its native OS code (1409). Dropping the future or reservation
    /// rolls back without requiring another free queue slot.
    pub async fn begin_rebind(
        &self,
        key: FeatureKey,
        next: Option<Shortcut>,
    ) -> Result<PendingFeatureHotkey> {
        let (done, completion) = bounded(1);
        let (reply, ready) = bounded(1);
        let pending = PendingFeatureHotkey {
            manager: self.clone(),
            decision: Arc::new(AtomicU8::new(HOLD)),
            completion,
        };
        let command = Change {
            key,
            next,
            decision: pending.decision.clone(),
            done,
        };
        self.0
            .commands
            .try_send((command, reply))
            .map_err(|e| match e {
                TrySendError::Closed(_) => ErrorKind::BrokenPipe,
                TrySendError::Full(_) => ErrorKind::WouldBlock,
            })?;
        self.0.worker.wake()?;
        ready.recv().await.map_err(|_| ErrorKind::BrokenPipe)??;
        Ok(pending)
    }

    pub fn shutdown(&self) {
        self.0.stop()
    }
}

#[must_use = "commit after persistence or drop to roll back"]
pub struct PendingFeatureHotkey {
    manager: FeatureHotkeys,
    decision: Arc<AtomicU8>,
    completion: Receiver<Result<()>>,
}
impl PendingFeatureHotkey {
    pub async fn commit(self) -> Result<()> {
        self.finish(COMMIT).await
    }
    pub async fn rollback(self) -> Result<()> {
        self.finish(CANCEL).await
    }
    async fn finish(self, decision: u8) -> Result<()> {
        self.decision.store(decision, Ordering::Release);
        self.manager.0.worker.wake()?;
        self.completion
            .recv()
            .await
            .map_err(|_| ErrorKind::BrokenPipe)?
    }
}
impl Drop for PendingFeatureHotkey {
    fn drop(&mut self) {
        if self
            .decision
            .compare_exchange(HOLD, CANCEL, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let _ = self.manager.0.worker.wake();
        }
    }
}

struct Native(i32);
impl Drop for Native {
    fn drop(&mut self) {
        // SAFETY: All guards remain in the registering worker's stack.
        unsafe { UnregisterHotKey(null_mut(), self.0) };
    }
}
fn register(id: i32, chord: Shortcut) -> Result<Native> {
    let (modifier, key) = chord.parts();
    // SAFETY: A null owner associates WM_HOTKEY with the calling thread.
    if unsafe { RegisterHotKey(null_mut(), id, modifier | MOD_NOREPEAT, key) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(Native(id))
    }
}

struct Registration<T> {
    id: i32,
    chord: Shortcut,
    _lease: T,
}
struct Reserved<T> {
    change: Change,
    lease: Option<Registration<T>>,
}
struct Registry<T> {
    last_id: i32,
    active: BTreeMap<FeatureKey, Registration<T>>,
    pending: BTreeMap<FeatureKey, Reserved<T>>,
}
impl<T> Registry<T> {
    fn new() -> Self {
        Self {
            last_id: 0,
            active: BTreeMap::new(),
            pending: BTreeMap::new(),
        }
    }

    fn reserve(
        &mut self,
        change: Change,
        acquire: impl FnOnce(i32, Shortcut) -> Result<T>,
    ) -> Result<()> {
        if change.decision.load(Ordering::Acquire) != HOLD {
            return Err(ErrorKind::Interrupted.into());
        }
        if self.pending.contains_key(&change.key) {
            return Err(ErrorKind::WouldBlock.into());
        }
        let mut lease = None;
        if let Some(next) = change.next {
            if next.parts().0 == 0 {
                return Err(ErrorKind::InvalidInput.into());
            }
            let unchanged = self
                .active
                .get(&change.key)
                .is_some_and(|item| item.chord == next);
            if !unchanged {
                let used = || {
                    self.active
                        .values()
                        .chain(self.pending.values().filter_map(|r| r.lease.as_ref()))
                };
                if used().any(|r| r.chord == next) {
                    return Err(io::Error::from_raw_os_error(
                        ERROR_HOTKEY_ALREADY_REGISTERED as i32,
                    ));
                }
                // At most two IDs per finite feature can be live. Reused IDs
                // must also match the original modifiers and key to dispatch.
                loop {
                    self.last_id = self.last_id % 0xbfff + 1;
                    if !used().any(|r| r.id == self.last_id) {
                        break;
                    }
                }
                lease = Some(Registration {
                    id: self.last_id,
                    chord: next,
                    _lease: acquire(self.last_id, next)?,
                });
            }
        }
        self.pending.insert(change.key, Reserved { change, lease });
        Ok(())
    }

    fn settle(&mut self, shared: &Worker) {
        self.pending.retain(|key, staged| {
            match staged.change.decision.load(Ordering::Acquire) {
                HOLD => return true,
                COMMIT => {
                    let mut published = shared.active.lock().unwrap();
                    if let Some(lease) = staged.lease.take() {
                        published.insert(*key, lease.chord);
                        self.active.insert(*key, lease);
                    } else if staged.change.next.is_none() {
                        published.remove(key);
                        self.active.remove(key);
                    }
                }
                _ => drop(staged.lease.take()),
            }
            let _ = staged.change.done.try_send(Ok(()));
            false
        });
    }

    fn dispatched(&self, id: usize, chord: isize) -> Option<FeatureKey> {
        self.active.iter().find_map(|(key, item)| {
            let (modifier, virtual_key) = item.chord.parts();
            (item.id as usize == id
                && (chord as u32 & 0xffff) == modifier
                && (chord as u32 >> 16) == virtual_key)
                .then_some(*key)
        })
    }
}

fn run(shared: &Worker, commands: Receiver<(Change, Reply)>, events: Sender<FeatureHotkeyEvent>) {
    let mut registrations = Registry::new();
    let mut message = MSG::default();
    // SAFETY: One blocking pump for this thread. It has no UI or COM work.
    while unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } > 0 {
        if shared.stop.load(Ordering::Acquire) {
            break;
        }
        registrations.settle(shared);
        if message.hwnd.is_null()
            && message.message == WM_HOTKEY
            && let Some(key) = registrations.dispatched(message.wParam, message.lParam)
        {
            let invocation = Invocation::capture();
            #[cfg(feature = "native-tests")]
            let permitted = invocation.source().is_some_and(|source| {
                let pid = source.identity().1;
                pid == std::process::id() || crate::native::fixture::permits(pid, true)
            });
            #[cfg(not(feature = "native-tests"))]
            let permitted = true;
            // SAFETY: Authorize only our own process for explicit actions.
            // No focus change is requested here.
            if permitted {
                unsafe { AllowSetForegroundWindow(GetCurrentProcessId()) };
                let _ = events.force_send(FeatureHotkeyEvent { key, invocation });
            }
        } else if !message.hwnd.is_null() {
            // SAFETY: Forward other messages from the same worker queue.
            unsafe { DispatchMessageW(&message) };
        }
        for _ in 0..CAPACITY {
            let Ok((change, reply)) = commands.try_recv() else {
                break;
            };
            registrations.settle(shared);
            let _ = reply.try_send(registrations.reserve(change, register));
        }
        registrations.settle(shared);
    }
    commands.close();
    while commands.try_recv().is_ok() {}
}
