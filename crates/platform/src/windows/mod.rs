mod accessibility;
mod browser;
pub(crate) mod credentials;
#[cfg(feature = "native-tests")]
mod memory_report;
#[cfg(feature = "native-tests")]
pub use memory_report::{diagnostic_memory, optimize_diagnostic_heap};
mod dismissal;
#[cfg(feature = "native-tests")]
pub(crate) mod fixture;
mod focus;
mod gesture;
mod identity;
mod monitor;
pub mod pictures;
pub(crate) mod pointer;
mod popup;
mod recording;
pub use recording::flush_compositor;
mod shell;
mod startup;
#[cfg(test)]
mod tests;

pub use accessibility::{ProviderBatch, provider_retirements, retire_accessibility};
pub(crate) use browser::open_link;
pub use dismissal::DismissWatcher;
pub use focus::{Foreground, SourceFocus};
pub use identity::{Instance, data_directory};
pub use monitor::enable_per_monitor_dpi;
pub use shell::{NativeShell, PendingHotkey, Shortcut};
pub use startup::Startup;

use std::{
    io::{Error, ErrorKind, Result},
    ptr::null_mut,
};

use raw_window_handle::{HasWindowHandle, RawWindowHandle, WindowHandle};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, RECT, SetLastError},
    Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute},
    System::Threading::{GetCurrentProcessId, GetCurrentThreadId},
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

use crate::{Rect, WindowRole};

const FRAME_ONLY: SET_WINDOW_POS_FLAGS =
    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED | SWP_NOOWNERZORDER;

/// Borrows a top-level HWND owned by the current UI thread. GPUI owns its
/// rendering and lifetime. A stateless UIA cleanup callback belongs to the HWND.
pub struct NativeWindow<'a> {
    hwnd: HWND,
    _owner: WindowHandle<'a>,
}

