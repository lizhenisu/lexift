use std::{
    io::{Error, ErrorKind, Result},
    ptr::{null, null_mut},
};

use windows_sys::{
    Win32::{
        Foundation::{LPARAM, POINT, RECT},
        Graphics::Gdi::{
            EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
            MONITORINFO, MonitorFromPoint,
        },
        UI::{
            HiDpi::{
                AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                GetDpiForMonitor, GetThreadDpiAwarenessContext, MDT_EFFECTIVE_DPI,
                SetProcessDpiAwarenessContext,
            },
            WindowsAndMessaging::{GetCursorPos, MONITORINFOF_PRIMARY},
        },
    },
    core::BOOL,
};

use super::check;
use crate::{Monitor, Rect};

/// Call before creating the event loop. The GPUI Windows manifest normally sets
/// this context at process creation, so avoid trying to replace it.
pub fn enable_per_monitor_dpi() -> Result<()> {
    let wanted = DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
    // SAFETY: Both DPI contexts are supplied by the OS.
    unsafe {
        if AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), wanted) != 0 {
            return Ok(());
        }
        check(SetProcessDpiAwarenessContext(wanted))
    }
}

impl TryFrom<RECT> for Rect {
    type Error = Error;

    fn try_from(rect: RECT) -> Result<Self> {
        let extent = |lo: i32, hi: i32| {
            hi.checked_sub(lo)
                .filter(|&n| n > 0)
                .ok_or_else(|| Error::new(ErrorKind::InvalidData, "invalid desktop extent"))
        };
        Ok(Self::new(
            rect.left,
            rect.top,
            extent(rect.left, rect.right)?,
            extent(rect.top, rect.bottom)?,
        ))
    }
}

impl Monitor {
    /// Return the monitor containing the pointer, independent of keyboard focus.
    pub fn at_cursor() -> Result<Self> {
        let (x, y) = Self::cursor_position()?;
        Self::at_point(x, y)
    }

    pub(crate) fn cursor_position() -> Result<(i32, i32)> {
        let mut point = POINT::default();
        // SAFETY: The output pointer is writable until GetCursorPos returns.
        check(unsafe { GetCursorPos(&mut point) })?;
        Ok((point.x, point.y))
    }

    /// Use the originally observed physical point, even if the pointer
    /// moved to another screen during an asynchronous provider call.
    pub fn at_point(x: i32, y: i32) -> Result<Self> {
        // SAFETY: The point contains no pointers. Copy the geometry now.
        unsafe { Self::read(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST)) }
    }

    /// Enumerate the current desktop, preserving negative virtual origins.
    pub fn all() -> Result<Vec<Self>> {
        let mut handles: Vec<HMONITOR> = Vec::new();
        // SAFETY: EnumDisplayMonitors is synchronous. The callback has exclusive
        // access to this vector and does not store its address anywhere.
        unsafe {
            check(EnumDisplayMonitors(
                null_mut(),
                null(),
                Some(collect_monitor),
                (&raw mut handles) as LPARAM,
            ))?;
        }
        handles.into_iter().map(Self::read).collect()
    }

    fn read(handle: HMONITOR) -> Result<Self> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut x, mut y) = (0, 0);
        // SAFETY: Both functions validate the monitor handle, which can become
        // stale after a display change. All output values are local and sized.
        unsafe {
            check(GetMonitorInfoW(handle, &mut info))?;
            let status = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            if status < 0 || x == 0 || x != y {
                return Err(Error::other(format!("invalid monitor DPI ({status:#x})")));
            }
        }
        Ok(Self {
            bounds: info.rcMonitor.try_into()?,
            work_area: info.rcWork.try_into()?,
            dpi: x,
            primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
        })
    }
}

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _: HDC,
    _: *mut RECT,
    data: LPARAM,
) -> BOOL {
    // SAFETY: Monitor::all passes a live Vec<HMONITOR> to this callback.
    unsafe { (&mut *(data as *mut Vec<HMONITOR>)).push(monitor) };
    1
}
