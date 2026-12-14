//! This program may only run with a newly launched, foreground test EDIT.
use super::{Checked, keys, require};
use lexift_platform::{
    DismissReason, Foreground, Monitor, NativeWindow, Rect, WindowRole, enable_per_monitor_dpi,
    restrict_pointer_for_test,
    selection::{SelectionGesture, SelectionMonitor, SelectionTarget, toolbar_bounds},
};
use raw_window_handle::{HandleError, HasWindowHandle, Win32WindowHandle, WindowHandle};
use std::{
    num::NonZeroIsize,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetFocus, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN,
                MOUSEEVENTF_LEFTUP, MOUSEINPUT, SendInput, VK_LBUTTON, VK_RBUTTON,
            },
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

fn pump(ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    let mut msg = MSG::default();
    // SAFETY: Dispatch only this process' test windows.
    unsafe {
        loop {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            let Some(time) = until.checked_duration_since(Instant::now()) else {
                break;
            };
            MsgWaitForMultipleObjectsEx(
                0,
                null(),
                time.as_millis() as u32 + 1,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
    }
}

fn eventually(stage: &'static str, mut f: impl FnMut() -> bool) -> Checked<()> {
    let limit = Instant::now() + Duration::from_secs(2);
    while !f() {
        if Instant::now() > limit {
            return Err(stage);
        }
        pump(10);
    }
    Ok(())
}

fn bounds(hwnd: HWND) -> Checked<Rect> {
    let mut r = RECT::default();
    // SAFETY: The caller has validated a live fixture window.
    require(unsafe { GetWindowRect(hwnd, &mut r) } != 0, "window-rect")?;
    r.try_into().map_err(|_| "window-extent")
}

struct Fixture {
    root: HWND,
    edit: HWND,
    pid: u32,
    foreground: Foreground,
    target: SelectionTarget,
}
impl Fixture {
    fn verify(&self) -> bool {
        let mut process = 0;
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: Verify the exact HWND, owner, root, foreground and focus
        // immediately before using the isolated UIA helper.
        unsafe {
            let tid = GetWindowThreadProcessId(self.edit, &mut process);
            process == self.pid
                && tid != 0
                && GetGUIThreadInfo(tid, &mut info) != 0
                && info.hwndFocus == self.edit
                && GetAncestor(self.edit, GA_ROOT) == self.root
                && GetForegroundWindow() == self.root
                && self.target.is_foreground()
        }
    }
    fn attach(pid: u32, edit: HWND, dpi: u32) -> Checked<Self> {
        require(
            [96, 120].contains(&dpi) && pid != 0 && pid != std::process::id() && !edit.is_null(),
            "identity",
        )?;
        let foreground = Foreground::capture().ok_or("foreground")?;
        let target = SelectionTarget::capture(foreground).ok_or("external-focus")?;
        require(target.process_id() == pid, "external-pid")?;
        let mut class = [0u16; 16];
        // SAFETY: Only class name, GUI identity and DPI. No title or data.
        let root = unsafe {
            require(
                GetClassNameW(edit, class.as_mut_ptr(), 16) == 4
                    && String::from_utf16_lossy(&class[..4]).eq_ignore_ascii_case("EDIT"),
                "edit-class",
            )?;
            require(GetDpiForWindow(edit) == dpi, "edit-dpi")?;
            GetAncestor(edit, GA_ROOT)
        };
        let fixture = Self {
            root,
            edit,
            pid,
            foreground,
            target,
        };
        require(fixture.verify(), "controlled-focus")?;
        Ok(fixture)
    }
    fn read(&self) -> Checked<(Monitor, Rect)> {
        require(self.verify(), "read-before")?;
        let selected = self
            .target
            .read_with_bounds()
            .map_err(|e| match e {
                lexift_platform::selection::Error::Stale => "uia-stale",
                lexift_platform::selection::Error::Protected => "uia-protected",
                lexift_platform::selection::Error::Timeout => "uia-timeout",
                _ => "uia-provider",
            })?
            .ok_or("uia-empty")?;
        require(self.verify(), "read-after")?;
        require(selected.text == "  测试 β🚀  ", "uia-content")?;
        let window = bounds(self.edit)?;
        require(
            !selected.rects.is_empty()
                && selected.rects.iter().all(|r| {
                    r.x() >= window.x() - 1
                        && r.y() >= window.y() - 1
                        && r.width() > 0
                        && r.height() > 0
                        && r.x() + r.width() <= window.x() + window.width() + 1
                        && r.y() + r.height() <= window.y() + window.height() + 1
                }),
            "uia-physical",
        )?;
        let line = selected.rects.last().ok_or("uia-line")?;
        let end = (line.x() + line.width(), line.y() + line.height() / 2);
        let monitor = Monitor::at_point(end.0, end.1).map_err(|_| "monitor")?;
        let bar =
            toolbar_bounds(monitor, &selected.rects, end, 196, 48).ok_or("toolbar-placement")?;
        require(
            selected.rects.iter().all(|r| {
                r.x() + r.width() <= bar.x()
                    || bar.x() + bar.width() <= r.x()
                    || r.y() + r.height() <= bar.y()
                    || bar.y() + bar.height() <= r.y()
            }),
            "covered-selection",
        )?;
        println!("passed uia content bounds placement");
        Ok((monitor, bar))
    }
}

struct Window(HWND);
impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let hwnd = Win32WindowHandle::new(
            NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?,
        );
        // SAFETY: The owning fixture retains its window for the borrow.
        Ok(unsafe { WindowHandle::borrow_raw(hwnd.into()) })
    }
}
impl Window {
    fn create() -> Checked<Self> {
        // SAFETY: A hidden STATIC with SS_NOTIFY accepts a real client click.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                w!("Lexift Next test"),
                WS_POPUP | 0x100,
                0,
                0,
                320,
                220,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        require(!hwnd.is_null(), "create-window")?;
        Ok(Self(hwnd))
    }
    fn input(&self) -> Checked<HWND> {
        // SAFETY: This child EDIT is owned and destroyed by the parent.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("EDIT"),
                null(),
                WS_CHILD | WS_VISIBLE | WS_BORDER,
                30,
                50,
                230,
                48,
                self.0,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        require(!hwnd.is_null(), "create-input")?;
        Ok(hwnd)
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: Exactly one owning thread.
        unsafe { DestroyWindow(self.0) };
    }
}