impl<'a> NativeWindow<'a> {
    /// Borrow an existing window for a single UI update.
    pub fn from_window(owner: &'a (impl HasWindowHandle + ?Sized)) -> Result<Self> {
        let handle = owner.window_handle().map_err(Error::other)?;
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "expected a Win32 window",
            ));
        };
        let hwnd = win32.hwnd.get() as HWND;
        let mut process = 0;
        // SAFETY: GetWindowThreadProcessId verifies the borrowed handle and
        // writes to a local process ID. No API retains the output pointer.
        unsafe {
            let thread = GetWindowThreadProcessId(hwnd, &mut process);
            if thread != GetCurrentThreadId() || process != GetCurrentProcessId() {
                return Err(Error::new(
                    ErrorKind::PermissionDenied,
                    "wrong window owner",
                ));
            }
        }
        let window = Self {
            hwnd,
            _owner: handle,
        };
        if window.style(GWL_STYLE)? & WS_CHILD != 0 {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "expected a top-level window",
            ));
        }
        Ok(window)
    }

    /// Establish shell and input behavior *before* the first visible frame.
    /// Create the backend window with both `show` and `focus` disabled. If this
    /// fails, retire the still-hidden window rather than displaying it.
    pub fn prepare(owner: &'a (impl HasWindowHandle + ?Sized), role: WindowRole) -> Result<Self> {
        let window = Self::from_window(owner)?;
        let style = window.style(GWL_STYLE)?;
        if style & WS_VISIBLE != 0 {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "window already visible",
            ));
        }

        accessibility::install(window.hwnd)?;
        popup::install(window.hwnd, role)?;
        if matches!(
            role,
            WindowRole::RecordingPreview | WindowRole::VideoEditor | WindowRole::ImageEditor
        ) {
            gesture::install(window.hwnd)?;
        }
        let extended = window.style(GWL_EXSTYLE)?;
        let (style, extended) = role_styles(role, style, extended);
        window.set_style(GWL_STYLE, style)?;
        window.set_style(GWL_EXSTYLE, extended)?;
        let z_order = if role.taskbar() {
            HWND_NOTOPMOST
        } else {
            HWND_TOPMOST
        };
        // SAFETY: This HWND belongs to the calling UI thread. SWP_NOACTIVATE
        // leaves focus untouched, even when moving the hidden surface to the top.
        unsafe {
            check(SetWindowPos(window.hwnd, z_order, 0, 0, 0, 0, FRAME_ONLY))?;
            if role == WindowRole::Overlay {
                // Windows 11 may round a full-screen canvas. Older systems do
                // not implement this cosmetic attribute and are already square.
                let preference = DWMWCP_DONOTROUND;
                DwmSetWindowAttribute(
                    window.hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    (&raw const preference).cast(),
                    size_of_val(&preference) as u32,
                );
            }
        }
        Ok(window)
    }

    /// Reveal a prepainted member of a multi-monitor overlay. Another member
    /// owns keyboard focus, and a click may activate this one later.
    pub fn reveal_passive(&self) -> Result<()> {
        // SAFETY: Only the owning UI thread shows its prepared window.
        check(unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        })
    }

    /// Show at the prepared location. A hint or a click-through surface never
    /// requests focus. Active windows request focus once, respecting OS refusal.
    pub fn show(&self) -> Result<()> {
        let activate = !popup::passive(self.hwnd)
            && self.style(GWL_EXSTYLE)? & (WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) == 0;
        // SAFETY: This is a temporary borrow on the owning UI thread. Keep
        // showing separate from activation, including the process's first HWND.
        unsafe {
            if activate && IsIconic(self.hwnd) != 0 {
                // A visible minimized window is still iconic after SWP_SHOWWINDOW.
                // Restore the user's saved placement before requesting activation.
                ShowWindow(self.hwnd, SW_RESTORE);
            }
            check(SetWindowPos(
                self.hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ))?;
        }
        if activate {
            focus::activate(self.hwnd)?;
        }
        Ok(())
    }

    /// Move and resize using physical outer bounds. On a DPI transition the
    /// backend handles WM_DPICHANGED synchronously and may accept a suggested
    /// rectangle. Reapply the requested bounds once at the destination DPI.
    pub fn place(&self, rect: Rect) -> Result<()> {
        if rect.width() <= 0
            || rect.height() <= 0
            || rect.x().checked_add(rect.width()).is_none()
            || rect.y().checked_add(rect.height()).is_none()
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "invalid window dimensions",
            ));
        }
        let before = self.dpi()?;
        let place = || {
            // SAFETY: The borrowed HWND is on its owner thread, dimensions are
            // positive, and SWP_NOZORDER makes the insert-after handle unused.
            unsafe {
                check(SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    rect.x(),
                    rect.y(),
                    rect.width(),
                    rect.height(),
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                ))
            }
        };
        place()?;
        if self.dpi()? != before && self.bounds()? != rect {
            place()?;
        }
        Ok(())
    }

    pub fn bounds(&self) -> Result<Rect> {
        let mut rect = RECT::default();
        // SAFETY: GetWindowRect writes a single RECT to the local value.
        check(unsafe { GetWindowRect(self.hwnd, &mut rect) })?;
        rect.try_into()
    }

    pub fn dpi(&self) -> Result<u32> {
        // SAFETY: GetDpiForWindow validates the borrowed HWND.
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        if dpi == 0 {
            Err(Error::other("window DPI unavailable"))
        } else {
            Ok(dpi)
        }
    }

    pub fn step_pointer(&self, dx: i32, dy: i32) -> Result<()> {
        if !self.is_foreground() || dx.unsigned_abs().saturating_add(dy.unsigned_abs()) != 1 {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let (x, y) = crate::Monitor::cursor_position()?;
        // SAFETY: A single explicit WASD gesture, only in our active surface.
        check(unsafe { SetCursorPos(x.saturating_add(dx), y.saturating_add(dy)) })
    }

    pub fn is_foreground(&self) -> bool {
        // SAFETY: GetForegroundWindow does not transfer ownership.
        unsafe { GetForegroundWindow() == self.hwnd }
    }

    /// Exclude from supported Windows capture paths. A successful API call is
    /// not proof of pixel exclusion; the capture fixture checks actual output.
    pub fn set_capture_exclusion(&self, exclude: bool) -> Result<()> {
        let affinity = if exclude {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        // SAFETY: from_window checks this is an owned top-level HWND.
        check(unsafe { SetWindowDisplayAffinity(self.hwnd, affinity) })
    }

    pub fn excluded_from_capture(&self) -> bool {
        let mut value = 0;
        // SAFETY: Owned top-level HWND, output space for one affinity value.
        unsafe {
            GetWindowDisplayAffinity(self.hwnd, &mut value) != 0 && value == WDA_EXCLUDEFROMCAPTURE
        }
    }
    /// Revalidate an ongoing local button gesture, never start one from here.
    pub fn holding_primary(&self) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        // SAFETY: Scalar state of one mouse button, only while this HWND has focus.
        self.is_foreground() && unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) < 0 }
    }

    /// Switch the GPUI drawing surface between interactive and pass-through.
    /// A layered transparent window passes input across process boundaries;
    /// returning HTTRANSPARENT alone only forwards it within the same thread.
    pub fn set_passthrough(&self, enabled: bool) -> Result<()> {
        let original = self.style(GWL_EXSTYLE)?;
        let flags = WS_EX_LAYERED | WS_EX_TRANSPARENT;
        if (original & WS_EX_TRANSPARENT != 0) == enabled {
            return Ok(());
        }
        let next = if enabled {
            original | flags
        } else {
            original & !flags
        };
        self.set_style(GWL_EXSTYLE, next)?;
        let apply = || {
            // SAFETY: The styles apply to our top-level HWND only. Keep opacity
            // at 255 so the compositor retains the renderer's per-pixel alpha.
            unsafe {
                if enabled {
                    check(SetLayeredWindowAttributes(self.hwnd, 0, 255, LWA_ALPHA))?;
                }
                check(SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    FRAME_ONLY | SWP_NOZORDER,
                ))
            }
        };
        if let Err(error) = apply() {
            self.set_style(GWL_EXSTYLE, original)?;
            return Err(error);
        }
        Ok(())
    }

    fn style(&self, index: WINDOW_LONG_PTR_INDEX) -> Result<u32> {
        // SAFETY: GWL_STYLE and GWL_EXSTYLE are 32-bit even on 64-bit Windows.
        style_call(|| unsafe { GetWindowLongW(self.hwnd, index) })
    }

    fn set_style(&self, index: WINDOW_LONG_PTR_INDEX, value: u32) -> Result<()> {
        // SAFETY: Only the owning UI thread changes its own 32-bit styles.
        style_call(|| unsafe { SetWindowLongW(self.hwnd, index, value as i32) })?;
        Ok(())
    }
}

