//! Cursor-bound wheel injection for the long capture worker.
use lexift_core::{
    Error, Result,
    domain::{
        geometry::{Point, Rect},
        long_capture::Axis,
    },
    ports::{
        magnifier::WindowToken,
        screen_capture::{LongScrollStatus, LongScrollTarget},
    },
};
use windows::Win32::{
    Foundation::POINT,
    Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint},
    System::Threading::GetCurrentProcessId,
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_WHEEL,
            MOUSEINPUT, SendInput, VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_MENU,
            VK_RBUTTON, VK_RWIN, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
        },
        WindowsAndMessaging::{
            GA_ROOT, GetAncestor, GetForegroundWindow, GetPhysicalCursorPos,
            GetWindowThreadProcessId, MOUSEWHEEL_ROUTING_MOUSE_POS, SPI_GETMOUSEWHEELROUTING,
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetPhysicalCursorPos, SystemParametersInfoW,
            WindowFromPoint,
        },
    },
};

fn routes_wheel_to_pointer() -> bool {
    let mut routing = 0u32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETMOUSEWHEELROUTING,
            0,
            Some((&mut routing as *mut u32).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok()
        && routing == MOUSEWHEEL_ROUTING_MOUSE_POS
}

fn input_held() -> bool {
    [
        VK_CONTROL,
        VK_MENU,
        VK_SHIFT,
        VK_LWIN,
        VK_RWIN,
        VK_LBUTTON,
        VK_RBUTTON,
        VK_MBUTTON,
        VK_XBUTTON1,
        VK_XBUTTON2,
    ]
    .iter()
    .any(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0)
}

fn target_at(pos: POINT, control_window: Option<WindowToken>) -> Option<LongScrollTarget> {
    let hit = unsafe { WindowFromPoint(pos) };
    let root = unsafe { GetAncestor(hit, GA_ROOT) };
    let foreground = unsafe { GetForegroundWindow() };
    let foreground = unsafe { GetAncestor(foreground, GA_ROOT) };
    if root.is_invalid() || foreground.is_invalid() {
        return None;
    }
    let foreground_token = WindowToken(foreground.0 as isize);
    let own_process = unsafe { GetCurrentProcessId() };
    if foreground != root {
        if Some(foreground_token) != control_window {
            return None;
        }
        let mut foreground_process = 0;
        unsafe { GetWindowThreadProcessId(foreground, Some(&mut foreground_process)) };
        if foreground_process != own_process || !routes_wheel_to_pointer() {
            return None;
        }
    }
    let mut process = 0;
    let mut root_process = 0;
    let thread = unsafe { GetWindowThreadProcessId(hit, Some(&mut process)) };
    unsafe { GetWindowThreadProcessId(root, Some(&mut root_process)) };
    if thread == 0
        || process == 0
        || root_process == 0
        || process == own_process
        || root_process == own_process
    {
        return None;
    }
    let monitor = unsafe { MonitorFromPoint(pos, MONITOR_DEFAULTTONULL) };
    let (mut dpi, mut vertical_dpi) = (0, 0);
    // The display scale may differ from the target HWND's DPI awareness.
    unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut vertical_dpi) }.ok()?;
    (dpi != 0).then_some(LongScrollTarget {
        hit: WindowToken(hit.0 as isize),
        root: WindowToken(root.0 as isize),
        foreground: foreground_token,
        process,
        thread,
        point: Point { x: pos.x, y: pos.y },
        dpi,
    })
}

fn capture_center(bounds: Rect) -> Option<POINT> {
    if bounds.left >= bounds.right || bounds.top >= bounds.bottom {
        return None;
    }
    let midpoint = |start, end| (i64::from(start) + (i64::from(end) - i64::from(start)) / 2) as i32;
    Some(POINT {
        x: midpoint(bounds.left, bounds.right),
        y: midpoint(bounds.top, bounds.bottom),
    })
}

pub(super) fn arm(
    bounds: Rect,
    control_window: Option<WindowToken>,
) -> Result<Option<LongScrollTarget>> {
    let Some(center) = capture_center(bounds) else {
        return Ok(None);
    };
    if input_held() {
        return Ok(None);
    }
    let Some(target) = target_at(center, control_window) else {
        return Ok(None);
    };
    unsafe { SetPhysicalCursorPos(center.x, center.y) }
        .map_err(|_| Error::new("Could not center the automatic scrolling pointer"))?;
    if pointer_target(bounds, control_window) != Some(target) {
        return Err(Error::new(
            "Automatic scrolling target changed during startup",
        ));
    }
    Ok(Some(target))
}