fn cursor() -> Checked<(i32, i32)> {
    let mut p = POINT::default();
    // SAFETY: Stack-local position for restoring the pre-test cursor.
    require(unsafe { GetCursorPos(&mut p) } != 0, "pointer")?;
    Ok((p.x, p.y))
}

struct Pointer {
    initial: (i32, i32),
    last: (i32, i32),
    marker: usize,
}
impl Pointer {
    fn new(marker: usize) -> Checked<Self> {
        let initial = cursor()?;
        Ok(Self {
            initial,
            last: initial,
            marker,
        })
    }
    fn place(&mut self, hwnd: HWND, x: i32, y: i32) -> Checked<()> {
        let p = POINT { x, y };
        // SAFETY: Abort if the cursor or test target changed.
        unsafe {
            require(
                cursor()? == self.last && WindowFromPoint(p) == hwnd,
                "point-obstructed",
            )?;
            require(SetCursorPos(x, y) != 0, "move")?;
            self.last = (x, y);
            pump(30);
            require(
                cursor()? == self.last && WindowFromPoint(p) == hwnd,
                "point-moved",
            )
        }
    }
    fn send(&self, flags: &[u32]) -> Checked<()> {
        let inputs: Vec<_> = flags
            .iter()
            .map(|f| INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: *f,
                        dwExtraInfo: self.marker,
                        ..Default::default()
                    },
                },
            })
            .collect();
        // SAFETY: Only our marked mouse events. No keyboard input.
        require(
            unsafe {
                SendInput(
                    inputs.len() as u32,
                    inputs.as_ptr(),
                    size_of::<INPUT>() as i32,
                )
            } as usize
                == inputs.len(),
            "mouse-injection",
        )
    }
    fn click(&mut self, hwnd: HWND) -> Checked<()> {
        let r = bounds(hwnd)?;
        self.place(hwnd, r.x() + r.width() / 2, r.y() + r.height() / 2)?;
        free_mouse()?;
        self.send(&[MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP])?;
        pump(75);
        Ok(())
    }
    fn drag_in(&mut self, edit: HWND) -> Checked<()> {
        let r = bounds(edit)?;
        let (x, y) = (r.x() + 6, r.y() + 10);
        self.place(edit, x, y)?;
        free_mouse()?;
        self.send(&[MOUSEEVENTF_LEFTDOWN])?;
        pump(50);
        let moved = self.place(edit, x + 82, y);
        self.send(&[MOUSEEVENTF_LEFTUP])?;
        moved?;
        pump(70);
        Ok(())
    }
}
fn free_mouse() -> Checked<()> {
    // SAFETY: Observe only mouse button state to avoid interfering with a drag.
    require(
        unsafe {
            GetAsyncKeyState(i32::from(VK_LBUTTON)) >= 0
                && GetAsyncKeyState(i32::from(VK_RBUTTON)) >= 0
        },
        "mouse-busy",
    )
}
impl Drop for Pointer {
    fn drop(&mut self) {
        if cursor().ok() == Some(self.last) {
            // SAFETY: Restore only if still at our last synthetic position.
            unsafe { SetCursorPos(self.initial.0, self.initial.1) };
        }
    }
}