fn role_styles(role: WindowRole, style: u32, extended: u32) -> (u32, u32) {
    let extended = extended & !(WS_EX_APPWINDOW | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
    if role.taskbar() {
        return (style, extended | WS_EX_APPWINDOW);
    }
    // Preserve the backend's DirectComposition (NOREDIRECTIONBITMAP) choice.
    let style = (style & !WS_OVERLAPPEDWINDOW) | WS_POPUP;
    let style = if role.resizable_popup() {
        style | WS_THICKFRAME
    } else {
        style
    };
    let mut extended = extended | WS_EX_TOOLWINDOW;
    if role.passive() {
        extended |= WS_EX_NOACTIVATE;
    }
    (style, extended)
}

// A zero window style can mean either success or failure, so capture last
// error immediately, without an intervening API call.
fn style_call(call: impl FnOnce() -> i32) -> Result<u32> {
    // SAFETY: Last-error state is local to this thread.
    unsafe { SetLastError(0) };
    let value = call();
    if value == 0 {
        // SAFETY: Read the calling thread's last-error state.
        let code = unsafe { GetLastError() };
        if code != 0 {
            return Err(Error::from_raw_os_error(code as i32));
        }
    }
    Ok(value as u32)
}

/// Offer inactive pages of this process to Windows, once after actual graphics
/// teardown. This does not free live allocations and is never a leak test.
pub fn release_idle_pages() -> Result<()> {
    use windows_sys::Win32::System::{
        ProcessStatus::K32EmptyWorkingSet, Threading::GetCurrentProcess,
    };
    // SAFETY: The pseudo-handle refers only to the calling process and must
    // not be closed. Neither an external process nor any memory is inspected.
    unsafe { check(K32EmptyWorkingSet(GetCurrentProcess())) }
}

fn check(success: i32) -> Result<()> {
    if success == 0 {
        Err(Error::last_os_error())
    } else {
        Ok(())
    }
}
