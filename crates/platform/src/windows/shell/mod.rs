//! A single owner thread serializes the global registrations and Explorer UI.
//! Native callbacks send only scalar messages. No Rust pointer crosses Win32.
mod host;
mod hotkey;
mod icon;
#[cfg(all(test, feature = "native-tests"))]
mod tests;
mod tray;

use std::{
    io::{Error, ErrorKind, Result},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};

use async_channel::{Receiver, Sender, TrySendError, bounded};
use windows_sys::Win32::{
    Foundation::{ERROR_NOT_ENOUGH_QUOTA, ERROR_NOT_READY, HWND},
    System::Threading::GetCurrentProcessId,
    UI::WindowsAndMessaging::*,
};

use crate::{
    Foreground, Invocation, ShellEvent, ShellStatus, TrayIcon, TrayLabels, TrayMenuRequest,
};
use host::Host;
use hotkey::Hotkeys;
pub use hotkey::Shortcut;
use tray::Tray;

const WAKE: u32 = WM_APP + 1;
const STOP: u32 = WM_APP + 2;
const TRAY_MESSAGE: u32 = WM_APP + 3;
const TRAY_ACTION: u32 = WM_APP + 4;
const RESTORE: u32 = WM_APP + 5;
const UNDECIDED: u8 = 0;
const COMMIT: u8 = 1;
const ROLLBACK: u8 = 2;
type Reply = Sender<Result<ShellStatus>>;

enum Command {
    Retry,
    Labels(TrayLabels),
    MenuFocus(TrayMenuRequest, Foreground),
    Fallback(TrayMenuRequest),
    Begin {
        shortcut: Shortcut,
        decision: Arc<AtomicU8>,
        finished: Reply,
    },
}

/// Async UI-side handle. Clones share one blocking native event loop and one
/// bounded stream. The last clone stops and joins the owner thread.
#[derive(Clone)]
pub struct NativeShell(Arc<Controller>);

struct Controller {
    shared: Arc<Shared>,
    requests: Sender<(Command, Reply)>,
    events: Receiver<ShellEvent>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

struct Shared {
    // Guard against posting to a recycled HWND after teardown.
    host: Mutex<Option<isize>>,
    status: Mutex<ShellStatus>,
    stopping: AtomicBool,
    menu: AtomicU64,
}

impl Shared {
    fn signal(&self, message: u32) -> Result<()> {
        let slot = self.host.lock().unwrap();
        let hwnd = slot.ok_or(ErrorKind::BrokenPipe)? as HWND;
        // SAFETY: The pump clears the slot before destroying this HWND. No
        // pointers are sent. Even a saturated queue already wakes GetMessage.
        if unsafe { PostMessageW(hwnd, message, 0, 0) } == 0 {
            let error = Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_NOT_ENOUGH_QUOTA as i32) {
                return Err(error);
            }
        }
        Ok(())
    }
}

impl NativeShell {
    /// Start before the UI event loop. Individual registration failures are
    /// reported by status() so a working entry can recover the other one.
    pub fn start(shortcut: Shortcut, labels: TrayLabels, icon: TrayIcon) -> Result<Self> {
        Self::launch(shortcut, labels, icon, false)
    }

    #[cfg(feature = "native-tests")]
    pub fn start_for_test(
        shortcut: Shortcut,
        labels: TrayLabels,
        icon: TrayIcon,
        fail_tray_until_retry: bool,
    ) -> Result<Self> {
        Self::launch(shortcut, labels, icon, fail_tray_until_retry)
    }

    fn launch(
        shortcut: Shortcut,
        labels: TrayLabels,
        icon: TrayIcon,
        fail_tray: bool,
    ) -> Result<Self> {
        let (send, requests) = bounded(16);
        let (events, receive) = bounded(32);
        let (started, ready) = mpsc::sync_channel(1);
        let shared = Arc::new(Shared {
            host: Mutex::new(None),
            status: Mutex::new(ShellStatus {
                tray: Some(ERROR_NOT_READY),
                hotkey: Some(ERROR_NOT_READY),
            }),
            stopping: AtomicBool::new(false),
            menu: AtomicU64::new(0),
        });
        let state = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("lexift-shell".into())
            .spawn(move || {
                let host = match Host::create() {
                    Ok(host) => host,
                    Err(error) => {
                        let _ = started.send(Err(error));
                        return;
                    }
                };
                let hwnd = host.hwnd();
                let mut pump = Pump {
                    hwnd,
                    shared: &state,
                    tray: Tray::new(hwnd, icon, labels),
                    keys: Hotkeys::new(hwnd, shortcut),
                    events,
                    requests,
                    fail_tray,
                };
                pump.initialize();
                *state.host.lock().unwrap() = Some(hwnd as isize);
                if started.send(Ok(())).is_ok() {
                    pump.run();
                }
                *state.host.lock().unwrap() = None;
                // The registrations and icon are dropped before the HWND.
            })?;
        if let Err(error) = ready
            .recv()
            .unwrap_or_else(|_| Err(ErrorKind::BrokenPipe.into()))
        {
            let _ = worker.join();
            return Err(error);
        }
        Ok(Self(Arc::new(Controller {
            shared,
            requests: send,
            events: receive,
            worker: Mutex::new(Some(worker)),
        })))
    }

