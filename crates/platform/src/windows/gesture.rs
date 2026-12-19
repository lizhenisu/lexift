//! One scalar of gesture state per document HWND. Update before GPUI handles
//! release because its normal ReleaseCapture sends a nested WM_CAPTURECHANGED.
use super::{NativeWindow, check};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetPropW, RemovePropW, SetPropW, WM_CANCELMODE, WM_CAPTURECHANGED, WM_KILLFOCUS,
            WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCDESTROY,
        },
    },
};
const DRAG: usize = 1;
const STATE: windows_sys::core::PCWSTR = windows_sys::core::w!("LexiftNext.DocumentGesture.v1");
const IDLE: usize = 1;
const PRESSED: usize = 2;
const CANCELLED: usize = 3;

pub(super) fn install(hwnd: HWND) -> std::io::Result<()> {
    // SAFETY: Called on the UI thread before revealing its verified HWND.
    unsafe {
        check(SetWindowSubclass(hwnd, Some(track), DRAG, 0))?;
        if let Err(e) = check(SetPropW(hwnd, STATE, IDLE as _)) {
            RemoveWindowSubclass(hwnd, Some(track), DRAG);
            return Err(e);
        }
    }
    Ok(())
}

impl NativeWindow<'_> {
    /// True after the current document gesture lost its capture. An eventual
    /// stale left-up cannot clear this, only a fresh press can begin a new drag.
    pub fn drag_cancelled(&self) -> bool {
        // SAFETY: The property contains only a scalar, never a pointer.
        unsafe { GetPropW(self.hwnd, STATE) as usize == CANCELLED }
    }
}

unsafe extern "system" fn track(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: Read only our per-window scalar on gesture messages.
    if !matches!(
        message,
        WM_NCDESTROY
            | WM_LBUTTONDOWN
            | WM_LBUTTONDBLCLK
            | WM_LBUTTONUP
            | WM_CAPTURECHANGED
            | WM_CANCELMODE
            | WM_KILLFOCUS
    ) {
        return unsafe { DefSubclassProc(hwnd, message, w, l) };
    }
    let state = unsafe { GetPropW(hwnd, STATE) } as usize;
    let next = match message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => PRESSED,
        WM_LBUTTONUP if state == PRESSED => IDLE,
        WM_CAPTURECHANGED | WM_CANCELMODE | WM_KILLFOCUS if state == PRESSED => CANCELLED,
        _ => state,
    };
    // SAFETY: DefSubclassProc forwards every message exactly once. The same
    // callback and ID update only our scalar on this particular window.
    unsafe {
        if message == WM_NCDESTROY {
            RemovePropW(hwnd, STATE);
            RemoveWindowSubclass(hwnd, Some(track), id);
        } else if next != state {
            SetPropW(hwnd, STATE, next as _);
        }
        DefSubclassProc(hwnd, message, w, l)
    }
}
