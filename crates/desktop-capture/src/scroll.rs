//! One user-initiated scroll target. The host supplies the session timer,
//! stitch feedback and step policy. This adapter neither polls nor retries.
use lexift_capture::{Rect, WindowToken, long_capture::Axis};
use std::io;
mod viewport;
pub use viewport::Viewport;
#[cfg(feature = "native-tests")]
pub use viewport::restrict_viewport_for_test;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Ready,
    Outside,
    TargetChanged,
}

#[cfg(windows)]
pub use native::Target;
#[cfg(not(windows))]
pub struct Target(std::convert::Infallible);
#[cfg(not(windows))]
impl Target {
    pub fn arm(_: Rect, _: Option<WindowToken>) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn arm_for(_: Rect, _: Option<WindowToken>, _: Option<WindowToken>) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn status(&self) -> Status {
        match self.0 {}
    }
    pub fn dpi(&self) -> u32 {
        match self.0 {}
    }
    pub fn step(&mut self, _: Axis, _: u16) -> io::Result<Status> {
        match self.0 {}
    }
}

#[cfg(any(windows, test))]
mod policy {
    use super::*;
    use lexift_capture::Point;
    use std::time::Duration;

    const INTERVAL: Duration = Duration::from_millis(110);

    #[derive(Clone, Copy, Eq, PartialEq)]
    pub(super) struct Identity {
        pub hit: isize,
        pub root: isize,
        pub process: u32,
        pub root_process: u32,
        pub thread: u32,
        pub root_thread: u32,
        pub foreground: isize,
    }
    pub(super) fn midpoint(r: Rect) -> io::Result<Point> {
        if !r.valid() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mid = |a: i32, b: i32| (i64::from(a) + (i64::from(b) - i64::from(a)) / 2) as i32;
        Ok(Point {
            x: mid(r.left, r.right),
            y: mid(r.top, r.bottom),
        })
    }
    pub(super) fn delta(axis: Axis, amount: u16, elapsed: Option<Duration>) -> io::Result<u32> {
        if !(1..=120).contains(&amount) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if elapsed.is_some_and(|v| v < INTERVAL) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        Ok(match axis {
            Axis::Vertical => -i32::from(amount),
            Axis::Horizontal => i32::from(amount),
        } as u32)
    }
    pub(super) fn classify(
        r: Rect,
        p: Point,
        foreground: isize,
        prior: Identity,
        current: Option<Identity>,
    ) -> Status {
        if foreground != prior.foreground {
            Status::TargetChanged
        } else if !r.contains(p) {
            Status::Outside
        } else if current == Some(prior) {
            Status::Ready
        } else {
            Status::TargetChanged
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn checked_wheel_units_direction_and_minimum_interval() {
            assert_eq!(delta(Axis::Vertical, 65, None).unwrap() as i32, -65);
            assert_eq!(
                delta(Axis::Horizontal, 25, Some(Duration::from_millis(110))).unwrap(),
                25
            );
            assert_eq!(
                delta(Axis::Vertical, 35, Some(Duration::from_millis(109)))
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::WouldBlock
            );
            for bad in [0, 121, u16::MAX] {
                assert!(delta(Axis::Vertical, bad, None).is_err());
            }
        }
        #[test]
        fn leaving_the_rectangle_is_distinct_from_a_recycled_target() {
            let identity = Identity {
                hit: 1,
                root: 2,
                process: 3,
                root_process: 3,
                thread: 4,
                root_thread: 4,
                foreground: 2,
            };
            let bounds = Rect::new(-51, -9, 0, 10);
            let point = midpoint(bounds).unwrap();
            assert_eq!(point, Point { x: -26, y: 0 });
            assert_eq!(
                classify(bounds, point, 2, identity, Some(identity)),
                Status::Ready
            );
            assert_eq!(
                classify(bounds, Point { x: 0, y: 1 }, 2, identity, None),
                Status::Outside
            );
            assert_eq!(
                classify(bounds, point, 9, identity, Some(identity)),
                Status::TargetChanged
            );
            for new in [
                Identity {
                    process: 7,
                    ..identity
                },
                Identity { hit: 9, ..identity },
                Identity {
                    root_thread: 8,
                    ..identity
                },
            ] {
                assert_eq!(
                    classify(bounds, point, 2, identity, Some(new)),
                    Status::TargetChanged
                );
            }
        }
    }
}

#[cfg(windows)]
mod native {
    use super::{
        policy::{Identity, classify, delta, midpoint},
        *,
    };
    use lexift_capture::Point;
    use lexift_platform::Monitor;
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        time::Instant,
    };
    use windows_sys::Win32::{
        Foundation::{HWND, POINT},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    };

