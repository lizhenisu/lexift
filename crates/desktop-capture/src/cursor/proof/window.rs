//! Live Windows cursor test. Only the one-purpose, separately armed binary
//! uses this path. The capture item remains the independent color card.
//! All windows, cursor handles and USER calls stay on the owning thread.
use super::{Cursor, HOT, Point, PointerFixture, PointerPose, Rect, private_icon};
use crate::cursor::{position, recording_cursor, visible};
use std::{
    io,
    ptr::{null, null_mut},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{DKGRAY_BRUSH, GetStockObject},
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount},
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO, VK_LBUTTON, VK_MBUTTON,
                VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
            },
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const CLASS: *const u16 = w!("LexiftNextWindowCursorProof");
const SESSION: Duration = Duration::from_secs(10);

#[track_caller]
fn ensure(condition: bool) -> io::Result<()> {
    if !condition {
        // No coordinates, handles or source content in failure diagnostics.
        eprintln!(
            "window-proof-check {}",
            std::panic::Location::caller().line()
        );
        return crate::denied();
    }
    Ok(())
}

/// Keep the same visible quadrant geometry even at the upper and left edges
/// of the primary monitor. The real hotspot must stay in the test client.
fn hotspot(pose: PointerPose) -> (i32, i32) {
    match pose {
        PointerPose::Left => (HOT.0 + 32, HOT.1),
        PointerPose::Top => (HOT.0, HOT.1 + 32),
        _ => HOT,
    }
}

fn target(area: Rect, pose: PointerPose) -> Option<Point> {
    let (x, y) = pose.offset().unwrap_or((120, 248));
    let (hx, hy) = hotspot(pose);
    let x = area.left.checked_add(x + hx)?;
    let y = area.top.checked_add(y + hy)?;
    (x >= area.left && x < area.right && y >= area.top && y < area.bottom).then_some(Point { x, y })
}

fn input_tick() -> io::Result<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Only scalar input state is needed. No hooks or blocking.
    ensure(unsafe { GetLastInputInfo(&mut info) } != 0)?;
    for key in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2] {
        // SAFETY: Test for currently depressed mouse buttons.
        ensure(unsafe { GetAsyncKeyState(i32::from(key)) } >= 0)?;
    }
    Ok(info.dwTime)
}

fn point() -> io::Result<Point> {
    let mut p = POINT::default();
    // SAFETY: Physical coordinates in this per-monitor aware process.
    ensure(unsafe { GetCursorPos(&mut p) } != 0)?;
    Ok(Point { x: p.x, y: p.y })
}

fn at(p: Point) -> HWND {
    // SAFETY: Only compare this result with handles owned by the test.
    unsafe { WindowFromPoint(POINT { x: p.x, y: p.y }) }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_SETCURSOR => 1,
        WM_CLOSE => {
            // SAFETY: Ask our own thread to end via the ordinary cleanup path.
            unsafe { PostQuitMessage(0) };
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        // SAFETY: Forward the unmodified window procedure arguments.
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

struct Class(HINSTANCE);
impl Class {
    fn register() -> io::Result<Self> {
        // SAFETY: Borrow this executable's module and a stock brush.
        let instance = unsafe { GetModuleHandleW(null()) };
        ensure(!instance.is_null())?;
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: CLASS,
            lpfnWndProc: Some(procedure),
            // SAFETY: The stock brush can be shared with this class.
            hbrBackground: unsafe { GetStockObject(DKGRAY_BRUSH) },
            ..Default::default()
        };
        // SAFETY: No class cursor, the procedure and class name are static.
        ensure(unsafe { RegisterClassW(&class) } != 0)?;
        Ok(Self(instance))
    }

    fn show(&self, x: i32, y: i32, width: i32, height: i32) -> io::Result<Popup> {
        // SAFETY: No parent, menu, or class data. Avoid activation and taskbar entry.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                CLASS,
                null(),
                WS_POPUP,
                x,
                y,
                width,
                height,
                null_mut(),
                null_mut(),
                self.0,
                null(),
            )
        };
        ensure(!hwnd.is_null())?;
        let popup = Popup(hwnd);
        let mut rect = RECT::default();
        // SAFETY: The host is launched hidden. Explicitly present only this
        // client and verify its unscaled desktop rectangle before any motion.
        ensure(
            unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    width,
                    height,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                ) != 0
                    && GetWindowRect(hwnd, &mut rect) != 0
                    && IsWindowVisible(hwnd) != 0
            } && (rect.left, rect.top) == (x, y)
                && rect.right.checked_sub(x) == Some(width)
                && rect.bottom.checked_sub(y) == Some(height),
        )?;
        Ok(popup)
    }
}
impl Drop for Class {
    fn drop(&mut self) {
        // SAFETY: The private windows have already been closed.
        unsafe { UnregisterClassW(CLASS, self.0) };
    }
}
struct Popup(HWND);
impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: We create and retire these two windows on the same thread.
        unsafe { DestroyWindow(self.0) };
    }
}

