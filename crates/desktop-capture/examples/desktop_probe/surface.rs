//! Dedicated, opaque source windows, one per monitor. No ambient hooks.
mod hosted;
mod pointer;

use super::{ACTIVATE_OTHER, Check, DOCUMENT, HORIZONTAL, VERTICAL, document, require};
use lexift_platform::Monitor;
use std::{
    cell::Cell,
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
            Input::Ime::{HIMC, ImmAssociateContext},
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

#[derive(Clone, Copy)]
struct LetterProbe {
    target: HWND,
    previous: Option<HIMC>,
    received: u32,
    composition: bool,
}

thread_local! {
    // A single opt-in check on one opaque document window. No hooks, global
    // layout change, input text or observation of other applications.
    static LETTER: Cell<Option<LetterProbe>> = const { Cell::new(None) };
}

fn letter_probe(target: HWND, command: isize) -> Check<()> {
    if command == -3 {
        let state = LETTER.take().ok_or("no letter probe")?;
        require(state.target == target, "letter probe target")?;
        if let Some(context) = state.previous {
            // SAFETY: The owner thread restores only this live fixture's
            // original input context immediately after the requested key.
            unsafe {
                ImmAssociateContext(target, context);
            }
        }
        return answer(&format!(
            r#"{{"Ok":true,"Letters":{},"Composition":{}}}"#,
            state.received, state.composition
        ));
    }
    require(LETTER.get().is_none(), "letter probe active")?;
    // SAFETY: The handle is resolved from this thread's private surface
    // list. No controller-supplied window handle reaches this function.
    let previous = (command == -1).then(|| unsafe { ImmAssociateContext(target, null_mut()) });
    LETTER.set(Some(LetterProbe {
        target,
        previous,
        received: 0,
        composition: false,
    }));
    answer(r#"{"Ok":true}"#)
}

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
        let Some(lp) = hosted::filter(hwnd, msg, wp, lp) else {
            return 0;
        };
        match msg {
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_MOUSEMOVE => {
                pointer::observe(hwnd, msg, wp, lp);
            }
            WM_KEYDOWN | WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION => {
                if let Some(mut probe) = LETTER.get().filter(|s| s.target == hwnd) {
                    if msg == WM_KEYDOWN {
                        if wp == 0x4c && lp & (1 << 30) == 0 {
                            probe.received = probe.received.saturating_add(1);
                        }
                    } else {
                        probe.composition = true;
                    }
                    LETTER.set(Some(probe));
                }
            }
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
                hosted::paint(hwnd, dc, &paint.rcPaint);
                EndPaint(hwnd, &paint);
                return 0;
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                pointer::observe(hwnd, msg, wp, lp);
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
                hosted::retire(hwnd);
                pointer::retire(hwnd);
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
        // SAFETY: Window, input association and controls belong to this
        // single UI thread. Restore the opt-in association on early exit.
        unsafe {
            if let Some(probe) = LETTER.get().filter(|p| p.target == self.window) {
                LETTER.set(None);
                if let Some(context) = probe.previous {
                    ImmAssociateContext(self.window, context);
                }
            }
            DestroyWindow(self.window);
        }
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
        "hosted" => hosted::parse(pieces.next()?)?,
        "pointer" => match pieces.next()? {
            "begin" => pointer::BEGIN,
            "finish" => pointer::FINISH,
            _ => return None,
        },
        "letter" => match pieces.next()? {
            "raw" => -1,
            "normal" => -2,
            "finish" => -3,
            _ => return None,
        },
        "document" => {
            let data = pieces.next()?.parse::<isize>().ok()?;
            if data < 0 || !document::valid_command(data as usize) {
                return None;
            }
            data + 1
        }
        _ => return None,
    };
    pieces.next().is_none().then_some((dpi, value))
}

pub fn run(allow_hosted: bool) -> Check<()> {
    if allow_hosted {
        use std::io::IsTerminal;
        require(
            std::env::var("LEXIFT_DESKTOP_FIXTURE").as_deref() == Ok("1")
                && !io::stdin().is_terminal()
                && !io::stdout().is_terminal(),
            "private hosted pipe",
        )?;
    }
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
    // A posted thread message alone must never authorize the hosted key.
    // Pair it with an in-process receipt from this child's input pipe.
    let (send, issued) = std::sync::mpsc::sync_channel(1);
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
                if allow_hosted && hosted::action(value) && send.try_send((dpi, value)).is_err() {
                    // SAFETY: Terminate this source's own queue on pipelining.
                    unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
                    return;
                }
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
                if hosted::action(msg.lParam) {
                    require(
                        allow_hosted && issued.try_recv().ok() == Some((msg.wParam, msg.lParam)),
                        "unconfirmed hosted command",
                    )?;
                    hosted::command(target, msg.lParam)?;
                    continue;
                }
                if matches!(msg.lParam, pointer::BEGIN | pointer::FINISH) {
                    pointer::command(target, msg.lParam)?;
                    continue;
                }
                if msg.lParam < 0 {
                    require(!allow_hosted, "mixed letter modes")?;
                    letter_probe(target, msg.lParam)?;
                    continue;
                }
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
                if allow_hosted && hosted::translate(&msg) {
                    TranslateMessage(&msg);
                }
                DispatchMessageW(&msg);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{instruction, pointer};

    #[test]
    fn pointer_probe_cannot_select_an_arbitrary_window_or_gesture() {
        assert_eq!(instruction("pointer 96 begin"), Some((96, pointer::BEGIN)));
        assert_eq!(
            instruction("pointer 120 finish"),
            Some((120, pointer::FINISH))
        );
        for invalid in [
            "pointer 144 begin",
            "pointer 120",
            "pointer 96 begin 101",
            "pointer 120 arbitrary",
        ] {
            assert_eq!(instruction(invalid), None);
        }
    }

    #[test]
    fn letter_probe_only_selects_its_own_synthetic_displays_and_fixed_mode() {
        for dpi in [96, 120] {
            for (kind, code) in [("normal", -2), ("raw", -1), ("finish", -3)] {
                assert_eq!(
                    instruction(&format!("letter {dpi} {kind}")),
                    Some((dpi, code))
                );
            }
        }
        for invalid in [
            "letter 144 raw",
            "letter 96",
            "letter 120 raw 0",
            "letter 96 arbitrary",
        ] {
            assert_eq!(instruction(invalid), None);
        }
        assert_eq!(instruction("activate 120"), Some((120, 0)));
        assert_eq!(instruction("document 96 10240"), Some((96, 10241)));
    }

    #[test]
    fn hosted_control_has_no_window_key_or_text_parameter() {
        for dpi in [96, 120] {
            for verb in ["begin", "press", "state", "cancel", "finish"] {
                let (target, code) = instruction(&format!("hosted {dpi} {verb}")).unwrap();
                assert_eq!(target, dpi);
                assert!(super::hosted::action(code));
            }
        }
        for invalid in [
            "hosted 144 begin",
            "hosted 120 press L",
            "hosted 120 select",
            "hosted 96",
            "hosted 120 state 4321",
            "letter 96 hosted",
        ] {
            assert_eq!(instruction(invalid), None);
        }
    }
}