    fn held() -> bool {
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
        .any(|key| {
            // SAFETY: Check only for a conflicting pressed modifier or pointer
            // button during an explicit scroll step. Never retain key state.
            unsafe { GetAsyncKeyState(i32::from(*key)) < 0 }
        })
    }
    fn routes_to_cursor() -> bool {
        let mut route = 0u32;
        // SAFETY: Query the current user's existing routing policy only.
        unsafe {
            SystemParametersInfoW(SPI_GETMOUSEWHEELROUTING, 0, (&raw mut route).cast(), 0) != 0
                && route == MOUSEWHEEL_ROUTING_MOUSE_POS
        }
    }
    fn foreground() -> isize {
        // SAFETY: Only observe the root identity.
        unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) as isize }
    }
    fn pointer() -> Option<Point> {
        let mut p = POINT::default();
        // SAFETY: A transient physical position, used for one validation.
        (unsafe { GetPhysicalCursorPos(&mut p) } != 0).then_some(Point { x: p.x, y: p.y })
    }
    fn resolve(p: Point, control: Option<WindowToken>) -> Option<(Identity, u32)> {
        // SAFETY: Handles are borrowed for this lookup and never activated.
        unsafe {
            let child = WindowFromPoint(POINT { x: p.x, y: p.y });
            let root = GetAncestor(child, GA_ROOT);
            let active = foreground();
            if child.is_null() || root.is_null() || active == 0 {
                return None;
            }
            if active != root as isize {
                let mut app = 0;
                if Some(WindowToken(active)) != control
                    || GetWindowThreadProcessId(active as HWND, &mut app) == 0
                    || app != std::process::id()
                    || !routes_to_cursor()
                {
                    return None;
                }
            }
            let mut process = 0;
            let mut root_process = 0;
            let thread = GetWindowThreadProcessId(child, &mut process);
            let root_thread = GetWindowThreadProcessId(root, &mut root_process);
            if thread == 0
                || root_thread == 0
                || process == 0
                || root_process == 0
                || process == std::process::id()
                || root_process == std::process::id()
            {
                return None;
            }
            #[cfg(feature = "native-tests")]
            if crate::fixture::process().ok() != Some(process) || root_process != process {
                return None;
            }
            let display = Monitor::at_point(p.x, p.y).ok()?;
            if !crate::rect(display.bounds()).contains(p) {
                return None;
            }
            Some((
                Identity {
                    hit: child as isize,
                    root: root as isize,
                    process,
                    root_process,
                    thread,
                    root_thread,
                    foreground: active,
                },
                display.dpi(),
            ))
        }
    }

    /// The caller arms a fresh target per explicit auto-scroll action. No
    /// global keyboard hooks, focus stealing or background timers.
    pub struct Target {
        bounds: Rect,
        control: Option<WindowToken>,
        identity: Identity,
        dpi: u32,
        last: Option<Instant>,
        retired: AtomicBool,
    }
    impl Target {
        pub fn arm(bounds: Rect, control: Option<WindowToken>) -> io::Result<Self> {
            Self::arm_for(bounds, control, None)
        }
        /// If the selection already identified a source, refuse a replacement
        /// window before even moving the pointer over the capture area.
        pub fn arm_for(
            bounds: Rect,
            control: Option<WindowToken>,
            source: Option<WindowToken>,
        ) -> io::Result<Self> {
            #[cfg(feature = "native-tests")]
            crate::fixture::process()?;
            let center = midpoint(bounds)?;
            if held() {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            let (identity, dpi) = resolve(center, control).ok_or(io::ErrorKind::NotFound)?;
            if source.is_some_and(|window| window.0 != identity.root) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            let aim = Self {
                bounds,
                control,
                identity,
                dpi,
                last: None,
                retired: AtomicBool::new(false),
            };
            if held() || resolve(center, control) != Some((identity, dpi)) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            // SAFETY: One deliberate move, strictly inside the verified target.
            if unsafe { SetPhysicalCursorPos(center.x, center.y) } == 0 {
                return Err(io::Error::last_os_error());
            }
            if pointer() != Some(center) || aim.status() != Status::Ready {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(aim)
        }
        pub fn dpi(&self) -> u32 {
            self.dpi
        }

        pub fn status(&self) -> Status {
            if self.retired.load(Ordering::Acquire) {
                return Status::TargetChanged;
            }
            let value = self.check();
            if value == Status::TargetChanged {
                self.retired.store(true, Ordering::Release);
            }
            value
        }

        fn check(&self) -> Status {
            #[cfg(feature = "native-tests")]
            if crate::fixture::process().is_err() {
                return Status::TargetChanged;
            }
            let Some(p) = pointer() else {
                return Status::TargetChanged;
            };
            let active = foreground();
            let current = if self.bounds.contains(p) && !held() {
                resolve(p, self.control).map(|p| p.0)
            } else {
                None
            };
            classify(self.bounds, p, active, self.identity, current)
        }

        /// Units are already scaled by long_capture::auto_scroll::wheel_amount.
        pub fn step(&mut self, axis: Axis, amount: u16) -> io::Result<Status> {
            let value = delta(axis, amount, self.last.map(|t| t.elapsed()))?;
            let flags = match axis {
                Axis::Vertical => MOUSEEVENTF_WHEEL,
                Axis::Horizontal => MOUSEEVENTF_HWHEEL,
            };
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        mouseData: value,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            };
            let status = self.status();
            if status != Status::Ready {
                return Ok(status);
            }
            // SAFETY: A single relative wheel event follows immediate target,
            // foreground, input, routing and cursor validation. Never retry.
            if unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) } != 1 {
                self.retired.store(true, Ordering::Release);
                return super::super::denied();
            }
            self.last = Some(Instant::now());
            Ok(Status::Ready)
        }
    }
}