impl Popup {
    fn pump(&self) -> io::Result<()> {
        let mut msg = MSG::default();
        for _ in 0..64 {
            // SAFETY: Dispatch pending messages only for our test window.
            if unsafe { PeekMessageW(&mut msg, self.0, 0, 0, PM_REMOVE) } == 0 {
                return Ok(());
            }
            ensure(msg.message != WM_QUIT)?;
            // SAFETY: Valid message returned by PeekMessageW.
            unsafe { DispatchMessageW(&msg) };
        }
        crate::denied()
    }
}

struct Placement {
    popup: Popup,
    area: Rect,
    origin: Point,
    last: Point,
    input: u32,
    foreground: HWND,
    restored: bool,
}
impl Placement {
    fn open(class: &Class, area: Rect) -> io::Result<Self> {
        ensure(
            area.right.checked_sub(area.left) == Some(640)
                && area.bottom.checked_sub(area.top) == Some(360),
        )?;
        let input = input_tick()?;
        // SAFETY: LASTINPUTINFO uses the low 32 bits of the uptime clock.
        ensure((10_000..0x8000_0000).contains(&unsafe { GetTickCount() }.wrapping_sub(input)))?;
        let origin = point()?;
        // SAFETY: Compare only. Never activate the fixture or any other window.
        let foreground = unsafe { GetForegroundWindow() };
        ensure(!foreground.is_null())?;
        let popup = class.show(area.left, area.top, 640, 360)?;
        let mut guard = Self {
            popup,
            area,
            origin,
            last: origin,
            input,
            foreground,
            restored: false,
        };
        // The starting coordinate may be on the other monitor. Cover just
        // that pixel with a passive test client for the initial transfer.
        if at(origin) == guard.popup.0 {
            guard.move_to(PointerPose::Hidden, guard.popup.0)?;
        } else {
            let initial = class.show(origin.x, origin.y, 1, 1)?;
            guard.move_to(PointerPose::Hidden, initial.0)?;
            drop(initial);
        }
        guard.check()?;
        Ok(guard)
    }

    fn stable(&self) -> io::Result<()> {
        // SAFETY: The foreground is not changed by this test.
        ensure(input_tick()? == self.input)?;
        ensure(point()? == self.last)?;
        ensure(unsafe { GetForegroundWindow() } == self.foreground)
    }

    fn check(&self) -> io::Result<()> {
        self.stable()?;
        ensure(at(self.last) == self.popup.0)
    }

    fn move_to(&mut self, pose: PointerPose, owner: HWND) -> io::Result<()> {
        let destination = target(self.area, pose).ok_or(io::ErrorKind::InvalidInput)?;
        self.stable()?;
        ensure(at(self.last) == owner && at(destination) == self.popup.0)?;
        if self.last != destination {
            // SAFETY: Only move from our client into our client. Never clip
            // the pointer, simulate a click or change system cursor settings.
            ensure(unsafe { SetCursorPos(destination.x, destination.y) } != 0)?;
            self.last = destination;
        }
        self.popup.pump()?;
        self.check()
    }

