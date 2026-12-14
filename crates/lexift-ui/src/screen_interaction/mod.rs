//! Instance-owned screen surfaces shared by annotation and region selection.
pub(crate) mod pixel_picker;
pub(crate) mod screenshot_guides;
pub(crate) mod screenshot_help;
pub(crate) mod selection;
pub(crate) mod size_label;
pub(crate) mod toast;
pub(crate) mod window;
use crate::{PassiveWindowPreparation, WindowLifecycleCallbacks};
use lexift_core::{
    domain::geometry::{Point, Rect},
    ports::screen_capture::CapturedRegion,
};
use slint::ComponentHandle;
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

pub(crate) const WHEEL_REPEAT_GAP: Duration = Duration::from_millis(50);

/// Each accepted packet moves the edges one physical pixel in its direction.
pub(crate) fn region_wheel_step(last: &mut Option<Instant>, delta: f32, at: Instant) -> i32 {
    let step = region_wheel_direction(
        delta,
        last.map(|previous| at.saturating_duration_since(previous)),
    );
    if step != 0 {
        *last = Some(at);
    }
    step
}

/// Use the native message time when painting can delay delivery of a queued packet.
fn native_region_wheel_step(last: &mut Option<u32>, delta: f32, message_ms: u32) -> i32 {
    let elapsed =
        last.map(|previous| Duration::from_millis(message_ms.wrapping_sub(previous).into()));
    let step = region_wheel_direction(delta, elapsed);
    if step != 0 {
        *last = Some(message_ms);
    }
    step
}

fn region_wheel_direction(delta: f32, elapsed: Option<Duration>) -> i32 {
    if !delta.is_finite()
        || delta == 0.
        || elapsed.is_some_and(|elapsed| elapsed < WHEEL_REPEAT_GAP)
    {
        return 0;
    }
    delta.signum() as i32
}

#[cfg(test)]
mod region_wheel_tests {
    use super::*;

    #[test]
    fn packets_step_once_and_suppressed_packets_do_not_extend_the_gap() {
        let at = Instant::now();
        let mut last = None;
        assert_eq!(region_wheel_step(&mut last, f32::NAN, at), 0);
        assert_eq!(region_wheel_step(&mut last, 0., at), 0);
        assert_eq!(region_wheel_step(&mut last, 30., at), 1);
        assert_eq!(
            region_wheel_step(&mut last, 60., at + Duration::from_millis(49)),
            0
        );
        assert_eq!(
            region_wheel_step(&mut last, -120., at + WHEEL_REPEAT_GAP),
            -1
        );
    }

    #[test]
    fn queued_packets_keep_their_spacing_across_native_clock_wrap() {
        let mut last = None;
        assert_eq!(native_region_wheel_step(&mut last, 60., u32::MAX - 20), 1);
        assert_eq!(native_region_wheel_step(&mut last, 60., 5), 0);
        assert_eq!(native_region_wheel_step(&mut last, -120., 30), -1);
    }
}

pub(crate) fn cursor_direction(key: &str) -> Option<[i32; 2]> {
    match key.as_bytes() {
        [b'w' | b'W'] => Some([0, -1]),
        [b'a' | b'A'] => Some([-1, 0]),
        [b's' | b'S'] => Some([0, 1]),
        [b'd' | b'D'] => Some([1, 0]),
        _ => None,
    }
}

pub(crate) fn screenshot_close_chord(
    key: &slint::winit_030::winit::keyboard::Key,
    modifiers: slint::winit_030::winit::keyboard::ModifiersState,
) -> bool {
    use slint::winit_030::winit::keyboard::{Key, ModifiersState};
    modifiers == ModifiersState::CONTROL
        && matches!(key, Key::Character(text) if text.eq_ignore_ascii_case("w"))
}

pub(crate) fn window_pin_chord(
    key: &slint::winit_030::winit::keyboard::Key,
    modifiers: slint::winit_030::winit::keyboard::ModifiersState,
) -> bool {
    use slint::winit_030::winit::keyboard::{Key, ModifiersState};
    modifiers == ModifiersState::ALT
        && matches!(key, Key::Character(text) if text.eq_ignore_ascii_case("w"))
}

/// Keep pixel positioning within the actual frozen displays, including negative origins.
pub(crate) fn move_cursor(
    lifecycle: &WindowLifecycleCallbacks,
    [dx, dy]: [i32; 2],
    mut displays: impl Iterator<Item = Rect>,
) -> bool {
    let Some(point) = (lifecycle.toolbar_cursor_position)() else {
        return false;
    };
    let target = Point {
        x: point.x.saturating_add(dx),
        y: point.y.saturating_add(dy),
    };
    displays.any(|b| {
        target.x >= b.left && target.x < b.right && target.y >= b.top && target.y < b.bottom
    }) && (lifecycle.set_screenshot_cursor_position)(target)
}

#[cfg(test)]
mod cursor_tests {
    use super::*;

