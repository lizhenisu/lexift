//! Never open a desktop DC in a native test. Only the full-size test client
//! windows on the configured displays may be used as BitBlt sources.
use crate::{Monitor, Rect};
use std::{
    io::{ErrorKind, Result},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT, WAIT_TIMEOUT},
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        Gdi::ClientToScreen,
    },
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    UI::WindowsAndMessaging::*,
};

struct Session {
    pid: u32,
    process: OwnedHandle,
    windows: Vec<isize>,
}

static AUTH: OnceLock<Session> = OnceLock::new();
fn reject<T>() -> Result<T> {
    Err(ErrorKind::PermissionDenied.into())
}

pub fn restrict_desktop_for_test(pid: u32, windows: &[isize]) -> Result<()> {
    if pid == 0 || windows.is_empty() || windows.len() > super::MAX_DISPLAYS || windows.contains(&0)
    {
        return reject();
    }
    // SAFETY: The process handle is for exit checks only.
    let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if raw.is_null() {
        return reject();
    }
    let session = Session {
        pid,
        windows: windows.to_owned(),
        // SAFETY: New sole owner until this dedicated test process exits.
        process: unsafe { OwnedHandle::from_raw_handle(raw) },
    };
    // SAFETY: No title, document or other window contents are obtained.
    for &handle in windows {
        let mut actual = 0;
        if unsafe { GetWindowThreadProcessId(handle as HWND, &mut actual) } == 0 || actual != pid {
            return reject();
        }
    }
    AUTH.set(session)
        .map_err(|_| ErrorKind::AlreadyExists.into())
}

fn visible(hwnd: HWND) -> bool {
    // SAFETY: Only scalar visibility information for occlusion checks.
    unsafe {
        let mut cloaked = 0u32;
        IsWindowVisible(hwnd) != 0
            && IsIconic(hwnd) == 0
            && (DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            ) < 0
                || cloaked == 0)
    }
}

thread_local! {
    static REFRESH: std::cell::RefCell<Vec<isize>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Only a refresh of this exact set of app-owned, excluded surfaces may
/// keep them above a fixture. The source remains the registered opaque HWND.
pub fn with_refresh_windows<R>(windows: Vec<isize>, run: impl FnOnce() -> R) -> R {
    struct Scope(Vec<isize>);
    impl Drop for Scope {
        fn drop(&mut self) {
            REFRESH.set(std::mem::take(&mut self.0));
        }
    }
    let _scope = Scope(REFRESH.replace(windows));
    run()
}

fn owned_surface(hwnd: HWND) -> bool {
    if !REFRESH
        .with_borrow(|ids| ids.len() <= super::MAX_DISPLAYS && ids.contains(&(hwnd as isize)))
    {
        return false;
    }
    let mut pid = 0;
    let mut affinity = 0;
    // SAFETY: Retest ownership and the exclusion value on every occlusion
    // check. These queries never return window text or screen pixels.
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid) != 0
            && pid == std::process::id()
            && GetAncestor(hwnd, GA_ROOT) == hwnd
            && GetWindowDisplayAffinity(hwnd, &mut affinity) != 0
            && affinity == WDA_EXCLUDEFROMCAPTURE
    }
}

fn clear(hwnd: HWND, r: RECT) -> bool {
    // SAFETY: Refuse any unapproved visible window above the test source that could
    // overlap it. Stop on an invalid, changing or excessively deep chain.
    unsafe {
        let mut next = GetWindow(hwnd, GW_HWNDPREV);
        for _ in 0..512 {
            if next.is_null() {
                return true;
            }
            if visible(next) && !owned_surface(next) {
                let mut other = RECT::default();
                if GetWindowRect(next, &mut other) == 0
                    || (other.left.max(r.left) < other.right.min(r.right)
                        && other.top.max(r.top) < other.bottom.min(r.bottom))
                {
                    return false;
                }
            }
            next = GetWindow(next, GW_HWNDPREV);
        }
    }
    false
}

pub(super) fn covering(displays: &[Monitor]) -> Result<Vec<HWND>> {
    let Some(session) = AUTH.get() else {
        return reject();
    };
    if session.windows.len() != displays.len() {
        return reject();
    }
    let mut sources = vec![std::ptr::null_mut::<std::ffi::c_void>(); displays.len()];
    // SAFETY: Require the registered process to remain live, each window to
    // be its exact top-level opaque client, and every display fully covered.
    unsafe {
        if WaitForSingleObject(session.process.as_raw_handle(), 0) != WAIT_TIMEOUT {
            return reject();
        }
        for &raw in &session.windows {
            let hwnd = raw as HWND;
            let mut pid = 0;
            let mut area = RECT::default();
            let mut client = RECT::default();
            let mut origin = POINT::default();
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if GetWindowThreadProcessId(hwnd, &mut pid) == 0
                || pid != session.pid
                || !visible(hwnd)
                || GetAncestor(hwnd, GA_ROOT) != hwnd
                || ex & WS_EX_TOPMOST == 0
                || ex & (WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP) != 0
                || GetWindowRect(hwnd, &mut area) == 0
                || GetClientRect(hwnd, &mut client) == 0
                || ClientToScreen(hwnd, &mut origin) == 0
                || origin.x != area.left
                || origin.y != area.top
                || !clear(hwnd, area)
            {
                return reject();
            }
            let r = Rect::try_from(area)?;
            let Some(index) = displays.iter().position(|m| m.bounds() == r) else {
                return reject();
            };
            if client.right != r.width() || client.bottom != r.height() || !sources[index].is_null()
            {
                return reject();
            }
            sources[index] = hwnd;
        }
    }
    if sources.iter().any(|w| w.is_null()) {
        return reject();
    }
    Ok(sources)
}
