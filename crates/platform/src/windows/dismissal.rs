use super::{
    NativeWindow,
    pointer::{self, Interest, Listener, Transition},
    popup,
};
use crate::DismissReason;
use async_channel::{Receiver, bounded};
use std::io::{ErrorKind, Result};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    System::Threading::GetCurrentProcessId,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

/// A one-shot observation tied to an unpinned floating window. Retain it for
/// the lifetime of that role only. Dropping it also cancels queued notifications.
pub struct DismissWatcher {
    events: Receiver<DismissReason>,
    opacity: Receiver<u8>,
    _input: Listener,
}
impl DismissWatcher {
    /// The toolbar starts fully opaque. Motion notifications are coalesced
    /// and sampled only while a toolbar exists, without periodic polling.
    pub fn opacity(&self) -> Receiver<u8> {
        self.opacity.clone()
    }
    pub fn events(&self) -> Receiver<DismissReason> {
        self.events.clone()
    }
}
impl Drop for DismissWatcher {
    fn drop(&mut self) {
        self.events.close();
        self.opacity.close();
        while self.opacity.try_recv().is_ok() {}
        while self.events.try_recv().is_ok() {}
    }
}

fn fade(hwnd: HWND) -> Option<u8> {
    let mut pt = POINT::default();
    let mut rect = RECT::default();
    // SAFETY: Query only the physical position and this toolbar's bounds.
    unsafe {
        if GetCursorPos(&mut pt) == 0 || GetWindowRect(hwnd, &mut rect) == 0 {
            return None;
        }
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0 {
            return None;
        }
        Some(crate::selection::toolbar_opacity(
            rect.try_into().ok()?,
            (pt.x, pt.y),
            dpi,
        ))
    }
}

struct Track {
    initial: isize,
    entered: bool,
}
impl Track {
    fn changed(&mut self, window: isize, inside: bool) -> bool {
        if inside {
            self.entered = true;
            return false;
        }
        window != 0 && (self.entered || self.initial != window)
    }
}

fn related(owner: HWND, target: HWND) -> bool {
    if target.is_null() {
        return false;
    }
    if target == owner {
        return true;
    }
    // SAFETY: Resolve only scalar identities and native class names in
    // this process. Never query a foreign title, document, or UI tree.
    unsafe {
        let mut pid = 0;
        if GetWindowThreadProcessId(target, &mut pid) == 0 || pid != GetCurrentProcessId() {
            return false;
        }
        if GetAncestor(target, GA_ROOTOWNER) == owner {
            return true;
        }
        let mut class = [0_u16; 48];
        let len = GetClassNameW(target, class.as_mut_ptr(), class.len() as i32);
        len > 0
            && ["#32768", "ComboLBox"].iter().any(|name| {
                class[..len as usize]
                    .iter()
                    .copied()
                    .eq(name.encode_utf16())
            })
    }
}

fn outside(hwnd: HWND, point: (i32, i32)) -> bool {
    let target = pointer::window_at(point);
    if related(hwnd, target) {
        return false;
    }
    let mut rect = RECT::default();
    // SAFETY: A stale HWND produces no dismissal. Always test the current
    // bounds rather than those at the time the popup was created.
    unsafe {
        GetWindowRect(hwnd, &mut rect) != 0
            && (point.0 < rect.left
                || point.0 >= rect.right
                || point.1 < rect.top
                || point.1 >= rect.bottom)
    }
}

impl NativeWindow<'_> {
    pub fn watch_dismissal(&self) -> Result<DismissWatcher> {
        if !popup::passive(self.hwnd) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let (send, events) = bounded(1);
        let (alpha, opacity) = bounded(1);
        let mut opacity_before = 255;
        let owner = self.hwnd as isize;
        // SAFETY: Observe only the foreground identity already present.
        let mut track = Track {
            initial: unsafe { GetForegroundWindow() } as isize,
            entered: false,
        };
        let interest = if popup::toolbar(self.hwnd) {
            Interest::Toolbar
        } else {
            Interest::Dismiss
        };
        let listener = Listener::start(interest, move |event| {
            let hwnd = owner as HWND;
            if !popup::passive(hwnd) {
                return false;
            }
            let cause = match event {
                Transition::Motion => {
                    let Some(level) = fade(hwnd) else {
                        return true;
                    };
                    if level != opacity_before {
                        let _ = alpha.force_send(level);
                        opacity_before = level;
                    }
                    if level > 0 {
                        return true;
                    }
                    DismissReason::PointerOutside
                }
                Transition::Press { point, .. } if outside(hwnd, point) => {
                    DismissReason::PointerOutside
                }
                Transition::Foreground(target)
                    if track.changed(target, related(hwnd, target as HWND)) =>
                {
                    DismissReason::ForegroundChanged
                }
                _ => return true,
            };
            let _ = send.try_send(cause);
            false
        })?;
        listener.tie_to(self.hwnd);
        Ok(DismissWatcher {
            events,
            opacity,
            _input: listener,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignore_initial_foreground_and_owned_menus_until_first_external_change() {
        let mut t = Track {
            initial: 7,
            entered: false,
        };
        assert!(!t.changed(7, false));
        assert!(!t.changed(0, false));
        assert!(!t.changed(2, true));
        assert!(!t.changed(3, true));
        assert!(t.changed(7, false));
        let mut passive = Track {
            initial: 7,
            entered: false,
        };
        assert!(passive.changed(4, false));
    }
}
