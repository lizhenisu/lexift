//! Passive first show and native non-client behavior for floating tools.
//! A scalar property and a window subclass have exactly the HWND's lifetime.
//! No callback holds a GPUI borrow or a pointer to application state.
use super::{NativeWindow, WindowRole, check, focus};
use std::io::{Error, ErrorKind, Result};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        },
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetCapture, GetFocus, ReleaseCapture, SetFocus, VK_LBUTTON,
            },
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const PROPERTY: windows_sys::core::PCWSTR = w!("LexiftNext.FloatingRole.v1");
const EDIT: usize = 2;
const BAR: usize = 3;
const MOVE: usize = (SC_MOVE | HTCAPTION) as usize;

pub(super) fn install(hwnd: HWND, role: WindowRole) -> Result<()> {
    let id = match role {
        WindowRole::Translation => EDIT,
        WindowRole::SelectionToolbar => BAR,
        _ => return Ok(()),
    };
    // SAFETY: All operations target the checked HWND on the current thread.
    // The value is a class tag, never dereferenced as a handle or pointer.
    unsafe {
        check(SetWindowSubclass(hwnd, Some(callback), id, 0))?;
        if let Err(error) = check(SetPropW(hwnd, PROPERTY, id as _)) {
            RemoveWindowSubclass(hwnd, Some(callback), id);
            return Err(error);
        }
    }
    Ok(())
}

fn role(hwnd: HWND) -> usize {
    // SAFETY: Only compare the private class tag. A missing tag is zero.
    unsafe { GetPropW(hwnd, PROPERTY) as usize }
}

pub(super) fn passive(hwnd: HWND) -> bool {
    matches!(role(hwnd), EDIT | BAR)
}
pub(super) fn toolbar(hwnd: HWND) -> bool {
    role(hwnd) == BAR
}

impl NativeWindow<'_> {
    /// Set the minimum tracking size in logical units. Native sizing
    /// recalculates this limit at each DPI and clamps to the current work area.
    pub fn configure_translation(&self, min_width_dip: u32, min_height_dip: u32) -> Result<()> {
        if role(self.hwnd) != EDIT {
            return Err(ErrorKind::InvalidInput.into());
        }
        let minimum = pack_size(min_width_dip, min_height_dip)?;
        // SAFETY: Replaces the scalar refdata on the same subclass instance.
        check(unsafe { SetWindowSubclass(self.hwnd, Some(callback), EDIT, minimum) })
    }

    pub fn set_topmost(&self, pinned: bool) -> Result<()> {
        let z = if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
        // SAFETY: The owning UI thread only changes z-order. Never requests focus.
        check(unsafe {
            SetWindowPos(
                self.hwnd,
                z,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
            )
        })
    }

    /// Explicit activation for a manual edit command. Never attach input
    /// queues or override the system's foreground lock.
    pub fn activate_for_edit(&self) -> Result<()> {
        if role(self.hwnd) != EDIT {
            return Err(ErrorKind::InvalidInput.into());
        }
        focus::activate(self.hwnd)?;
        // SAFETY: This HWND is owned by the calling UI thread. Verify both
        // focus and foreground after the potentially reentrant activation.
        unsafe {
            if !self.is_foreground() {
                return Err(ErrorKind::PermissionDenied.into());
            }
            if GetFocus() != self.hwnd {
                SetFocus(self.hwnd);
            }
            if GetFocus() != self.hwnd || !self.is_foreground() {
                return Err(ErrorKind::PermissionDenied.into());
            }
        }
        Ok(())
    }

    /// Call inside a primary-button press on the title drag region only.
    /// Post the system move rather than entering a modal loop inside GPUI.
    pub fn start_drag(&self) -> Result<()> {
        if role(self.hwnd) != EDIT {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut point = POINT::default();
        // SAFETY: A posted message carries coordinates, never a pointer.
        unsafe {
            if !down() {
                return Err(ErrorKind::Interrupted.into());
            }
            check(GetCursorPos(&mut point))?;
            let coords = (point.x as u16 as u32) | ((point.y as u16 as u32) << 16);
            check(PostMessageW(
                self.hwnd,
                WM_SYSCOMMAND,
                MOVE,
                coords as isize,
            ))
        }
    }
}

fn down() -> bool {
    // SAFETY: Only inspect the primary mouse button during explicit dragging.
    unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) < 0 }
}

fn pack_size(w: u32, h: u32) -> Result<usize> {
    if w == 0 || h == 0 || w > u16::MAX.into() || h > u16::MAX.into() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "invalid popup tracking dimensions",
        ));
    }
    Ok((w | (h << 16)) as usize)
}

