//! Explicitly enabled passive selection gestures. Observation never requests
//! UI Automation text. The application decides if a confirmed gesture merits
//! a bounded, cancellable read by the isolated provider worker.
use super::SelectionTarget;
use crate::Monitor;
use async_channel::Receiver;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum SelectionGesture {
    Started,
    Completed {
        target: SelectionTarget,
        start: (i32, i32),
        end: (i32, i32),
        monitor: Monitor,
    },
}

pub struct SelectionMonitor {
    #[cfg(windows)]
    listener: Option<crate::native::pointer::Listener>,
    events: Receiver<SelectionGesture>,
}

impl SelectionMonitor {
    /// Only one selection feed may be active. Use only when enabled by
    /// the user, and drop both the feed and pending work when disabled.
    pub fn start() -> std::io::Result<Self> {
        #[cfg(windows)]
        {
            native::start()
        }
        #[cfg(not(windows))]
        {
            Err(std::io::ErrorKind::Unsupported.into())
        }
    }

    pub fn events(&self) -> Receiver<SelectionGesture> {
        self.events.clone()
    }
}

#[cfg(windows)]
impl Drop for SelectionMonitor {
    fn drop(&mut self) {
        self.events.close();
        drop(self.listener.take());
        while self.events.try_recv().is_ok() {}
        native::RUNNING.store(false, std::sync::atomic::Ordering::Release);
    }
}

#[cfg(any(windows, test))]
mod tracking {
    #[derive(Clone, Copy)]
    pub(super) struct Click {
        pub point: (i32, i32),
        pub time: u32,
        pub control: isize,
        pub root: isize,
        pub process: u32,
    }
    #[derive(Default)]
    pub(super) struct Tracker {
        press: Option<(Click, bool)>,
        last: Option<Click>,
    }
    impl Tracker {
        pub fn down(&mut self, click: Click, interval: u32, width: i32, height: i32) {
            let second = self.last.take().is_some_and(|first| {
                first.control == click.control
                    && first.process == click.process
                    && first.root == click.root
                    && click.time.wrapping_sub(first.time) <= interval
                    && click.point.0.abs_diff(first.point.0) <= width.max(0) as u32 / 2
                    && click.point.1.abs_diff(first.point.1) <= height.max(0) as u32 / 2
            });
            self.press = Some((click, second));
        }
        pub fn up(&mut self, end: (i32, i32), root: isize, process: u32) -> Option<Click> {
            let (click, second) = self.press.take()?;
            if root != click.root || process != click.process {
                return None;
            }
            let dx = i128::from(end.0) - i128::from(click.point.0);
            let dy = i128::from(end.1) - i128::from(click.point.1);
            if second || dx * dx + dy * dy >= 36 {
                Some(click)
            } else {
                self.last = Some(click);
                None
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        fn point(x: i32, time: u32) -> Click {
            Click {
                point: (x, -1),
                time,
                control: 21,
                root: 20,
                process: 7,
            }
        }
        #[test]
        fn forward_reverse_tiny_and_cross_window_drags() {
            for (x, end, root, pid, want) in [
                (0, 6, 20, 7, true),
                (6, 0, 20, 7, true),
                (0, 5, 20, 7, false),
                (0, 18, 20, 8, false),
                (0, 18, 22, 7, false),
                (i32::MIN, i32::MAX, 20, 7, true),
            ] {
                let mut tracker = Tracker::default();
                tracker.down(point(x, 0), 500, 4, 4);
                assert_eq!(tracker.up((end, -1), root, pid).is_some(), want);
                assert!(tracker.up((0, 0), root, pid).is_none());
            }
        }
        #[test]
        fn double_click_only_completes_on_second_release_even_across_tick_rollover() {
            for (delta, x, want) in [
                (20, 1, true),
                (500, 2, true),
                (501, 1, false),
                (100, 3, false),
            ] {
                let mut tracker = Tracker::default();
                let t = u32::MAX - 10;
                tracker.down(point(0, t), 500, 4, 4);
                assert!(tracker.up((1, 0), 20, 7).is_none());
                tracker.down(point(x, t.wrapping_add(delta)), 500, 4, 4);
                assert_eq!(tracker.up((x, -1), 20, 7).is_some(), want);
            }
        }
        #[test]
        fn reset_and_different_child_do_not_seed_an_accidental_selection() {
            let mut state = Tracker::default();
            state.down(point(-1, 10), 500, 4, 4);
            assert!(state.up((-1, -1), 20, 7).is_none());
            state.down(
                Click {
                    control: 99,
                    ..point(-1, 11)
                },
                500,
                4,
                4,
            );
            assert!(state.up((-1, -1), 20, 7).is_none());
            state.down(point(-1, 12), 500, 4, 4);
            state = Tracker::default();
            assert!(state.up((100, 200), 20, 7).is_none());
        }
    }
}

#[cfg(windows)]
mod native {
    use super::{
        Monitor, SelectionGesture, SelectionMonitor, SelectionTarget,
        tracking::{Click, Tracker},
    };
    use crate::{
        Foreground,
        native::pointer::{self, Interest, Listener, Transition},
    };
    use std::{
        io::{ErrorKind, Result},
        sync::atomic::{AtomicBool, Ordering},
    };
    use windows_sys::Win32::{
        System::Threading::GetCurrentProcessId,
        UI::{Input::KeyboardAndMouse::GetDoubleClickTime, WindowsAndMessaging::*},
    };
    pub(super) static RUNNING: AtomicBool = AtomicBool::new(false);