    pub fn status(&self) -> ShellStatus {
        *self.0.shared.status.lock().unwrap()
    }

    /// Consume once in the application dispatcher. Clones compete for events.
    pub fn events(&self) -> Receiver<ShellEvent> {
        self.0.events.clone()
    }

    pub async fn retry(&self) -> Result<ShellStatus> {
        self.request(Command::Retry).await
    }

    pub fn menu_is_current(&self, request: TrayMenuRequest) -> bool {
        request.ticket != 0
            && request.ticket == self.0.shared.menu.load(Ordering::Acquire)
            && !self.0.shared.stopping.load(Ordering::Acquire)
    }
    pub async fn return_menu_focus(
        &self,
        request: TrayMenuRequest,
        owner: Foreground,
    ) -> Result<()> {
        self.request(Command::MenuFocus(request, owner))
            .await
            .map(|_| ())
    }
    pub async fn fallback_menu(&self, request: TrayMenuRequest) -> Result<()> {
        self.request(Command::Fallback(request)).await.map(|_| ())
    }
    pub async fn set_labels(&self, labels: TrayLabels) -> Result<ShellStatus> {
        self.request(Command::Labels(labels)).await
    }

    /// Reserve a replacement before persisting it. Await commit only after a
    /// successful write. If this future is dropped, the reservation rolls back.
    pub async fn begin_rebind(&self, shortcut: Shortcut) -> Result<PendingHotkey> {
        let (finished, completion) = bounded(1);
        let pending = PendingHotkey {
            shell: self.clone(),
            decision: Arc::new(AtomicU8::new(UNDECIDED)),
            completion,
        };
        self.request(Command::Begin {
            shortcut,
            decision: Arc::clone(&pending.decision),
            finished,
        })
        .await?;
        Ok(pending)
    }

    async fn request(&self, command: Command) -> Result<ShellStatus> {
        let (reply, result) = bounded(1);
        self.0
            .requests
            .try_send((command, reply))
            .map_err(|e| match e {
                TrySendError::Full(_) => ErrorKind::WouldBlock,
                TrySendError::Closed(_) => ErrorKind::BrokenPipe,
            })?;
        self.0.shared.signal(WAKE)?;
        result.recv().await.map_err(|_| ErrorKind::BrokenPipe)?
    }

    /// Explicitly retire all native resources, including any open tray menu.
    pub fn shutdown(&self) {
        self.0.shutdown();
    }
}

impl Controller {
    fn shutdown(&self) {
        let mut thread = self.worker.lock().unwrap();
        if let Some(worker) = thread.take() {
            self.requests.close();
            self.shared.stopping.store(true, Ordering::Release);
            let _ = self.shared.signal(STOP);
            let _ = worker.join();
            while self.events.try_recv().is_ok() {}
        }
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// A single outstanding rebind. Resolution does not need a slot in the command
/// queue, so even cancellation during saturation cannot orphan a registration.
#[must_use = "commit after persistence or drop to roll back"]
pub struct PendingHotkey {
    shell: NativeShell,
    decision: Arc<AtomicU8>,
    completion: Receiver<Result<ShellStatus>>,
}

impl PendingHotkey {
    pub async fn commit(self) -> Result<ShellStatus> {
        self.finish(COMMIT).await
    }
    pub async fn rollback(self) -> Result<ShellStatus> {
        self.finish(ROLLBACK).await
    }

    async fn finish(self, decision: u8) -> Result<ShellStatus> {
        self.decision.store(decision, Ordering::Release);
        self.shell.0.shared.signal(WAKE)?;
        self.completion
            .recv()
            .await
            .map_err(|_| ErrorKind::BrokenPipe)?
    }
}

impl Drop for PendingHotkey {
    fn drop(&mut self) {
        if self
            .decision
            .compare_exchange(UNDECIDED, ROLLBACK, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let _ = self.shell.0.shared.signal(WAKE);
        }
    }
}

struct Pump<'a> {
    hwnd: HWND,
    shared: &'a Shared,
    tray: Tray,
    keys: Hotkeys,
    events: Sender<ShellEvent>,
    requests: Receiver<(Command, Reply)>,
    fail_tray: bool,
}

fn error_code(result: Result<()>) -> Option<u32> {
    result.err().map(|e| {
        e.raw_os_error()
            .filter(|code| *code != 0)
            .map_or(ERROR_NOT_READY, |code| code as u32)
    })
}

impl Pump<'_> {
    fn initialize(&mut self) {
        let tray = if self.fail_tray {
            Some(ERROR_NOT_READY)
        } else {
            error_code(self.tray.install())
        };
        let hotkey = error_code(self.keys.retry());
        *self.shared.status.lock().unwrap() = ShellStatus { tray, hotkey };
    }

