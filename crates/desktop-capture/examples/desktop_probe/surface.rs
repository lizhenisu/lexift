//! Dedicated, opaque source windows, one per monitor. No ambient hooks.
use super::{ACTIVATE_OTHER, Check, DOCUMENT, HORIZONTAL, VERTICAL, document, require};
use lexift_platform::Monitor;
use std::{
    io::{self, BufRead, Read, Write},
    ptr::{null, null_mut},
    sync::atomic::{AtomicI32, AtomicIsize, Ordering},
    thread,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::{Dwm::DwmFlush, Gdi::*},
        System::Threading::GetCurrentThreadId,
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const COMMAND: u32 = WM_APP + 204;
static ROOTS: [AtomicIsize; 2] = [AtomicIsize::new(0), AtomicIsize::new(0)];
static V: AtomicI32 = AtomicI32::new(0);
static H: AtomicI32 = AtomicI32::new(0);

unsafe extern "system" fn handle(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    slot: usize,
) -> LRESULT {
    // SAFETY: This application handles only its dedicated synthetic controls.
    // The test commands cannot identify an arbitrary external target.
    unsafe {
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut paint);
                let mut r = RECT::default();
                GetClientRect(hwnd, &mut r);
                let brush = CreateSolidBrush(if slot == 0 { 0x005f4829 } else { 0x006e4155 });
                if !brush.is_null() {
                    FillRect(dc, &r, brush);
                    DeleteObject(brush);
                }
                document::paint(dc, slot);
                EndPaint(hwnd, &paint);
                return 0;
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let n = (wp >> 16) as i16 as i32;
                let count = if msg == WM_MOUSEWHEEL { &V } else { &H };
                count.fetch_add(n, Ordering::AcqRel);
                document::wheel(hwnd, slot, msg == WM_MOUSEHWHEEL, n);
                return 0;
            }
            DOCUMENT => return document::set(hwnd, slot, wp) as isize,
            VERTICAL => return V.load(Ordering::Acquire) as isize,
            HORIZONTAL => return H.load(Ordering::Acquire) as isize,
            ACTIVATE_OTHER => {
                let other = ROOTS[1 - slot].load(Ordering::Acquire) as HWND;
                if !other.is_null() && GetForegroundWindow() == hwnd {
                    return SetForegroundWindow(other) as isize;
                }
                return 0;
            }
            WM_CLOSE => {
                PostQuitMessage(0);
                return 0;
            }
            WM_NCDESTROY => {
                ROOTS[slot].store(0, Ordering::Release);
                RemoveWindowSubclass(hwnd, Some(handle), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

struct Surface {
    window: HWND,
    dpi: u32,
}
impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: Window and controls belong to this single UI thread.
        unsafe { DestroyWindow(self.window) };
    }
}
impl Surface {
    fn show(index: usize, monitor: Monitor) -> Check<Self> {
        let r = monitor.bounds();
        let dpi = monitor.dpi();
        // SAFETY: Create only synthetic built-in window classes and children.
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Lexift Next fixture"),
                WS_POPUP | WS_CLIPCHILDREN | 0x100,
                r.x(),
                r.y(),
                r.width(),
                r.height(),
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            require(!window.is_null(), "surface")?;
            let surface = Self { window, dpi };
            ROOTS[index].store(window as isize, Ordering::Release);
            require(
                SetWindowSubclass(window, Some(handle), 1, index) != 0,
                "dispatch",
            )?;
            let panel = CreateWindowExW(
                0,
                w!("STATIC"),
                w!("Test group"),
                WS_CHILD | WS_VISIBLE | WS_BORDER | 0x100,
                44,
                52,
                500,
                250,
                window,
                101usize as _,
                null_mut(),
                null(),
            );
            require(!panel.is_null(), "panel")?;
            let button = CreateWindowExW(
                0,
                w!("BUTTON"),
                w!("Test action"),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                48,
                54,
                280,
                90,
                panel,
                102usize as _,
                null_mut(),
                null(),
            );
            require(!button.is_null(), "button")?;
            require(
                SetWindowPos(
                    window,
                    HWND_TOPMOST,
                    r.x(),
                    r.y(),
                    r.width(),
                    r.height(),
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ) != 0,
                "full-screen",
            )?;
            InvalidateRect(window, null(), 0);
            UpdateWindow(window);
            Ok(surface)
        }
    }
}

