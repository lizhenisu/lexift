use std::mem::size_of;

use lexift_core::{
    Error, Result,
    domain::geometry::{Point, Rect},
    ports::screen::ScreenPort,
};
use windows::Win32::{
    Foundation::POINT,
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos},
};

/// Provides physical cursor and monitor work-area coordinates on Windows.
pub(crate) struct WindowsScreenPort;

impl WindowsScreenPort {
    pub(crate) fn new() -> Self {
        Self
    }
}

impl ScreenPort for WindowsScreenPort {
    fn displays(&self) -> Result<Vec<Rect>> {
        use windows::{
            Win32::{
                Foundation::{LPARAM, RECT},
                Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR},
            },
            core::BOOL,
        };
        unsafe extern "system" fn collect(
            _: HMONITOR,
            _: HDC,
            area: *mut RECT,
            data: LPARAM,
        ) -> BOOL {
            let displays = unsafe { &mut *(data.0 as *mut Vec<Rect>) };
            let area = unsafe { &*area };
            displays.push(Rect {
                left: area.left,
                top: area.top,
                right: area.right,
                bottom: area.bottom,
            });
            true.into()
        }
        let mut displays: Vec<Rect> = Vec::new();
        let result = unsafe {
            EnumDisplayMonitors(
                None,
                None,
                Some(collect),
                LPARAM((&mut displays as *mut Vec<Rect>) as isize),
            )
        };
        if !result.as_bool() || displays.is_empty() {
            return Err(Error::new("Could not enumerate displays"));
        }
        displays.sort_by_key(|rect| (rect.left, rect.top));
        Ok(displays)
    }
    fn cursor_position(&self) -> Result<Point> {
        cursor_position()
    }

    fn work_area_for_point(&self, point: Point) -> Result<Rect> {
        let native_point = POINT {
            x: point.x,
            y: point.y,
        };
        let monitor = unsafe { MonitorFromPoint(native_point, MONITOR_DEFAULTTONEAREST) };
        if monitor.0.is_null() {
            tracing::warn!("MonitorFromPoint did not return a Windows monitor");
            return Err(Error::new("Could not find a monitor for the popup"));
        }

        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            let error = windows::core::Error::from_thread();
            tracing::warn!(
                hresult = format_args!("{:#010X}", error.code().0 as u32),
                "GetMonitorInfoW failed"
            );
            return Err(Error::new("Could not get the monitor work area"));
        }

        Ok(Rect {
            left: info.rcWork.left,
            top: info.rcWork.top,
            right: info.rcWork.right,
            bottom: info.rcWork.bottom,
        })
    }
}

pub(super) fn cursor_position() -> Result<Point> {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point) }.map_err(|error| {
        tracing::warn!(
            hresult = format_args!("{:#010X}", error.code().0 as u32),
            "GetCursorPos failed"
        );
        Error::new("Could not get the cursor position")
    })?;
    Ok(Point {
        x: point.x,
        y: point.y,
    })
}

pub(crate) fn set_cursor_position(point: Point) -> Result<()> {
    unsafe { SetCursorPos(point.x, point.y) }.map_err(|error| {
        tracing::debug!(
            hresult = format_args!("{:#010X}", error.code().0 as u32),
            "SetCursorPos failed"
        );
        Error::new("Could not move the cursor")
    })
}

/// Physical monitor metrics for a screenshot that has no canvas HWND yet.
pub(crate) fn display_metrics() -> Result<Vec<(Rect, f32)>> {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    WindowsScreenPort::new()
        .displays()?
        .into_iter()
        .map(|bounds| {
            let monitor = unsafe {
                MonitorFromPoint(
                    POINT {
                        x: bounds.left,
                        y: bounds.top,
                    },
                    MONITOR_DEFAULTTONEAREST,
                )
            };
            let (mut x, mut y) = (0, 0);
            unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) }
                .map_err(|_| Error::new("Could not read screenshot monitor DPI"))?;
            if x == 0 || y == 0 {
                return Err(Error::new("Invalid screenshot monitor DPI"));
            }
            Ok((bounds, x as f32 / 96.))
        })
        .collect()
}