fn scale(dip: u32, dpi: u32) -> i32 {
    ((u64::from(dip) * u64::from(dpi.max(1)) + 48) / 96).clamp(1, i32::MAX as u64) as i32
}

fn minimum(hwnd: HWND, packed: usize) -> POINT {
    // SAFETY: Monitor information is read into stack storage. Do not
    // retain a display handle across DPI or device changes.
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        let dpi = if dpi == 0 { 96 } else { dpi };
        let mut min = POINT {
            x: scale(packed as u32 & 0xffff, dpi),
            y: scale(packed as u32 >> 16, dpi),
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) != 0 {
            let r = info.rcWork;
            min.x = min.x.min(r.right.saturating_sub(r.left).max(1));
            min.y = min.y.min(r.bottom.saturating_sub(r.top).max(1));
        }
        min
    }
}

fn hit(rect: RECT, dpi: u32, x: i32, y: i32) -> u32 {
    if x < rect.left || x >= rect.right || y < rect.top || y >= rect.bottom {
        return HTNOWHERE;
    }
    let w = rect.right.abs_diff(rect.left);
    let h = rect.bottom.abs_diff(rect.top);
    let band = scale(6, dpi) as u32;
    let a = x.abs_diff(rect.left) < band.min(w / 2);
    let b = rect.right.abs_diff(x) <= band.min(w / 2);
    let c = y.abs_diff(rect.top) < band.min(h / 2);
    let d = rect.bottom.abs_diff(y) <= band.min(h / 2);
    match (a, b, c, d) {
        (true, _, true, _) => HTTOPLEFT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => HTCLIENT,
    }
}

unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    tracking: usize,
) -> LRESULT {
    // SAFETY: Windows calls this procedure on the owning thread. Only the
    // documented WM_GETMINMAXINFO payload is accessed, during that message.
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => {
                return if id == BAR {
                    MA_NOACTIVATE
                } else {
                    MA_ACTIVATE
                } as isize;
            }
            WM_NCCALCSIZE if id == EDIT => return 0,
            WM_GETMINMAXINFO if id == EDIT && tracking != 0 && l != 0 => {
                let info = &mut *(l as *mut MINMAXINFO);
                info.ptMinTrackSize = minimum(hwnd, tracking);
                return 0;
            }
            WM_NCHITTEST if id == EDIT => {
                let mut rect = RECT::default();
                if GetWindowRect(hwnd, &mut rect) != 0 {
                    let x = l as i16 as i32;
                    let y = (l >> 16) as i16 as i32;
                    return hit(rect, GetDpiForWindow(hwnd), x, y) as isize;
                }
            }
            WM_NCLBUTTONDOWN if id == EDIT && (HTLEFT..=HTBOTTOMRIGHT).contains(&(w as u32)) => {
                // GPUI would otherwise turn a resizing press into a regular
                // MouseDown and let a client control consume the native edge.
                return DefWindowProcW(hwnd, msg, w, l);
            }
            WM_SYSCOMMAND if id == EDIT && w == MOVE => {
                if !down() {
                    return 0;
                }
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                if !GetCapture().is_null() {
                    return 0;
                }
            }
            WM_NCDESTROY => {
                super::pointer::window_closed(hwnd);
                RemovePropW(hwnd, PROPERTY);
                RemoveWindowSubclass(hwnd, Some(callback), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eight_edges_keep_the_client_and_signed_monitor_coordinates() {
        let rect = RECT {
            left: -1600,
            top: -880,
            right: -1000,
            bottom: -420,
        };
        for dpi in [96, 120, 144, 192] {
            for (x, y, want) in [
                (-1600, -880, HTTOPLEFT),
                (-1300, -880, HTTOP),
                (-1001, -880, HTTOPRIGHT),
                (-1600, -620, HTLEFT),
                (-1300, -620, HTCLIENT),
                (-1001, -620, HTRIGHT),
                (-1600, -421, HTBOTTOMLEFT),
                (-1300, -421, HTBOTTOM),
                (-1001, -421, HTBOTTOMRIGHT),
                (-1000, -600, HTNOWHERE),
                (-1500, -420, HTNOWHERE),
            ] {
                assert_eq!(hit(rect, dpi, x, y), want);
            }
        }
        assert_eq!(hit(rect, 96, -1593, -600), HTCLIENT);
        assert_eq!(hit(rect, 120, -1593, -600), HTLEFT);
    }
    #[test]
    fn minimums_are_positive_and_scaled_once() {
        assert_eq!(scale(320, 120), 400);
        assert_eq!(scale(321, 96), 321);
        assert!(pack_size(0, 200).is_err());
        assert!(pack_size(100, 65536).is_err());
        assert_eq!(pack_size(320, 180).unwrap(), 320 | (180 << 16));
    }
}