    fn present(&self, expected: HCURSOR, initial: HCURSOR) -> io::Result<()> {
        self.check()?;
        // A fresh input queue can already hold NULL while the previous
        // window's cursor is still on the desktop. SetCursor(NULL) alone
        // can then be a no-op. Force a local transition in our own client.
        // SAFETY: Both handles are private, with lifetimes longer than the
        // popup. There is no system-wide cursor change or ShowCursor call.
        unsafe {
            if expected.is_null() && GetCursor().is_null() {
                SetCursor(initial);
                ensure(GetCursor() == initial)?;
            }
            SetCursor(expected);
            ensure(GetCursor() == expected)?;
        }
        // GetCursorInfo describes the desktop, not just our input queue.
        // Only wait while switching a pose. Never accept a different icon.
        let began = Instant::now();
        for _ in 0..12 {
            self.popup.pump()?;
            self.check()?;
            let mut info = CURSORINFO {
                cbSize: size_of::<CURSORINFO>() as u32,
                ..Default::default()
            };
            // SAFETY: Snapshot scalar state only, never decode a foreign shape.
            ensure(unsafe { GetCursorInfo(&mut info) } != 0)?;
            ensure(position(&info) == self.last)?;
            if info.hCursor == expected
                && info.flags
                    == if expected.is_null() {
                        0
                    } else {
                        CURSOR_SHOWING
                    }
            {
                return Ok(());
            }
            if began.elapsed() >= Duration::from_millis(12) {
                break;
            }
            // SAFETY: No handles. Only wait for our own queue to advance.
            unsafe { MsgWaitForMultipleObjectsEx(0, null(), 1, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        }
        ensure(false)
    }

    fn restore(&mut self) -> io::Result<()> {
        self.check()?;
        self.restored = true;
        // SAFETY: The cursor is still in our client. Detach the private
        // icon before the window, then the icon, are destroyed. On input
        // from elsewhere we abort without taking the pointer back.
        unsafe {
            let arrow = LoadCursorW(null_mut(), IDC_ARROW);
            SetCursor(arrow);
            if self.origin != self.last {
                self.check()?;
                ensure(SetCursorPos(self.origin.x, self.origin.y) != 0)?;
            }
        }
        ensure(point()? == self.origin)
    }
}
impl Drop for Placement {
    fn drop(&mut self) {
        if !self.restored {
            let _ = self.restore();
        }
    }
}

fn observe(place: &Placement, expected: HCURSOR) -> io::Result<Option<Cursor>> {
    place.check()?;
    if expected.is_null() {
        let mut info = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: Prove actual invisibility independently of decoding.
        ensure(unsafe { GetCursorInfo(&mut info) } != 0)?;
        ensure(position(&info) == place.last)?;
        ensure(info.hCursor.is_null())?;
        ensure(info.flags == 0)?;
        ensure(visible().is_none())?;
        ensure(recording_cursor(place.area, |_| false).is_none())?;
        return Ok(None);
    }
    // Use both production observations and the same native bitmap reader.
    let before = visible();
    ensure(
        before
            .as_ref()
            .is_some_and(|info| info.hCursor == expected && position(info) == place.last),
    )?;
    let decoded = recording_cursor(place.area, |info| {
        info.hCursor == expected && position(info) == place.last && place.check().is_ok()
    });
    ensure(decoded.is_some())?;
    Ok(decoded)
}

fn run(
    owner: u32,
    area: Rect,
    first: PointerPose,
    requests: Receiver<PointerPose>,
    replies: SyncSender<Option<Cursor>>,
) -> io::Result<()> {
    let start = Instant::now();
    let create = |pose| {
        private_icon(pose == PointerPose::Invert, hotspot(pose))
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))
    };
    let color = create(PointerPose::Near)?;
    let mono = create(PointerPose::Invert)?;
    let left = create(PointerPose::Left)?;
    let top = create(PointerPose::Top)?;
    let class = Class::register()?;
    let mut previous = None;
    let mut changes = 0;
    let mut place = Placement::open(&class, area)?;
    for sample in 1..=181 {
        let limit = SESSION
            .saturating_sub(start.elapsed())
            .min(Duration::from_secs(2));
        let pose = if sample == 1 {
            first
        } else {
            requests
                .recv_timeout(limit)
                .map_err(|_| io::ErrorKind::Interrupted)?
        };
        ensure(crate::is_fixture(owner) && start.elapsed() < SESSION)?;
        let expected = match pose {
            PointerPose::Hidden => null_mut(),
            PointerPose::Invert => mono.0,
            PointerPose::Left => left.0,
            PointerPose::Top => top.0,
            _ => color.0,
        };
        place.popup.pump()?;
        if previous != Some(pose) {
            place.move_to(pose, place.popup.0)?;
            place.present(expected, color.0)?;
            previous = Some(pose);
            changes += 1;
        }
        let cursor = observe(&place, expected)?;
        place.check()?;
        if pose == PointerPose::Tail {
            ensure(changes == 10 && sample >= 90)?;
            place.restore()?;
            drop(place);
            drop(class);
            replies
                .try_send(cursor)
                .map_err(|_| io::ErrorKind::BrokenPipe)?;
            return Ok(());
        }
        replies
            .try_send(cursor)
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
    }
    crate::denied()
}