fn pointer_target(bounds: Rect, control_window: Option<WindowToken>) -> Option<LongScrollTarget> {
    let mut pos = POINT::default();
    unsafe { GetPhysicalCursorPos(&mut pos) }.ok()?;
    if !(bounds.left..bounds.right).contains(&pos.x)
        || !(bounds.top..bounds.bottom).contains(&pos.y)
        || input_held()
    {
        return None;
    }
    target_at(pos, control_window)
}

/// Pointer coordinates and display DPI can change within the same scroll target.
fn same_target(original: LongScrollTarget, current: LongScrollTarget) -> bool {
    original.hit == current.hit
        && original.root == current.root
        && original.foreground == current.foreground
        && original.process == current.process
        && original.thread == current.thread
}

pub(super) fn status(bounds: Rect, original: LongScrollTarget) -> LongScrollStatus {
    let foreground = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) };
    let mut pos = POINT::default();
    if foreground.0 as isize != original.foreground.0
        || unsafe { GetPhysicalCursorPos(&mut pos) }.is_err()
    {
        return LongScrollStatus::TargetChanged;
    }
    if !bounds.contains(Point { x: pos.x, y: pos.y }) {
        return LongScrollStatus::Outside;
    }
    if !input_held()
        && target_at(pos, Some(original.foreground))
            .is_some_and(|current| same_target(original, current))
    {
        LongScrollStatus::Ready
    } else {
        LongScrollStatus::TargetChanged
    }
}

pub(super) fn step(
    bounds: Rect,
    original: LongScrollTarget,
    axis: Axis,
    amount: u16,
) -> Result<LongScrollStatus> {
    let status = status(bounds, original);
    if status != LongScrollStatus::Ready {
        return Ok(status);
    }
    if unsafe {
        SendInput(
            &[wheel_input(axis, amount)],
            std::mem::size_of::<INPUT>() as i32,
        )
    } != 1
    {
        return Err(Error::new("Automatic scrolling input was rejected"));
    }
    Ok(LongScrollStatus::Ready)
}

fn wheel_input(axis: Axis, amount: u16) -> INPUT {
    let (flags, delta) = match axis {
        Axis::Vertical => (MOUSEEVENTF_WHEEL, -i32::from(amount)),
        Axis::Horizontal => (MOUSEEVENTF_HWHEEL, i32::from(amount)),
    };
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                mouseData: delta as u32,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossing_dpi_seam_preserves_window_identity_checks() {
        let original = LongScrollTarget {
            hit: WindowToken(7),
            root: WindowToken(8),
            foreground: WindowToken(9),
            process: 42,
            thread: 19,
            point: Point { x: 2559, y: 200 },
            dpi: 120,
        };
        let across = LongScrollTarget {
            point: Point { x: 2560, y: 200 },
            dpi: 96,
            ..original
        };
        assert!(same_target(original, across));
        for changed in [
            LongScrollTarget {
                hit: WindowToken(10),
                ..across
            },
            LongScrollTarget {
                root: WindowToken(10),
                ..across
            },
            LongScrollTarget {
                foreground: WindowToken(10),
                ..across
            },
            LongScrollTarget {
                process: 43,
                ..across
            },
            LongScrollTarget {
                thread: 20,
                ..across
            },
        ] {
            assert!(!same_target(original, changed));
        }
    }

    #[test]
    fn cursor_center_uses_the_half_open_physical_capture_bounds() {
        let bounds = Rect {
            left: -1629,
            top: -266,
            right: -1118,
            bottom: 67,
        };
        let center = capture_center(bounds).unwrap();
        assert_eq!((center.x, center.y), (-1374, -100));
        let one_pixel = capture_center(Rect {
            right: -1628,
            bottom: -265,
            ..bounds
        })
        .unwrap();
        assert_eq!((one_pixel.x, one_pixel.y), (-1629, -266));
        assert!(
            capture_center(Rect {
                right: bounds.left,
                ..bounds
            })
            .is_none()
        );
        let wide = capture_center(Rect {
            left: i32::MIN,
            right: i32::MAX,
            ..bounds
        })
        .unwrap();
        assert_eq!(wide.x, -1);
    }

    #[test]
    fn wheel_input_sends_the_fractional_amount_in_the_capture_direction() {
        for (axis, flags, delta) in [
            (Axis::Vertical, MOUSEEVENTF_WHEEL, -35),
            (Axis::Horizontal, MOUSEEVENTF_HWHEEL, 35),
        ] {
            let input = wheel_input(axis, 35);
            assert_eq!(input.r#type, INPUT_MOUSE);
            let mouse = unsafe { input.Anonymous.mi };
            assert_eq!(mouse.dwFlags, flags);
            assert_eq!((mouse.mouseData as i32, mouse.dx, mouse.dy), (delta, 0, 0));
        }
    }
}
