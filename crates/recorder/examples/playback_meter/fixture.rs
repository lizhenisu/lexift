//! One non-activating test card owned by this process. Only its constructor
//! can provide a window to the same WGC reader used by the live UI harness.
use std::sync::atomic::{AtomicBool, Ordering};
static STOP: AtomicBool = AtomicBool::new(false);
pub fn cancelled() -> bool {
    STOP.load(Ordering::Acquire)
}
pub fn cancel() {
    STOP.store(true, Ordering::Release);
}
use std::{sync::OnceLock, time::Duration};
use windows::{
    Graphics::SizeInt32,
    Win32::{
        Foundation::{E_ACCESSDENIED, HWND, POINT, RECT},
        Graphics::Gdi::*,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{Error, Result, w},
};

const WIDTH: i32 = 960;
const HEIGHT: i32 = 640;

fn fail() -> Error {
    Error::from_hresult(E_ACCESSDENIED)
}
#[derive(Clone, Copy)]
pub struct Guard {
    active: isize,
    input: u32,
}
impl Guard {
    pub fn now() -> Result<Self> {
        let mut data = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: Only observe the active top-level handle and input tick.
        unsafe {
            if !GetLastInputInfo(&mut data).as_bool() {
                return Err(fail());
            }
            let foreground = GetForegroundWindow();
            if foreground.0.is_null() {
                return Err(fail());
            }
            Ok(Self {
                active: foreground.0 as isize,
                input: data.dwTime,
            })
        }
    }
    pub fn check(self) -> Result<()> {
        let now = Self::now()?;
        if self.input != now.input || self.active != now.active {
            return Err(fail());
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Owned {
    key: isize,
    tid: u32,
    x: i32,
    y: i32,
    dpi: u32,
    seconds: u32,
    guard: Guard,
}
static CARD: OnceLock<Owned> = OnceLock::new();

pub struct Fixture {
    pub window: HWND,
    pub sample_limit: usize,
    pub frame_limit: usize,
    pub duration: Duration,
}
impl Fixture {
    pub fn parse() -> Result<Self> {
        let own = CARD.get().ok_or_else(fail)?;
        let config = Self {
            window: HWND(own.key as *mut _),
            sample_limit: if own.seconds == 600 { 196608 } else { 4096 },
            frame_limit: own.seconds as usize * 60 + 4,
            duration: Duration::from_millis(u64::from(own.seconds) * 1000 + 1900),
        };
        config.check()?;
        Ok(config)
    }
    pub fn check(&self) -> Result<()> {
        if cancelled() {
            return Err(fail());
        }
        let o = CARD.get().ok_or_else(fail)?;
        o.guard.check()?;
        let mut owner = 0;
        let mut bounds = RECT::default();
        let mut client = RECT::default();
        // SAFETY: Window identity is tied to our sole rendering thread.
        unsafe {
            if self.window.0 as isize != o.key
                || GetWindowThreadProcessId(self.window, Some(&mut owner)) != o.tid
                || owner != std::process::id()
                || !IsWindowVisible(self.window).as_bool()
                || GetDpiForWindow(self.window) != o.dpi
            {
                return Err(fail());
            }
            GetWindowRect(self.window, &mut bounds)?;
            GetClientRect(self.window, &mut client)?;
        }
        if (bounds.left, bounds.top, bounds.right, bounds.bottom)
            != (o.x, o.y, o.x + WIDTH, o.y + HEIGHT)
            || (client.left, client.top, client.right, client.bottom) != (0, 0, WIDTH, HEIGHT)
        {
            return Err(fail());
        }
        Ok(())
    }
    pub fn image(&self, size: SizeInt32) -> Result<(f64, f64, f64)> {
        self.check()?;
        if size.Width != WIDTH || size.Height != HEIGHT {
            return Err(fail());
        }
        Ok((0., 50., 1.5))
    }
}

pub struct Dpi(DPI_AWARENESS_CONTEXT);
impl Dpi {
    pub fn enter() -> Result<Self> {
        // SAFETY: Temporary change on this single-purpose window thread.
        let old =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        if old.0.is_null() {
            Err(fail())
        } else {
            Ok(Self(old))
        }
    }
}
impl Drop for Dpi {
    fn drop(&mut self) {
        // SAFETY: Return the original context to its thread.
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}

pub struct Window(HWND);
impl Window {
    pub fn create(x: i32, y: i32, dpi: u32, seconds: u32, guard: Guard) -> Result<Self> {
        if !matches!(dpi, 96 | 120)
            || !matches!(seconds, 2 | 4 | 600)
            || x.unsigned_abs() > 131072
            || y.unsigned_abs() > 131072
        {
            return Err(fail());
        }
        guard.check()?;
        // SAFETY: The only surface is an unowned, private synthetic card. No
        // desktop DC, keyboard simulation, clipboard or active-window changes.
        unsafe {
            let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if monitor.0.is_null()
                || !GetMonitorInfoW(monitor, &mut info).as_bool()
                || x < info.rcWork.left
                || y < info.rcWork.top
                || x + WIDTH > info.rcWork.right
                || y + HEIGHT > info.rcWork.bottom
            {
                return Err(fail());
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP | WINDOW_STYLE(4),
                x,
                y,
                WIDTH,
                HEIGHT,
                None,
                None,
                None,
                None,
            )?;
            let value = Self(hwnd);
            let mut pid = 0;
            let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if tid == 0 || pid != std::process::id() || GetDpiForWindow(hwnd) != dpi {
                return Err(fail());
            }
            CARD.set(Owned {
                key: hwnd.0 as isize,
                tid,
                x,
                y,
                dpi,
                seconds,
                guard,
            })
            .map_err(|_| fail())?;
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                WIDTH,
                HEIGHT,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            )?;
            value.pump()?;
            Ok(value)
        }
    }
    pub fn pump(&self) -> Result<()> {
        let mut message = MSG::default();
        // SAFETY: Only dispatch messages for this thread's private window.
        unsafe {
            for _ in 0..32 {
                if !PeekMessageW(&mut message, Some(self.0), 0, 0, PM_REMOVE).as_bool() {
                    break;
                }
                if message.message == WM_QUIT || message.message == WM_CLOSE {
                    return Err(fail());
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        Fixture::parse().map(|_| ())
    }
    pub fn draw(&self, mut image: lexift_capture::Image) -> Result<()> {
        self.pump()?;
        if (image.width(), image.height(), image.pixels.len()) != (640, 360, 640 * 360 * 4) {
            return Err(fail());
        }
        for pixel in image.pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 640,
                biHeight: -360,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: The buffer is top-down BGRA, the destination is the
        // validated test HWND and the DC is released on every path.
        unsafe {
            let dc = GetDC(Some(self.0));
            if dc.0.is_null() {
                return Err(fail());
            }
            let copied = StretchDIBits(
                dc,
                0,
                50,
                WIDTH,
                540,
                0,
                0,
                640,
                360,
                Some(image.pixels.as_ptr().cast()),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            let flushed = GdiFlush().as_bool();
            if ReleaseDC(Some(self.0), dc) == 0 || copied <= 0 || !flushed {
                return Err(fail());
            }
        }
        Ok(())
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: Only the thread which created this window owns the guard.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