/// One call in flight. Closing the sender also closes an aborted fixture.
pub struct WindowPointerFixture {
    scope: PointerFixture,
    worker: Option<JoinHandle<io::Result<()>>>,
    send: Option<SyncSender<PointerPose>>,
    receive: Receiver<Option<Cursor>>,
}

impl WindowPointerFixture {
    pub fn new(owner: u32, area: Rect) -> io::Result<Self> {
        let scope = PointerFixture::new(owner, area)?;
        let (send, requests) = sync_channel(1);
        let (replies, receive) = sync_channel(1);
        let worker = thread::Builder::new()
            .name("cursor-proof".into())
            .spawn(move || {
                // Create no UI until the first authorized recording callback.
                let pose = requests
                    .recv_timeout(Duration::from_secs(8))
                    .map_err(|_| io::ErrorKind::TimedOut)?;
                ensure(pose == PointerPose::Hidden && crate::is_fixture(owner))?;
                run(owner, area, pose, requests, replies)
            })?;
        Ok(Self {
            scope,
            worker: Some(worker),
            send: Some(send),
            receive,
        })
    }

    pub fn sample(&mut self, area: Rect, pose: PointerPose) -> io::Result<Option<Cursor>> {
        ensure(self.scope.area == area && crate::is_fixture(self.scope.owner))?;
        let send = self.send.as_ref().ok_or(io::ErrorKind::BrokenPipe)?;
        send.try_send(pose).map_err(|_| io::ErrorKind::BrokenPipe)?;
        let cursor = self
            .receive
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| io::ErrorKind::TimedOut)?;
        if pose == PointerPose::Tail {
            self.shutdown()?;
        }
        Ok(cursor)
    }

    fn shutdown(&mut self) -> io::Result<()> {
        self.send.take();
        if let Some(worker) = self.worker.take() {
            worker.join().map_err(|_| io::ErrorKind::Interrupted)??;
        }
        Ok(())
    }
}

impl Drop for WindowPointerFixture {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unregistered_process_is_denied_before_window_or_position_access() {
        let area = Rect::new(0, 0, 640, 360);
        assert!(WindowPointerFixture::new(0, area).is_err());
        assert!(WindowPointerFixture::new(std::process::id(), area).is_err());
    }

    #[test]
    fn edge_hotspots_are_inside_the_client_but_pixels_still_straddle_it() {
        for (x, y) in [(0, 0), (-640, -360), (1920, 48)] {
            let area = Rect::new(x, y, x + 640, y + 360);
            for pose in [
                PointerPose::Left,
                PointerPose::Right,
                PointerPose::Top,
                PointerPose::Bottom,
            ] {
                let pos = target(area, pose).unwrap();
                let (hx, hy) = hotspot(pose);
                let (u, v) = pose.offset().unwrap();
                assert_eq!((pos.x - hx, pos.y - hy), (x + u, y + v));
            }
        }
        assert!(target(Rect::default(), PointerPose::Near).is_none());
    }
}
