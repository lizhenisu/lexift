//! Passive first show and native non-client behavior for floating tools.
//! A scalar property and a window subclass have exactly the HWND's lifetime.
//! No callback holds a GPUI borrow or a pointer to application state.
use super::{NativeWindow, WindowRole, check, focus};
use std::cell::Cell;
use std::io::{Error, ErrorKind, Result};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        },
        UI::{
            Controls::WM_MOUSELEAVE,
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetCapture, GetFocus, MOD_NOREPEAT, RegisterHotKey,
                ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
                UnregisterHotKey, VK_ESCAPE, VK_LBUTTON,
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
const HISTORY: usize = 4;
const MOVABLE: usize = 5;
const ANNOTATION: usize = 6;
const HISTORY_ESCAPE: i32 = 0x4C58;
const MOVE: usize = (SC_MOVE | HTCAPTION) as usize;

pub(super) fn install(hwnd: HWND, role: WindowRole) -> Result<()> {
    let id = match role {
        WindowRole::Translation | WindowRole::TextPin => EDIT,
        WindowRole::SelectionToolbar => BAR,
        WindowRole::AnnotationToolbar => ANNOTATION,
        WindowRole::ClipboardHistory => HISTORY,
        WindowRole::Overlay | WindowRole::PinMenu => MOVABLE,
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
    matches!(role(hwnd), EDIT | BAR | HISTORY)
}
pub(super) fn toolbar(hwnd: HWND) -> bool {
    role(hwnd) == BAR
}
pub(super) fn annotation(hwnd: HWND) -> bool {
    role(hwnd) == ANNOTATION
}

impl NativeWindow<'_> {
    /// Unlike the translation surface this popup must never become the
    /// destination of the user's next paste, including after resizing.
    pub fn configure_history(&self, min_width_dip: u32, min_height_dip: u32) -> Result<()> {
        if role(self.hwnd) != HISTORY {
            return Err(ErrorKind::InvalidInput.into());
        }
        let minimum = pack_size(min_width_dip, min_height_dip)?;
        // SAFETY: Replace only this subclass's two packed scalar minimums.
        check(unsafe { SetWindowSubclass(self.hwnd, Some(callback), HISTORY, minimum) })?;
        self.set_history_pinned(false)
    }

    pub fn set_history_pinned(&self, pinned: bool) -> Result<()> {
        if role(self.hwnd) != HISTORY {
            return Err(ErrorKind::InvalidInput.into());
        }
        disarm_escape(self.hwnd);
        let source = if pinned {
            None
        } else {
            focus::Foreground::capture()
        };
        ESCAPE_SCOPE.with(|state| state.set(source.map(|owner| (self.hwnd, owner, false))));
        self.set_topmost(true)
    }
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
        if !matches!(role(self.hwnd), EDIT | ANNOTATION) {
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
        if role(self.hwnd) == HISTORY {
            return begin_passive_drag(self.hwnd, HTCAPTION, 0);
        }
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

// Both scopes have at most one owner on the UI thread. Copy the state out
// before any reentrant native call, and clear it on capture or HWND loss.
#[derive(Clone, Copy)]
struct Drag {
    hwnd: HWND,
    start: RECT,
    pointer: POINT,
    edge: u32,
    min: POINT,
}
thread_local! {
    static DRAG:Cell<Option<Drag>>=const{Cell::new(None)};
    static ESCAPE_SCOPE:Cell<Option<(HWND,focus::Foreground,bool)>>=const{Cell::new(None)};
}

fn begin_passive_drag(hwnd: HWND, edge: u32, tracking: usize) -> Result<()> {
    if !down() {
        return Err(ErrorKind::Interrupted.into());
    }
    let mut start = RECT::default();
    let mut pointer = POINT::default();
    // SAFETY: Called on a verified press on the owner thread. The history
    // stays WS_EX_NOACTIVATE and a different capture owner is never displaced.
    unsafe {
        check(GetWindowRect(hwnd, &mut start))?;
        check(GetCursorPos(&mut pointer))?;
        if !GetCapture().is_null() && GetCapture() != hwnd {
            return Err(ErrorKind::Interrupted.into());
        }
        SetCapture(hwnd);
        if GetCapture() != hwnd {
            return Err(ErrorKind::Interrupted.into());
        }
    }
    let min = minimum(hwnd, tracking);
    DRAG.with(|s| {
        s.set(Some(Drag {
            hwnd,
            start,
            pointer,
            edge,
            min,
        }))
    });
    Ok(())
}

fn adjusted(mut r: RECT, edge: u32, min: POINT, dx: i32, dy: i32) -> RECT {
    if edge == HTCAPTION {
        r.left = r.left.saturating_add(dx);
        r.right = r.right.saturating_add(dx);
        r.top = r.top.saturating_add(dy);
        r.bottom = r.bottom.saturating_add(dy);
    } else {
        if matches!(edge, HTLEFT | HTTOPLEFT | HTBOTTOMLEFT) {
            r.left = r.left.saturating_add(dx).min(r.right.saturating_sub(min.x));
        }
        if matches!(edge, HTRIGHT | HTTOPRIGHT | HTBOTTOMRIGHT) {
            r.right = r.right.saturating_add(dx).max(r.left.saturating_add(min.x));
        }
        if matches!(edge, HTTOP | HTTOPLEFT | HTTOPRIGHT) {
            r.top = r.top.saturating_add(dy).min(r.bottom.saturating_sub(min.y));
        }
        if matches!(edge, HTBOTTOM | HTBOTTOMLEFT | HTBOTTOMRIGHT) {
            r.bottom = r.bottom.saturating_add(dy).max(r.top.saturating_add(min.y));
        }
    }
    r
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Motion {
    Move,
    Release,
    Abort,
}

fn message_point(value: u32) -> POINT {
    POINT {
        x: value as i16 as i32,
        y: (value >> 16) as i16 as i32,
    }
}

fn motion(hwnd: HWND, phase: Motion) {
    let Some(drag) = DRAG
        .try_with(Cell::get)
        .ok()
        .flatten()
        .filter(|d| d.hwnd == hwnd)
    else {
        return;
    };
    // SAFETY: Same-thread scalar operations on the current capture owner.
    unsafe {
        let captured = GetCapture() == hwnd;
        if phase != Motion::Move || !captured {
            let _ = DRAG.try_with(|state| state.set(None));
        }
        if !captured {
            return;
        }
        if phase == Motion::Abort {
            ReleaseCapture();
            return;
        }
        // WM_MOUSEMOVE can be coalesced while resizing a GPU surface. On
        // button release use the position at that message, even if the user
        // has already moved away and the asynchronous button state is up.
        let p = message_point(GetMessagePos());
        let r = adjusted(
            drag.start,
            drag.edge,
            drag.min,
            p.x.saturating_sub(drag.pointer.x),
            p.y.saturating_sub(drag.pointer.y),
        );
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            r.left,
            r.top,
            r.right.saturating_sub(r.left),
            r.bottom.saturating_sub(r.top),
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
        );
        if phase == Motion::Release && GetCapture() == hwnd {
            ReleaseCapture();
        }
    }
}

fn disarm_escape(hwnd: HWND) {
    if let Ok(Some((owner, source, true))) = ESCAPE_SCOPE.try_with(Cell::get)
        && owner == hwnd
    {
        let _ = ESCAPE_SCOPE.try_with(|s| s.set(Some((hwnd, source, false))));
        // SAFETY: This registration belongs only to this window.
        unsafe {
            UnregisterHotKey(hwnd, HISTORY_ESCAPE);
        }
    }
}
fn hover_escape(hwnd: HWND, close: bool) {
    let Ok(Some((owner, source, armed))) = ESCAPE_SCOPE.try_with(Cell::get) else {
        return;
    };
    if owner != hwnd {
        return;
    }
    let mut cursor = POINT::default();
    // SAFETY: Check only the source foreground identity and the physical
    // pointer. No keyboard hook. Escape is scoped to this unpinned hover.
    unsafe {
        if focus::Foreground::capture() != Some(source)
            || GetCursorPos(&mut cursor) == 0
            || WindowFromPoint(cursor) != hwnd
        {
            disarm_escape(hwnd);
            return;
        }
        if close && armed {
            disarm_escape(hwnd);
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        } else if !close && !armed {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            if TrackMouseEvent(&mut track) != 0
                && RegisterHotKey(hwnd, HISTORY_ESCAPE, MOD_NOREPEAT, u32::from(VK_ESCAPE)) != 0
            {
                let _ = ESCAPE_SCOPE.try_with(|s| s.set(Some((hwnd, source, true))));
            }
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
            WM_MOUSEACTIVATE if id != MOVABLE => {
                return if matches!(id, BAR | HISTORY | ANNOTATION) {
                    MA_NOACTIVATE
                } else {
                    MA_ACTIVATE
                } as isize;
            }
            WM_NCCALCSIZE if matches!(id, EDIT | HISTORY) => return 0,
            WM_GETMINMAXINFO if matches!(id, EDIT | HISTORY) && tracking != 0 && l != 0 => {
                let info = &mut *(l as *mut MINMAXINFO);
                info.ptMinTrackSize = minimum(hwnd, tracking);
                return 0;
            }
            WM_NCHITTEST if matches!(id, EDIT | HISTORY) => {
                let mut rect = RECT::default();
                if GetWindowRect(hwnd, &mut rect) != 0 {
                    let x = l as i16 as i32;
                    let y = (l >> 16) as i16 as i32;
                    return hit(rect, GetDpiForWindow(hwnd), x, y) as isize;
                }
            }
            WM_MOUSEMOVE if id == HISTORY => {
                // MK_LBUTTON describes this queued message. GetAsyncKeyState
                // can already reflect a later release while processing it.
                motion(
                    hwnd,
                    if w & 1 != 0 {
                        Motion::Move
                    } else {
                        Motion::Abort
                    },
                );
                hover_escape(hwnd, false);
            }
            WM_MOUSELEAVE if id == HISTORY => disarm_escape(hwnd),
            WM_HOTKEY if id == HISTORY && w == HISTORY_ESCAPE as usize => {
                hover_escape(hwnd, true);
                return 0;
            }
            WM_LBUTTONUP if id == HISTORY => motion(hwnd, Motion::Release),
            WM_CAPTURECHANGED | WM_CANCELMODE if id == HISTORY => motion(hwnd, Motion::Abort),
            WM_NCLBUTTONDOWN if id == HISTORY && (HTLEFT..=HTBOTTOMRIGHT).contains(&(w as u32)) => {
                let _ = begin_passive_drag(hwnd, w as u32, tracking);
                return 0;
            }
            WM_NCLBUTTONDOWN if id == EDIT && (HTLEFT..=HTBOTTOMRIGHT).contains(&(w as u32)) => {
                // GPUI would otherwise turn a resizing press into a regular
                // MouseDown and let a client control consume the native edge.
                return DefWindowProcW(hwnd, msg, w, l);
            }
            WM_SYSCOMMAND if matches!(id, EDIT | MOVABLE | ANNOTATION) && w == MOVE => {
                // The GPUI press handler has returned. Release only this HWND's
                // client capture before handing the caption drag to Windows.
                if !down() {
                    return 0;
                }
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                if !GetCapture().is_null() {
                    return 0;
                }
                if matches!(id, MOVABLE | ANNOTATION) {
                    return DefWindowProcW(hwnd, msg, w, l);
                }
            }
            WM_NCDESTROY => {
                if id == HISTORY {
                    motion(hwnd, Motion::Abort);
                    disarm_escape(hwnd);
                    let _ = ESCAPE_SCOPE.try_with(|s| {
                        if s.get().is_some_and(|(owner, _, _)| owner == hwnd) {
                            s.set(None)
                        }
                    });
                }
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
    fn release_position_is_signed_and_independent_of_live_pointer() {
        for (x, y) in [(-1920, -800), (-1, 137), (90, -1024), (1919, 1079)] {
            let packed = (x as u16 as u32) | ((y as u16 as u32) << 16);
            let value = message_point(packed);
            assert_eq!((value.x, value.y), (x, y));
        }
    }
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
    fn passive_history_drag_uses_physical_deltas_and_clamps_each_side() {
        let r = RECT {
            left: -500,
            top: -400,
            right: -80,
            bottom: 20,
        };
        let min = POINT { x: 340, y: 300 };
        let moved = adjusted(r, HTCAPTION, min, 42, -31);
        assert_eq!(
            (moved.left, moved.top, moved.right, moved.bottom),
            (-458, -431, -38, -11)
        );
        for edge in [
            HTLEFT,
            HTTOPLEFT,
            HTTOP,
            HTTOPRIGHT,
            HTRIGHT,
            HTBOTTOMRIGHT,
            HTBOTTOM,
            HTBOTTOMLEFT,
        ] {
            let dx = if matches!(edge, HTLEFT | HTTOPLEFT | HTBOTTOMLEFT) {
                2000
            } else {
                -2000
            };
            let dy = if matches!(edge, HTTOP | HTTOPLEFT | HTTOPRIGHT) {
                2000
            } else {
                -2000
            };
            let after = adjusted(r, edge, min, dx, dy);
            assert_eq!(
                after.right - after.left,
                if matches!(edge, HTTOP | HTBOTTOM) {
                    420
                } else {
                    340
                }
            );
            assert_eq!(
                after.bottom - after.top,
                if matches!(edge, HTLEFT | HTRIGHT) {
                    420
                } else {
                    300
                }
            );
        }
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