fn toolbar(f: &Fixture, bar: Rect, mouse: &mut Pointer) -> Checked<()> {
    let owner = Window::create()?;
    let native =
        NativeWindow::prepare(&owner, WindowRole::SelectionToolbar).map_err(|_| "toolbar-role")?;
    native
        .place(bar)
        .and_then(|_| native.show())
        .map_err(|_| "toolbar-show")?;
    pump(75);
    require(
        f.verify() && native.bounds().ok() == Some(bar),
        "toolbar-focus",
    )?;
    let watcher = native.watch_dismissal().map_err(|_| "toolbar-watch")?;
    mouse.click(owner.0)?;
    require(f.verify() && watcher.events().is_empty(), "toolbar-click")?;
    let sample = lexift_platform::Invocation::capture();
    require(
        sample.cursor() == Some(mouse.last)
            && sample.source() == Some(f.foreground)
            && sample.monitor() == Monitor::at_point(mouse.last.0, mouse.last.1).ok(),
        "invocation",
    )?;
    let events = watcher.events();
    drop(owner);
    eventually("listener-retired", || events.is_closed())?;
    println!("passed toolbar passive click retirement");
    Ok(())
}
fn edges(hwnd: HWND, r: Rect, dpi: u32) -> Checked<()> {
    let xs = [r.x() + 1, r.x() + r.width() / 2, r.x() + r.width() - 2];
    let ys = [r.y() + 1, r.y() + r.height() / 2, r.y() + r.height() - 2];
    let grid = [
        [HTTOPLEFT, HTTOP, HTTOPRIGHT],
        [HTLEFT, HTCLIENT, HTRIGHT],
        [HTBOTTOMLEFT, HTBOTTOM, HTBOTTOMRIGHT],
    ];
    // SAFETY: Send only to this thread's HWND. The WM_GETMINMAXINFO
    // payload outlives the synchronous call.
    unsafe {
        for (j, y) in ys.into_iter().enumerate() {
            for (i, x) in xs.into_iter().enumerate() {
                let coords = (x as u16 as u32) | ((y as u16 as u32) << 16);
                require(
                    SendMessageW(hwnd, WM_NCHITTEST, 0, coords as isize) == grid[j][i] as isize,
                    "edge-map",
                )?;
            }
        }
        let mut min = MINMAXINFO::default();
        SendMessageW(hwnd, WM_GETMINMAXINFO, 0, (&raw mut min) as isize);
        require(
            min.ptMinTrackSize.x == 320 * dpi as i32 / 96
                && min.ptMinTrackSize.y == 160 * dpi as i32 / 96,
            "min-dpi",
        )?;
    }
    Ok(())
}

