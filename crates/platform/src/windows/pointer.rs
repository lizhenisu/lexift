//! A short-lived input source for an explicitly enabled selection assistant
//! or a live floating window. No keyboard hooks, input suppression or logs.
//! The hook only copies scalar data. Window lookup is on another thread.
use async_channel::{Sender, bounded};
use std::{
    cell::RefCell,
    io::{Error, ErrorKind, Result},
    ptr::null_mut,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        WindowsAndMessaging::*,
    },
};

/// Each consumer receives only the transitions it uses.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Interest {
    Selection,
    Dismiss,
    Toolbar,
}
#[derive(Clone, Copy)]
pub(crate) enum Transition {
    Press { point: (i32, i32), time: u32 },
    Release { point: (i32, i32) },
    Foreground(isize),
    Motion,
    Reset,
}

struct Packet {
    event: Transition,
    index: u64,
    sent: Instant,
}
struct Sink {
    interest: Interest,
    send: Sender<Packet>,
    index: u64,
}
thread_local! {
    static SINK:RefCell<Option<Sink>>=const{RefCell::new(None)};
    static WATCHES:RefCell<std::collections::BTreeMap<usize,std::sync::Weak<Control>>>=const{RefCell::new(std::collections::BTreeMap::new())};
}

pub(super) fn window_closed(hwnd: HWND) {
    let _ = WATCHES.try_with(|watches| {
        let old = watches.borrow_mut().remove(&(hwnd as usize));
        if let Some(control) = old.and_then(|w| w.upgrade()) {
            control.stop();
        }
    });
}

fn publish(event: Transition, interest: Option<Interest>) {
    let _ = SINK.try_with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else {
            return;
        };
        let Some(sink) = slot.as_mut() else {
            return;
        };
        if interest.is_some_and(|wanted| {
            sink.interest != wanted
                && !(wanted == Interest::Dismiss && sink.interest == Interest::Toolbar)
        }) {
            return;
        }
        // A pending movement samples the current cursor at dispatch time.
        // Never evict button transitions or collect cursor trajectories.
        if matches!(event, Transition::Motion) && !sink.send.is_empty() {
            return;
        }
        sink.index = sink.index.wrapping_add(1);
        let _ = sink.send.force_send(Packet {
            event,
            index: sink.index,
            sent: Instant::now(),
        });
    });
}

unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && l != 0 {
        #[cfg(feature = "native-tests")]
        if let Some(marker) = super::fixture::marker() {
            // SAFETY: The OS provides a valid hook structure during HC_ACTION.
            let data = unsafe { &*(l as *const MSLLHOOKSTRUCT) };
            if data.flags & LLMHF_INJECTED == 0 || data.dwExtraInfo != marker {
                // SAFETY: Never process or suppress physical input.
                return unsafe { CallNextHookEx(null_mut(), code, w, l) };
            }
        }
        let message = w as u32;
        if message == WM_MOUSEMOVE {
            publish(Transition::Motion, Some(Interest::Toolbar));
        } else if matches!(
            message,
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
        ) {
            // SAFETY: Windows provides a valid MSLLHOOKSTRUCT for HC_ACTION
            // during this call. Never retain the pointer or perform UIA work.
            let data = unsafe { &*(l as *const MSLLHOOKSTRUCT) };
            let point = (data.pt.x, data.pt.y);
            match message {
                WM_LBUTTONUP => publish(Transition::Release { point }, Some(Interest::Selection)),
                WM_LBUTTONDOWN => publish(
                    Transition::Press {
                        point,
                        time: data.time,
                    },
                    None,
                ),
                _ => publish(
                    Transition::Press {
                        point,
                        time: data.time,
                    },
                    Some(Interest::Dismiss),
                ),
            }
        }
    }
    // SAFETY: Always chain the unchanged OS event.
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}

unsafe extern "system" fn foreground(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND && !hwnd.is_null() {
        #[cfg(feature = "native-tests")]
        if super::fixture::marker().is_some() {
            let mut owner = 0;
            // SAFETY: Check identity only, never the contents of other windows.
            unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
            if owner != std::process::id() && !super::fixture::permits(owner, true) {
                return;
            }
        }
        publish(
            Transition::Foreground(hwnd as isize),
            Some(Interest::Dismiss),
        );
    }
}