    fn run(&mut self) {
        let mut message = MSG::default();
        loop {
            // SAFETY: The pump owns this message queue. GetMessage blocks
            // until input, a control wake, an Explorer event, or shutdown.
            let result = unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) };
            if result <= 0 || self.shared.stopping.load(Ordering::Acquire) {
                break;
            }
            if message.hwnd != self.hwnd {
                // SAFETY: Preserve messages of other windows created for system services.
                unsafe {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                continue;
            }
            let event = match message.message {
                WAKE => None,
                WM_HOTKEY if self.keys.accepts(message.wParam, message.lParam) => {
                    Some(ShellEvent::TogglePanel(Invocation::capture()))
                }
                TRAY_ACTION => self.tray.invoke(message.wParam, message.lParam),
                RESTORE if !self.fail_tray => {
                    let tray = error_code(self.tray.install());
                    self.shared.status.lock().unwrap().tray = tray;
                    Some(ShellEvent::StatusChanged(
                        *self.shared.status.lock().unwrap(),
                    ))
                }
                _ => {
                    // SAFETY: Dispatch the exact message returned by User32.
                    unsafe {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                    None
                }
            };
            if self.shared.stopping.load(Ordering::Acquire) {
                break;
            }
            if let Some(event) = event {
                let ticket = if let ShellEvent::TrayMenu(request) = event {
                    request.ticket
                } else {
                    0
                };
                self.shared.menu.store(ticket, Ordering::Release);
                if !matches!(event, ShellEvent::StatusChanged(_)) {
                    // SAFETY: Only the process that received the shell or
                    // hotkey action is allowed to activate its UI thread.
                    unsafe { AllowSetForegroundWindow(GetCurrentProcessId()) };
                }
                let _ = self.events.force_send(event);
            }
            self.settle();
            for _ in 0..16 {
                let Ok((command, reply)) = self.requests.try_recv() else {
                    break;
                };
                self.settle();
                let response = self.execute(command);
                let _ = reply.try_send(response);
                self.settle();
            }
        }
        // A sender can outlive the receiver through a UI clone. Drop queued
        // replies explicitly so no in-flight future hangs after shutdown.
        self.requests.close();
        while self.requests.try_recv().is_ok() {}
    }

    fn settle(&mut self) {
        if let Some((reply, committed)) = self.keys.settle() {
            let mut status = self.shared.status.lock().unwrap();
            if committed {
                status.hotkey = None;
            }
            let updated = *status;
            drop(status);
            let _ = reply.try_send(Ok(updated));
        }
    }

    fn execute(&mut self, command: Command) -> Result<ShellStatus> {
        let mut status = *self.shared.status.lock().unwrap();
        match command {
            Command::Retry => {
                self.fail_tray = false;
                if status.tray.is_some() {
                    status.tray = error_code(self.tray.install());
                }
                if status.hotkey.is_some() {
                    status.hotkey = error_code(self.keys.retry());
                }
            }
            Command::Labels(labels) => {
                if self.fail_tray {
                    self.tray.replace_labels(labels);
                } else {
                    status.tray = error_code(self.tray.set_labels(labels));
                }
            }
            Command::MenuFocus(request, owner) => {
                if self
                    .shared
                    .menu
                    .compare_exchange(request.ticket, 0, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                    && Foreground::capture() == Some(owner)
                {
                    self.tray.return_focus();
                }
            }
            Command::Fallback(request) => {
                if self
                    .shared
                    .menu
                    .compare_exchange(request.ticket, 0, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                    && Foreground::capture() == request.invocation.source()
                    && let Some(action) = self.tray.native_menu(request)
                {
                    // SAFETY: Only the process selected through this menu may activate a window.
                    unsafe { AllowSetForegroundWindow(GetCurrentProcessId()) };
                    let _ = self.events.force_send(action);
                }
            }
            Command::Begin {
                shortcut,
                decision,
                finished,
            } => self.keys.begin(shortcut, decision, finished)?,
        }
        *self.shared.status.lock().unwrap() = status;
        Ok(status)
    }
}
