mod source;
pub use source::SourceFocus;

use std::{
    io::{Error, ErrorKind, Result},
    num::NonZeroIsize,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::IsWindowEnabled,
        WindowsAndMessaging::{
            GW_HWNDNEXT, GWL_EXSTYLE, GetForegroundWindow, GetWindow, GetWindowLongW,
            GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
            WS_EX_TOPMOST,
        },
    },
};

use super::NativeWindow;

/// Non-owning identity of the original keyboard target. No process or window
/// is kept alive. All fields are rechecked immediately before a focus handoff.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Foreground {
    hwnd: NonZeroIsize,
    process: u32,
    thread: u32,
}

impl Foreground {
    /// Return the captured identity, never the current foreground's contents.
    pub(crate) fn identity(self) -> (isize, u32, u32) {
        (self.hwnd.get(), self.process, self.thread)
    }

    /// Sample before creating a transient window. Windows may briefly have no
    /// foreground window while switching applications.
    pub fn capture() -> Option<Self> {
        // SAFETY: GetForegroundWindow has no arguments and transfers no ownership.
        Self::read(unsafe { GetForegroundWindow() })
    }

    fn read(hwnd: HWND) -> Option<Self> {
        let hwnd = NonZeroIsize::new(hwnd as isize)?;
        let mut process = 0;
        // SAFETY: The system validates the handle and writes the process ID
        // through a pointer that remains valid for this call.
        let thread = unsafe { GetWindowThreadProcessId(hwnd.get() as HWND, &mut process) };
        (thread != 0 && process != 0).then_some(Self {
            hwnd,
            process,
            thread,
        })
    }

    /// Obtain a comparable identity for an owned window without taking focus.
    pub fn of_window(window: &NativeWindow<'_>) -> Option<Self> {
        Self::read(window.hwnd)
    }

    /// Return indices of the application's visible pinned windows below the
    /// restored topmost source, from back to front. No title, class, process
    /// or content of a window outside the supplied set is collected.
    pub fn covered_pins(self, candidates: &[Self]) -> Vec<usize> {
        let mut order = Vec::new();
        if candidates.is_empty() || Self::capture() != Some(self) {
            return order;
        }
        let mut hwnd = self.hwnd.get() as HWND;
        // SAFETY: Read-only z-order queries. The walk is bounded even if
        // Windows concurrently changes the order or removes an HWND.
        unsafe {
            if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 {
                return order;
            }
            for _ in 0..1024 {
                hwnd = GetWindow(hwnd, GW_HWNDNEXT);
                if hwnd.is_null() || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 {
                    break;
                }
                if let Some(i) = candidates
                    .iter()
                    .position(|id| id.hwnd.get() == hwnd as isize)
                    && candidates[i].process == std::process::id()
                    && Self::read(hwnd) == Some(candidates[i])
                    && IsWindowVisible(hwnd) != 0
                    && IsIconic(hwnd) == 0
                    && !order.contains(&i)
                {
                    order.push(i);
                    if order.len() == candidates.len() {
                        break;
                    }
                }
            }
        }
        order.reverse();
        order
    }

    /// Use on keyboard dismissal, before destroying the current window.
    /// Returns false if another app has focus or the original target retired.
    pub fn restore_if_owned(self, current: &NativeWindow<'_>) -> Result<bool> {
        let target = self.hwnd.get() as HWND;
        if current.hwnd == target || Self::read(target) != Some(self) {
            return Ok(false);
        }
        // SAFETY: The system validates this non-owning HWND on every call.
        let available = unsafe {
            IsWindowVisible(target) != 0 && IsIconic(target) == 0 && IsWindowEnabled(target) != 0
        };
        if !available || !current.is_foreground() {
            return Ok(false);
        }
        activate(target)?;
        Ok(true)
    }
}

/// Honor foreground lock. Never inject input or retry after focus has changed.
pub(super) fn activate(hwnd: HWND) -> Result<()> {
    // SAFETY: The system validates hwnd. These calls transfer no ownership.
    if unsafe { GetForegroundWindow() == hwnd || SetForegroundWindow(hwnd) != 0 } {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::PermissionDenied,
            "foreground request denied",
        ))
    }
}