struct Hooks {
    mouse: HHOOK,
    focus: HWINEVENTHOOK,
}
impl Hooks {
    fn install(interest: Interest) -> Result<Self> {
        // SAFETY: Low-level mouse and out-of-context foreground callbacks
        // run on this dedicated thread, never inside another application.
        unsafe {
            let module = GetModuleHandleW(null_mut());
            if module.is_null() {
                return Err(Error::last_os_error());
            }
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0);
            if mouse.is_null() {
                return Err(Error::last_os_error());
            }
            let mut hooks = Self {
                mouse,
                focus: null_mut(),
            };
            if interest != Interest::Selection {
                hooks.focus = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    null_mut(),
                    Some(foreground),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );
                if hooks.focus.is_null() {
                    return Err(Error::last_os_error());
                }
            }
            Ok(hooks)
        }
    }
}
impl Drop for Hooks {
    fn drop(&mut self) {
        // SAFETY: These hook handles are local to the installing thread.
        unsafe {
            if !self.focus.is_null() {
                UnhookWinEvent(self.focus);
            }
            UnhookWindowsHookEx(self.mouse);
        }
    }
}

struct Control {
    stopped: AtomicBool,
    thread: Mutex<Option<u32>>,
}
impl Control {
    fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        let id = self.thread.lock().unwrap();
        if let Some(id) = *id {
            // SAFETY: The ID is cleared under the same mutex before exit.
            // A saturated queue also guarantees a stop check on wake.
            unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
        }
    }
}

pub(crate) struct Listener {
    control: Arc<Control>,
    hook: Option<JoinHandle<()>>,
    resolver: Option<JoinHandle<()>>,
}
impl Listener {
    pub(super) fn tie_to(&self, hwnd: HWND) {
        window_closed(hwnd);
        WATCHES.with(|watches| {
            watches
                .borrow_mut()
                .insert(hwnd as usize, Arc::downgrade(&self.control))
        });
    }
    pub(crate) fn start(
        interest: Interest,
        mut resolve: impl FnMut(Transition) -> bool + Send + 'static,
    ) -> Result<Self> {
        let (send, recv) = bounded::<Packet>(32);
        let (init, ready) = mpsc::sync_channel(1);
        let control = Arc::new(Control {
            stopped: AtomicBool::new(false),
            thread: Mutex::new(None),
        });
        let state = control.clone();
        let hook = thread::Builder::new()
            .name("lexift-pointer".into())
            .spawn(move || {
                let mut msg = MSG::default();
                // SAFETY: Establish the message queue before publishing the ID.
                let id = unsafe {
                    PeekMessageW(&mut msg, null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
                    GetCurrentThreadId()
                };
                SINK.with(|slot| {
                    slot.replace(Some(Sink {
                        interest,
                        send,
                        index: 0,
                    }))
                });
                let hooks = match Hooks::install(interest) {
                    Ok(value) => value,
                    Err(error) => {
                        let _ = init.send(Err(error));
                        return;
                    }
                };
                *state.thread.lock().unwrap() = Some(id);
                if init.send(Ok(())).is_ok() {
                    // SAFETY: Blocking pump, including the low-level hook callbacks.
                    unsafe {
                        while !state.stopped.load(Ordering::Acquire)
                            && GetMessageW(&mut msg, null_mut(), 0, 0) > 0
                        {
                            DispatchMessageW(&msg);
                        }
                    }
                }
                drop(hooks);
                *state.thread.lock().unwrap() = None;
                SINK.with(|slot| slot.take());
            })?;
        let mut listener = Self {
            control: control.clone(),
            hook: Some(hook),
            resolver: None,
        };
        ready.recv().map_err(|_| ErrorKind::BrokenPipe)??;
        listener.resolver = Some(
            thread::Builder::new()
                .name("lexift-pointer-target".into())
                .spawn(move || {
                    let mut previous = 0u64;
                    while let Ok(packet) = recv.recv_blocking() {
                        if control.stopped.load(Ordering::Acquire) {
                            break;
                        }
                        // A dropped or stale transition cannot seed a phantom gesture.
                        if previous.wrapping_add(1) != packet.index && !resolve(Transition::Reset) {
                            break;
                        }
                        previous = packet.index;
                        let next = if packet.sent.elapsed() > Duration::from_millis(500) {
                            Transition::Reset
                        } else {
                            packet.event
                        };
                        if !resolve(next) {
                            break;
                        }
                    }
                    control.stop();
                })?,
        );
        Ok(listener)
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        self.control.stop();
        if let Some(h) = self.hook.take() {
            let _ = h.join();
        }
        if let Some(h) = self.resolver.take() {
            let _ = h.join();
        }
    }
}

pub(crate) fn window_at(point: (i32, i32)) -> HWND {
    // SAFETY: Scalar physical coordinates, no input or activation.
    unsafe {
        WindowFromPoint(POINT {
            x: point.0,
            y: point.1,
        })
    }
}