    #[test]
    fn physical_cursor_steps_cross_adjacent_displays_and_stop_at_uncovered_pixels() {
        let position = Rc::new(Cell::new(Point { x: -1, y: 4 }));
        let life = WindowLifecycleCallbacks::new(
            |_, _| true,
            |_| true,
            |_| true,
            |_, _, _| true,
            |_, _| true,
            |_, _| true,
            || true,
        )
        .with_toolbar_cursor_position({
            let position = position.clone();
            move || Some(position.get())
        })
        .with_screenshot_cursor_position({
            let position = position.clone();
            move |p| {
                position.set(p);
                true
            }
        });
        let first = Rect {
            left: -20,
            top: -20,
            right: 0,
            bottom: 20,
        };
        let second = Rect {
            left: 0,
            top: 0,
            right: 20,
            bottom: 20,
        };
        let right = cursor_direction("D").unwrap();
        assert!(!move_cursor(&life, right, [first].into_iter()));
        assert_eq!(position.get(), Point { x: -1, y: 4 });
        assert!(move_cursor(&life, right, [first, second].into_iter()));
        assert_eq!(position.get(), Point { x: 0, y: 4 });
        assert_eq!(cursor_direction("Ctrl+d"), None);
    }
}

/// Create inside the backend attribute scope before a deferred HWND can exist.
pub(crate) fn create<C: ComponentHandle>(
    lifecycle: &WindowLifecycleCallbacks,
    mut factory: impl FnMut() -> Result<C, slint::PlatformError>,
) -> Result<C, slint::PlatformError> {
    let mut result = None;
    (lifecycle.screen_creation)(&mut || result = Some(factory()));
    result.expect("screen creation callback must invoke its factory exactly once")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Created,
    Prepared,
    Visible,
    Presented,
    Retired,
}

/// Owns view lifetime only; rendering and domain state remain with the caller.
pub(crate) trait SurfaceHandle {
    fn surface_window(&self) -> &slint::Window;
    fn surface_show(&self) -> Result<(), slint::PlatformError>;
    fn surface_hide(&self) -> Result<(), slint::PlatformError>;
}
impl<C: ComponentHandle> SurfaceHandle for C {
    fn surface_window(&self) -> &slint::Window {
        ComponentHandle::window(self)
    }
    fn surface_show(&self) -> Result<(), slint::PlatformError> {
        ComponentHandle::show(self)
    }
    fn surface_hide(&self) -> Result<(), slint::PlatformError> {
        ComponentHandle::hide(self)
    }
}
pub(crate) struct Host<C: SurfaceHandle> {
    pub window: C,
    pub bounds: Rect,
    input: Rc<window::InputWork>,
    revision: u64,
    placement: slint::Timer,
    phase: Cell<Phase>,
}
impl<C: SurfaceHandle> Host<C> {
    pub fn new(window: C, bounds: Rect) -> Self {
        Self {
            window,
            bounds,
            input: window::InputWork::new(),
            revision: window::next_revision(),
            placement: Default::default(),
            phase: Cell::new(Phase::Created),
        }
    }
    pub fn input(&self) -> Rc<window::InputWork> {
        self.input.clone()
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn retire_input(&self) {
        self.phase.set(Phase::Retired);
        self.input.retire();
        self.placement.stop();
    }
    pub fn position_after(&self, delay: Duration, work: impl FnMut() + 'static) {
        self.placement
            .start(slint::TimerMode::SingleShot, delay, work);
    }
    pub fn place(&self) -> bool {
        let b = self.bounds;
        let Some(width) = b.right.checked_sub(b.left).filter(|v| *v > 0) else {
            return false;
        };
        let Some(height) = b.bottom.checked_sub(b.top).filter(|v| *v > 0) else {
            return false;
        };
        self.window
            .surface_window()
            .set_position(slint::PhysicalPosition::new(b.left, b.top));
        self.window
            .surface_window()
            .set_size(slint::PhysicalSize::new(width as u32, height as u32));
        true
    }
    pub fn show(&self) -> Result<(), slint::PlatformError> {
        if self.phase.get() != Phase::Prepared {
            return Err("Screen host is not prepared".into());
        }
        self.window.surface_show()?;
        self.phase.set(Phase::Visible);
        Ok(())
    }
    pub fn presented(&self) {
        if self.phase.get() == Phase::Visible {
            self.phase.set(Phase::Presented);
        }
    }
    pub fn prepare(
        &self,
        lifecycle: &WindowLifecycleCallbacks,
        frame: Option<&CapturedRegion>,
    ) -> PassiveWindowPreparation {
        if self.phase.get() == Phase::Retired || !self.place() {
            return PassiveWindowPreparation::Failed;
        }
        let status =
            (lifecycle.prepare_screen_window)(self.window.surface_window(), self.bounds, frame);
        if status == PassiveWindowPreparation::Ready {
            self.phase.set(Phase::Prepared);
        }
        status
    }
}
impl<C: SurfaceHandle> Drop for Host<C> {
    fn drop(&mut self) {
        self.retire_input();
        let _ = self.window.surface_hide();
    }
}

/// Input arrives in client physical pixels; Slint callbacks use logical pixels.
pub(crate) fn screen_point(bounds: Rect, point: (f32, f32), scale: f32) -> (f32, f32) {
    (
        bounds.left as f32 + point.0 * scale,
        bounds.top as f32 + point.1 * scale,
    )
}
pub(crate) fn local_point(bounds: Rect, point: (f32, f32), scale: f32) -> (f32, f32) {
    (
        (point.0 - bounds.left as f32) / scale,
        (point.1 - bounds.top as f32) / scale,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_dpi_and_negative_origin_round_trip() {
        let bounds = Rect {
            left: -1920,
            top: -200,
            right: 0,
            bottom: 880,
        };
        for scale in [1., 1.25, 1.5] {
            let point = (123.5, 42.25);
            let physical = screen_point(bounds, point, scale);
            let local = local_point(bounds, physical, scale);
            assert!((local.0 - point.0).abs() < 0.001 && (local.1 - point.1).abs() < 0.001);
        }
    }
}