fn translation(f: &Fixture, monitor: Monitor, mouse: &mut Pointer) -> Checked<()> {
    let owner = Window::create()?;
    let native =
        NativeWindow::prepare(&owner, WindowRole::Translation).map_err(|_| "translation-role")?;
    let r = monitor.position(390, 192, 0.98);
    native
        .configure_translation(320, 160)
        .and_then(|_| native.place(r))
        .map_err(|_| "translation-setup")?;
    let input = owner.input()?;
    native.show().map_err(|_| "translation-show")?;
    pump(75);
    require(
        f.verify() && native.bounds().ok() == Some(r) && native.dpi().ok() == Some(monitor.dpi()),
        "translation-passive",
    )?;
    edges(owner.0, r, monitor.dpi())?;
    for pin in [false, true] {
        native.set_topmost(pin).map_err(|_| "pin")?;
        // SAFETY: Only inspect the style of our own fixture.
        let top = unsafe { GetWindowLongW(owner.0, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 };
        require(top == pin && f.verify(), "topmost")?;
    }
    let watcher = native.watch_dismissal().map_err(|_| "translation-watch")?;
    mouse.click(input)?;
    // SAFETY: The child is our own empty input, on this thread.
    require(
        native.is_foreground() && unsafe { GetFocus() == input },
        "first-click",
    )?;
    unsafe {
        SendMessageW(input, WM_CHAR, b'Q' as usize, 1);
        require(GetWindowTextLengthW(input) == 1, "first-input")?;
    }
    require(watcher.events().is_empty(), "early-dismiss")?;
    require(
        f.foreground.restore_if_owned(&native).unwrap_or(false),
        "handoff",
    )?;
    eventually("external-foreground", || {
        f.verify() && watcher.events().try_recv() == Ok(DismissReason::ForegroundChanged)
    })?;
    drop(watcher);
    native
        .activate_for_edit()
        .map_err(|_| "explicit-activation")?;
    require(
        native.is_foreground() && unsafe { GetFocus() == owner.0 },
        "explicit-focus",
    )?;
    require(
        f.foreground.restore_if_owned(&native).unwrap_or(false),
        "second-handoff",
    )?;
    eventually("source-returned", || f.verify())?;
    let watcher = native.watch_dismissal().map_err(|_| "outside-watch")?;
    mouse.click(f.edit)?;
    eventually("external-click", || !watcher.events().is_empty())?;
    require(
        watcher.events().try_recv() == Ok(DismissReason::PointerOutside),
        "external-click-type",
    )?;
    println!("passed translation passive edges minimum pin first-click edit activate dismissal");
    Ok(())
}

fn gestures(f: &Fixture, mouse: &mut Pointer) -> Checked<()> {
    require(f.verify(), "gesture-focus")?;
    let feed = SelectionMonitor::start().map_err(|_| "gesture-watch")?;
    require(SelectionMonitor::start().is_err(), "duplicate-observer")?;
    let events = feed.events();
    mouse.drag_in(f.edit)?;
    require(
        matches!(events.try_recv(), Ok(SelectionGesture::Started)),
        "drag-start",
    )?;
    let done = || matches!(events.try_recv(),Ok(SelectionGesture::Completed{target,start,end,..}) if target==f.target && start.0+82==end.0 && start.1==end.1);
    eventually("drag-complete", done)?;
    drop(feed);
    require(
        events.is_closed() && events.is_empty(),
        "gesture-retirement",
    )?;
    let reopened = SelectionMonitor::start().map_err(|_| "gesture-reopen")?;
    drop(reopened);
    println!("passed gesture synthetic-drag retirement reopen");
    Ok(())
}

pub fn run(pid: u32, edit: isize, dpi: u32, marker: usize) -> Checked<()> {
    enable_per_monitor_dpi().map_err(|_| "pmv2")?;
    require(
        SelectionMonitor::start().is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied),
        "missing-guard",
    )?;
    restrict_pointer_for_test(marker, pid).map_err(|_| "input-guard")?;
    require(
        lexift_platform::restrict_selection_for_test(pid)
            .is_err_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists),
        "duplicate-guard",
    )?;
    let source = Fixture::attach(pid, edit as HWND, dpi)?;
    let (monitor, bar) = source.read()?;
    require(monitor.dpi() == dpi, "source-monitor")?;
    keys::run()?;
    let mut pointer = Pointer::new(marker)?;
    toolbar(&source, bar, &mut pointer)?;
    translation(&source, monitor, &mut pointer)?;
    gestures(&source, &mut pointer)?;
    Ok(())
}