    fn outside(point: (i32, i32), time: u32) -> Option<Click> {
        let hwnd = pointer::window_at(point);
        // SAFETY: Observe window identity only. Never send activation or
        // input messages to a target resolved from this transient coordinate.
        unsafe {
            let mut process = 0;
            if hwnd.is_null()
                || GetWindowThreadProcessId(hwnd, &mut process) == 0
                || process == 0
                || process == GetCurrentProcessId()
            {
                return None;
            }
            #[cfg(feature = "native-tests")]
            if !crate::native::fixture::permits(process, true) {
                return None;
            }
            let root = GetAncestor(hwnd, GA_ROOT);
            if root.is_null() {
                return None;
            }
            Some(Click {
                control: hwnd as isize,
                root: root as isize,
                process,
                point,
                time,
            })
        }
    }
    pub(super) fn start() -> Result<SelectionMonitor> {
        #[cfg(feature = "native-tests")]
        if !crate::native::fixture::authorized() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        if RUNNING.swap(true, Ordering::AcqRel) {
            return Err(ErrorKind::AlreadyExists.into());
        }
        let (send, events) = async_channel::bounded(8);
        let mut tracker = Tracker::default();
        let listener = Listener::start(Interest::Selection, move |event| {
            match event {
                Transition::Reset => tracker = Tracker::default(),
                Transition::Press { point, time } => {
                    let Some(click) = outside(point, time) else {
                        tracker = Tracker::default();
                        return true;
                    };
                    // SAFETY: Use the current system double-click thresholds.
                    unsafe {
                        tracker.down(
                            click,
                            GetDoubleClickTime(),
                            GetSystemMetrics(SM_CXDOUBLECLK),
                            GetSystemMetrics(SM_CYDOUBLECLK),
                        )
                    };
                    let _ = send.force_send(SelectionGesture::Started);
                }
                Transition::Release { point: end } => {
                    let Some(up) = outside(end, 0) else {
                        tracker = Tracker::default();
                        return true;
                    };
                    let Some(click) = tracker.up(end, up.root, up.process) else {
                        return true;
                    };
                    if let Some(target) = Foreground::capture().and_then(SelectionTarget::capture)
                        && target.root == click.root
                        && target.process == click.process
                        && let Ok(monitor) = Monitor::at_point(end.0, end.1)
                    {
                        let _ = send.force_send(SelectionGesture::Completed {
                            target,
                            start: click.point,
                            end,
                            monitor,
                        });
                    }
                }
                Transition::Foreground(_) | Transition::Motion => {}
            }
            true
        })
        .inspect_err(|_| RUNNING.store(false, Ordering::Release))?;
        Ok(SelectionMonitor {
            listener: Some(listener),
            events,
        })
    }
}