fn answer(line: &str) -> Check<()> {
    writeln!(io::stdout().lock(), "{line}").map_err(|_| "pipe")
}

fn instruction(line: &str) -> Option<(usize, isize)> {
    let mut pieces = line.split_whitespace();
    let cmd = pieces.next()?;
    let dpi = match pieces.next()? {
        "96" => 96,
        "120" => 120,
        _ => return None,
    };
    let value = match cmd {
        "activate" => 0,
        "document" => {
            let data = pieces.next()?.parse::<isize>().ok()?;
            if data != 0 && (!(1..=4).contains(&(data / 10000)) || data % 10000 > 4096) {
                return None;
            }
            data + 1
        }
        _ => return None,
    };
    pieces.next().is_none().then_some((dpi, value))
}

pub fn run() -> Check<()> {
    let displays = Monitor::all().map_err(|_| "monitors")?;
    require(
        displays.len() == 2
            && [96, 120]
                .into_iter()
                .all(|dpi| displays.iter().any(|v| v.dpi() == dpi)),
        "displays",
    )?;
    let cards = displays
        .into_iter()
        .enumerate()
        .map(|(i, m)| Surface::show(i, m))
        .collect::<Check<Vec<_>>>()?;
    // SAFETY: The thread already owns both windows and its message queue.
    let id = unsafe { GetCurrentThreadId() };
    thread::Builder::new()
        .name("lexift-fixture".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            loop {
                let mut text = String::new();
                let (dpi, value) = match input.by_ref().take(32).read_line(&mut text) {
                    Ok(1..) => instruction(&text).unwrap_or_default(),
                    _ => (0, 0),
                };
                // SAFETY: Wake this same test process only.
                if unsafe { PostThreadMessageW(id, COMMAND, dpi, value) } == 0 || dpi == 0 {
                    return;
                }
            }
        })
        .map_err(|_| "controller")?;
    let items = cards
        .iter()
        .map(|s| format!(r#"{{"Hwnd":{},"Dpi":{}}}"#, s.window as usize, s.dpi))
        .collect::<Vec<_>>()
        .join(",");
    answer(&format!(
        r#"{{"Ready":true,"Pid":{},"Displays":[{items}]}}"#,
        std::process::id()
    ))?;
    let mut msg = MSG::default();
    // SAFETY: Only messages from this dedicated GUI thread are dispatched.
    unsafe {
        loop {
            let code = GetMessageW(&mut msg, null_mut(), 0, 0);
            require(code >= 0, "message")?;
            if code == 0 {
                return Ok(());
            }
            if msg.hwnd.is_null() && msg.message == COMMAND {
                if msg.wParam == 0 {
                    return Ok(());
                }
                let target = cards
                    .iter()
                    .find(|s| s.dpi == msg.wParam as u32)
                    .ok_or("target")?
                    .window;
                if msg.lParam > 0 {
                    let ok = SendMessageW(target, DOCUMENT, (msg.lParam - 1) as usize, 0) != 0
                        && DwmFlush() >= 0;
                    answer(&format!(r#"{{"Ok":{ok}}}"#))?;
                    continue;
                }
                for s in &cards {
                    SetWindowPos(
                        s.window,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                if GetForegroundWindow() != target {
                    SetForegroundWindow(target);
                }
                let ok = DwmFlush() >= 0 && GetForegroundWindow() == target;
                answer(&format!(
                    r#"{{"Ok":{ok},"Foreground":{}}}"#,
                    target as usize
                ))?;
            } else {
                DispatchMessageW(&msg);
            }
        }
    }
}
