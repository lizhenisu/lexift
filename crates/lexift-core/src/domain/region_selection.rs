//! Reusable physical-pixel rectangle gesture; independent of any window or OCR engine.
use super::geometry::{Point, Rect};
#[path = "region_aspect.rs"]
mod aspect;
pub use aspect::{AspectRatio, SizeAxis};

/// Consecutive display selections alternate between the current display and the desktop.
#[derive(Default)]
pub struct DisplaySelection {
    all_next: bool,
}

impl DisplaySelection {
    pub fn next(&mut self, displays: &[Rect], pointer: Point) -> Option<Rect> {
        let selected = if self.all_next {
            displays.iter().copied().reduce(|a, b| Rect {
                left: a.left.min(b.left),
                top: a.top.min(b.top),
                right: a.right.max(b.right),
                bottom: a.bottom.max(b.bottom),
            })
        } else {
            displays.iter().copied().find(|d| {
                pointer.x >= d.left
                    && pointer.x < d.right
                    && pointer.y >= d.top
                    && pointer.y < d.bottom
            })
        }?;
        self.all_next = !self.all_next;
        Some(selected)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionContext {
    pub source_session: u64,
    pub request_id: u64,
    pub snapshot_id: u64,
}
impl SelectionContext {
    pub fn standalone(request_id: u64) -> Self {
        Self {
            source_session: request_id,
            request_id,
            snapshot_id: request_id,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionSelectionResult {
    pub context: SelectionContext,
    pub bounds: Rect,
}
#[derive(Default)]
pub struct RegionSelection {
    start: Option<Point>,
    current: Option<Point>,
    candidate: Option<Rect>,
    threshold: f64,
    screenshot_drag: Option<ScreenshotDrag>,
}

/// Track the last visible rectangle, which supplies the midpoint for the next
/// resize when the pointer folds back toward the pressed pixel.
enum ScreenshotDrag {
    Waiting,
    Initial(Rect),
    Resizing(Rect),
}

impl ScreenshotDrag {
    fn update(&mut self, start: Point, point: Point, dx: u32, dy: u32) {
        let previous = match *self {
            Self::Waiting if dx == 0 || dy == 0 || dx.max(dy) <= 2 => return,
            Self::Waiting => None,
            Self::Initial(_) if point == start => return,
            Self::Initial(rect) | Self::Resizing(rect) => Some(rect),
        };
        let (left, right) = Self::axis(start.x, point.x, previous.map(|r| (r.left, r.right)));
        let (top, bottom) = Self::axis(start.y, point.y, previous.map(|r| (r.top, r.bottom)));
        let rect = Rect {
            left,
            top,
            right,
            bottom,
        };
        *self = if previous.is_some() {
            Self::Resizing(rect)
        } else {
            Self::Initial(rect)
        };
    }

    fn bounds(&self) -> Option<Rect> {
        match *self {
            Self::Waiting => None,
            Self::Initial(rect) | Self::Resizing(rect) => Some(rect),
        }
    }

    fn axis(start: i32, point: i32, previous: Option<(i32, i32)>) -> (i32, i32) {
        let end = point.saturating_add(1);
        if let Some((min, max)) = previous {
            let center = i64::from(min) + i64::from(max);
            let pointer = 2 * i64::from(point);
            // A move into the near half of the old span uses the sampled
            // pixel as an edge. Retain one pixel when that edge collapses.
            if point > start && pointer < center {
                return if point - 1 == start {
                    (point, end)
                } else {
                    (start, point)
                };
            }
            if point < start && pointer >= center {
                return (end, start.saturating_add(1));
            }
        }
        (start.min(point), start.max(point).saturating_add(1))
    }
}

impl RegionSelection {
    pub fn begin(&mut self, point: Point) {
        self.candidate = None;
        self.start = Some(point);
        self.current = Some(point);
        self.screenshot_drag = None;
    }
    /// Small click jitter retains the pressed candidate; a drag never snaps back.
    pub fn begin_candidate(&mut self, point: Point, candidate: Option<Rect>, scale: f32) {
        self.begin(point);
        self.candidate = candidate;
        self.threshold = 4. * f64::from(scale.max(f32::EPSILON));
    }
    /// Start with the pressed candidate until a two-axis physical drag takes over.
    pub fn begin_screenshot(&mut self, point: Point, candidate: Option<Rect>) {
        self.begin(point);
        self.candidate = candidate;
        self.screenshot_drag = Some(ScreenshotDrag::Waiting);
    }
    pub fn update(&mut self, point: Point) {
        if let Some(start) = self.start {
            let dx = point.x.abs_diff(start.x);
            let dy = point.y.abs_diff(start.y);
            if let Some(drag) = &mut self.screenshot_drag {
                if self.current != Some(point) {
                    drag.update(start, point, dx, dy);
                    if drag.bounds().is_some() {
                        self.candidate = None;
                    }
                }
            } else if f64::from(dx.max(dy)) > self.threshold {
                self.candidate = None;
            }
            self.current = Some(point);
        }
    }
    pub fn cancel(&mut self) {
        self.start = None;
        self.current = None;
        self.candidate = None;
        self.screenshot_drag = None;
    }
    pub fn active(&self) -> bool {
        self.start.is_some()
    }
    /// The pointer has not drifted far enough to turn this click into a drag.
    pub fn candidate(&self) -> Option<Rect> {
        self.candidate
    }
    pub fn bounds(&self) -> Option<Rect> {
        if let Some(bounds) = self.candidate {
            return Some(bounds);
        }
        if let Some(drag) = &self.screenshot_drag {
            return drag.bounds();
        }
        let a = self.start?;
        let b = self.current?;
        Some(Rect {
            left: a.x.min(b.x),
            top: a.y.min(b.y),
            right: a.x.max(b.x),
            bottom: a.y.max(b.y),
        })
    }

    /// Return the pointer span once movement exceeds the threshold set on press.
    pub fn drag_bounds(&self) -> Option<Rect> {
        let a = self.start?;
        let b = self.current?;
        let distance = a.x.abs_diff(b.x).max(a.y.abs_diff(b.y));
        if f64::from(distance) <= self.threshold {
            return None;
        }
        self.bounds()
    }
    pub fn preview(&self, display: Rect) -> Option<Rect> {
        let b = self.bounds()?;
        Some(Rect {
            left: b.left.clamp(display.left, display.right),
            top: b.top.clamp(display.top, display.bottom),
            right: b.right.clamp(display.left, display.right),
            bottom: b.bottom.clamp(display.top, display.bottom),
        })
    }
    pub fn finish(
        &mut self,
        point: Point,
        context: SelectionContext,
    ) -> Option<RegionSelectionResult> {
        self.update(point);
        let bounds = self.bounds();
        self.cancel();
        bounds
            .filter(|b| b.right > b.left && b.bottom > b.top)
            .map(|bounds| RegionSelectionResult { context, bounds })
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_drag_preview_and_confirmation_include_both_physical_endpoints() {
        let first = Point { x: -20, y: -10 };
        let last = Point { x: 240, y: 170 };
        let expected = Rect {
            left: -20,
            top: -10,
            right: 241,
            bottom: 171,
        };
        let screen = Rect {
            left: 0,
            top: 0,
            right: 320,
            bottom: 240,
        };
        let context = SelectionContext::standalone(1);
        for (start, release) in [(first, last), (last, first)] {
            let mut gesture = RegionSelection::default();
            gesture.begin_screenshot(start, None);
            gesture.update(release);
            assert_eq!(gesture.bounds(), Some(expected));
            assert_eq!(
                gesture.preview(screen),
                Some(Rect {
                    left: 0,
                    top: 0,
                    ..expected
                })
            );
            assert_eq!(
                gesture.finish(release, context),
                Some(RegionSelectionResult {
                    context,
                    bounds: expected
                })
            );
        }
    }

    #[test]
    fn screenshot_axis_only_and_small_jitter_keep_candidate_but_thin_drag_can_replace_it() {
        let candidate = Rect {
            left: 0,
            top: 0,
            right: 600,
            bottom: 400,
        };
        let start = Point { x: 100, y: 80 };
        let context = SelectionContext::standalone(1);
        for release in [
            Point { x: 260, y: 80 },
            Point { x: 100, y: 240 },
            Point { x: 102, y: 82 },
        ] {
            let mut gesture = RegionSelection::default();
            gesture.begin_screenshot(start, Some(candidate));
            gesture.update(release);
            assert_eq!(gesture.candidate(), Some(candidate));
            assert_eq!(gesture.finish(release, context).unwrap().bounds, candidate);
        }
        let mut gesture = RegionSelection::default();
        gesture.begin_screenshot(start, Some(candidate));
        let release = Point { x: 103, y: 81 };
        assert_eq!(
            gesture.finish(release, context).unwrap().bounds,
            Rect {
                left: 100,
                top: 80,
                right: 104,
                bottom: 82
            }
        );
    }

    #[test]
    fn screenshot_foldback_uses_the_previous_visible_midpoint_on_each_axis() {
        let cases = &[
            ([(160, 120), (90, 60)].as_slice(), [0, 0, 91, 60]),
            (&[(160, 120), (140, 110), (90, 60)], [0, 0, 91, 61]),
            (&[(160, 120), (-10, 10)], [-10, 0, 1, 10]),
            (&[(160, 120), (0, 10), (-10, 10)], [-10, 0, 1, 11]),
            (&[(160, 120), (10, -10)], [0, -10, 10, 1]),
            (&[(160, 120), (-10, -10)], [-10, -10, 1, 1]),
            (&[(160, 120), (3, 1)], [0, 1, 3, 2]),
            (&[(160, 120), (0, 120)], [0, 0, 1, 121]),
            (&[(160, 120), (160, 0)], [0, 0, 161, 1]),
            (&[(160, 120), (80, 60), (40, 30)], [0, 0, 41, 31]),
            (&[(-80, -60), (-40, -30)], [-40, -30, 1, 1]),
            (&[(-81, -61), (-40, -30)], [-39, -29, 1, 1]),
            (&[(160, 120), (80, 60), (0, 0)], [0, 0, 1, 1]),
            (&[(160, 120), (0, 0)], [0, 0, 161, 121]),
        ];
        let start = Point { x: -130, y: 80 };
        for &(route, [left, top, right, bottom]) in cases {
            let mut gesture = RegionSelection::default();
            gesture.begin_screenshot(start, None);
            let mut release = start;
            for &(dx, dy) in route {
                release = Point {
                    x: start.x + dx,
                    y: start.y + dy,
                };
                gesture.update(release);
            }
            let expected = Rect {
                left: start.x + left,
                top: start.y + top,
                right: start.x + right,
                bottom: start.y + bottom,
            };
            assert_eq!(gesture.bounds(), Some(expected), "{route:?}");
            let confirmed = gesture.finish(release, SelectionContext::standalone(1));
            assert_eq!(confirmed.unwrap().bounds, expected, "{route:?}");
        }
    }

    #[test]
    fn window_click_jitter_and_drag_threshold_preserve_the_original_origin() {
        let window = Rect {
            left: -100,
            top: -50,
            right: 200,
            bottom: 150,
        };
        let start = Point { x: -20, y: 10 };
        let context = SelectionContext::standalone(7);
        for scale in [1., 1.25] {
            let threshold = (4. * scale) as i32;
            let mut g = RegionSelection::default();
            g.begin_candidate(start, Some(window), scale);
            assert_eq!(g.bounds(), Some(window));
            assert_eq!(
                g.finish(
                    Point {
                        x: start.x + threshold,
                        y: start.y
                    },
                    context
                )
                .unwrap()
                .bounds,
                window
            );
            assert!(!g.active());
            g.begin_candidate(start, Some(window), scale);
            g.update(Point {
                x: start.x + threshold + 1,
                y: start.y + 20,
            });
            g.update(Point {
                x: start.x + 1,
                y: start.y + 2,
            });
            assert_eq!(
                g.finish(
                    Point {
                        x: start.x + 1,
                        y: start.y + 2
                    },
                    context
                )
                .unwrap()
                .bounds,
                Rect {
                    left: -20,
                    top: 10,
                    right: -19,
                    bottom: 12
                }
            );
            g.begin_candidate(start, Some(window), scale);
            g.cancel();
            assert_eq!(g.finish(start, context), None);
            g.begin_candidate(start, None, scale);
            assert!(g.finish(Point { x: -19, y: 11 }, context).is_some());
        }
    }
    #[test]
    fn four_directions_cross_negative_origin_and_clip_each_monitor() {
        let context = SelectionContext {
            source_session: 11,
            request_id: 12,
            snapshot_id: 13,
        };
        for (a, b) in [
            (Point { x: -30, y: -20 }, Point { x: 70, y: 80 }),
            (Point { x: 70, y: -20 }, Point { x: -30, y: 80 }),
            (Point { x: -30, y: 80 }, Point { x: 70, y: -20 }),
            (Point { x: 70, y: 80 }, Point { x: -30, y: -20 }),
        ] {
            let mut g = RegionSelection::default();
            g.begin(a);
            g.update(b);
            assert_eq!(
                g.preview(Rect {
                    left: 0,
                    top: 0,
                    right: 100,
                    bottom: 100
                }),
                Some(Rect {
                    left: 0,
                    top: 0,
                    right: 70,
                    bottom: 80
                })
            );
            assert_eq!(
                g.finish(b, context),
                Some(RegionSelectionResult {
                    context,
                    bounds: Rect {
                        left: -30,
                        top: -20,
                        right: 70,
                        bottom: 80
                    }
                })
            );
            assert_eq!(g.bounds(), None);
        }
    }
    #[test]
    fn zero_area_or_cancel_does_not_submit_and_next_drag_still_works() {
        let c = SelectionContext::standalone(1);
        let mut g = RegionSelection::default();
        g.begin(Point { x: 2, y: 3 });
        assert!(g.finish(Point { x: 2, y: 9 }, c).is_none());
        g.begin(Point { x: 2, y: 3 });
        g.cancel();
        assert!(g.finish(Point { x: 9, y: 9 }, c).is_none());
        g.begin(Point { x: 2, y: 3 });
        assert!(g.finish(Point { x: 9, y: 9 }, c).is_some());
    }
}

/// Adjustment selected by the crop hit test, retained throughout the gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionAdjustment {
    Move,
    Resize(usize),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RegionDragKeys {
    pub shift: bool,
    pub alt: bool,
    pub space: bool,
}

struct RegionDrag {
    original: Rect,
    anchor: Rect,
    start: Point,
    last: Point,
    handle: Option<usize>,
    translating: bool,
    rebased: bool,
}

/// A physical-pixel crop operation. Resize keeps the top-left corner fixed;
/// directional nudges move one edge independently of the pointer aspect lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionNudge {
    Move { dx: i32, dy: i32 },
    Resize { dw: i32, dh: i32 },
    Expand { dx: i32, dy: i32 },
    Contract { dx: i32, dy: i32 },
    Scroll { steps: i32 },
}

impl RegionNudge {
    pub(super) fn resize_edges(self, bounds: Rect, desktop: Rect) -> Option<Rect> {
        match self {
            Self::Expand { dx, dy } | Self::Contract { dx, dy } => Some(RegionEditor::nudge_edges(
                bounds,
                dx,
                dy,
                desktop,
                matches!(self, Self::Expand { .. }),
            )),
            Self::Scroll { steps } => {
                Some(RegionEditor::scroll_bounds(bounds, steps, None, desktop))
            }
            _ => None,
        }
    }
}

/// Mutable crop rectangle. Content remains in screen coordinates when the crop changes.
#[derive(Default)]
pub struct RegionEditor {
    bounds: Option<Rect>,
    aspect: Option<AspectRatio>,
    drag: Option<RegionDrag>,
    keyboard_origin: Option<Rect>,
}
impl RegionEditor {
    pub fn new(bounds: Rect) -> Self {
        Self {
            bounds: Some(bounds),
            aspect: None,
            drag: None,
            keyboard_origin: None,
        }
    }
    pub fn bounds(&self) -> Option<Rect> {
        self.bounds
    }
    pub fn select_display(&mut self, bounds: Rect) -> bool {
        if self.dragging()
            || self.keyboard_adjusting()
            || self.bounds == Some(bounds)
            || bounds.left >= bounds.right
            || bounds.top >= bounds.bottom
        {
            return false;
        }
        self.aspect = self.aspect.map(|_| {
            AspectRatio::new(
                (i64::from(bounds.right) - i64::from(bounds.left)) as u64,
                (i64::from(bounds.bottom) - i64::from(bounds.top)) as u64,
            )
        });
        self.bounds = Some(bounds);
        true
    }
    pub fn aspect(&self) -> Option<AspectRatio> {
        self.aspect
    }
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    pub fn adjustment(&self) -> Option<RegionAdjustment> {
        self.drag.as_ref().map(|d| match d.handle {
            Some(handle) if !d.translating => RegionAdjustment::Resize(handle),
            _ => RegionAdjustment::Move,
        })
    }
    /// Shared hit contract for pointer handling and cursor feedback; handles take priority.
    pub fn hit(&self, point: Point, scale: f32, allow_body: bool) -> Option<RegionAdjustment> {
        let b = self.bounds?;
        let geometry = super::annotation::Bounds {
            left: b.left as f32,
            top: b.top as f32,
            right: b.right as f32,
            bottom: b.bottom as f32,
        };
        let handle = geometry.handles().iter().position(|&(x, y)| {
            (x - point.x as f32).abs() <= 9. * scale && (y - point.y as f32).abs() <= 9. * scale
        });
        let body = allow_body
            && point.x >= b.left
            && point.x < b.right
            && point.y >= b.top
            && point.y < b.bottom;
        handle
            .map(RegionAdjustment::Resize)
            .or(body.then_some(RegionAdjustment::Move))
    }
    pub fn begin(&mut self, point: Point, scale: f32, allow_body: bool) -> bool {
        if self.keyboard_origin.is_some() {
            return false;
        }
        let Some(hit) = self.hit(point, scale, allow_body) else {
            return false;
        };
        let handle = match hit {
            RegionAdjustment::Move => None,
            RegionAdjustment::Resize(h) => Some(h),
        };
        let original = self.bounds.unwrap();
        self.drag = Some(RegionDrag {
            original,
            anchor: original,
            start: point,
            last: point,
            handle,
            translating: false,
            rebased: false,
        });
        true
    }
    pub fn update(&mut self, point: Point, desktop: Rect) {
        self.update_with_keys(point, desktop, RegionDragKeys::default());
    }

    /// Keep cancellation anchored to the press while rebasing the live resize at Space transitions.
    pub fn update_with_keys(&mut self, point: Point, desktop: Rect, keys: RegionDragKeys) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        let translating = keys.space && drag.handle.is_some();
        if translating != drag.translating {
            drag.anchor = self.bounds.unwrap();
            drag.start = drag.last;
            drag.translating = translating;
            drag.rebased = true;
        }
        drag.last = point;
        let b = drag.anchor;
        let start = drag.start;
        let mut dx = point.x.saturating_sub(start.x);
        let mut dy = point.y.saturating_sub(start.y);
        let handle = drag.handle.filter(|_| !translating);
        let Some(handle) = handle else {
            if keys.shift {
                if dx.unsigned_abs() >= dy.unsigned_abs() {
                    dy = 0
                } else {
                    dx = 0
                }
            }
            self.bounds = Some(translated(b, dx, dy, desktop));
            return;
        };
        let aspect = if keys.shift {
            Some(AspectRatio::new(1, 1))
        } else {
            self.aspect
        };
        if keys.alt {
            self.bounds = Some(symmetric_drag(b, dx, dy, handle, aspect, desktop));
            return;
        }
        if let Some(aspect) = aspect {
            self.bounds = Some(aspect.dragged(b, start, point, handle, desktop));
            return;
        }
        let geometry = super::annotation::Bounds {
            left: b.left as f32,
            top: b.top as f32,
            right: b.right as f32,
            bottom: b.bottom as f32,
        };
        let target = if drag.rebased {
            let (x, y) = geometry.handles()[handle];
            (x + dx as f32, y + dy as f32)
        } else {
            (point.x as f32, point.y as f32)
        };
        let changed = geometry.resized(handle, target);
        self.bounds = Some(Rect {
            left: (changed.left.round() as i32).max(desktop.left),
            top: (changed.top.round() as i32).max(desktop.top),
            right: (changed.right.round() as i32).min(desktop.right),
            bottom: (changed.bottom.round() as i32).min(desktop.bottom),
        });
    }
    pub fn keyboard_adjusting(&self) -> bool {
        self.keyboard_origin.is_some()
    }
    /// Each wheel step shifts opposite edges by one physical pixel around the same center.
    pub fn scroll(&mut self, steps: i32, desktop: Rect) -> bool {
        let Some(b) = self.bounds else { return false };
        if steps == 0 || self.dragging() || self.keyboard_adjusting() {
            return false;
        }
        let next = Self::scroll_bounds(b, steps, self.aspect, desktop);
        self.bounds = Some(next);
        next != b
    }
    fn scroll_bounds(b: Rect, steps: i32, aspect: Option<AspectRatio>, desktop: Rect) -> Rect {
        let change = 2 * i64::from(steps);
        let width = i64::from(b.right) - i64::from(b.left) + change;
        let height = i64::from(b.bottom) - i64::from(b.top) + change;
        centered(b, width, height, aspect, SizeAxis::Width, desktop)
    }
    pub fn begin_keyboard(&mut self) -> bool {
        if self.drag.is_some() || self.bounds.is_none() {
            return false;
        }
        if self.keyboard_origin.is_none() {
            self.keyboard_origin = self.bounds;
        }
        true
    }
    /// Apply one message without DPI scaling; return whether geometry actually changed.
    pub fn nudge(&mut self, action: RegionNudge, desktop: Rect) -> bool {
        if self.keyboard_origin.is_none() {
            return false;
        }
        let b = self.bounds.unwrap();
        let next = match action {
            RegionNudge::Move { dx, dy } => translated(b, dx, dy, desktop),
            RegionNudge::Resize { dw, dh } => self.resized(
                b,
                i64::from(b.right) - i64::from(b.left) + i64::from(dw),
                i64::from(b.bottom) - i64::from(b.top) + i64::from(dh),
                if dw != 0 {
                    SizeAxis::Width
                } else {
                    SizeAxis::Height
                },
                desktop,
            ),
            RegionNudge::Expand { dx, dy } => Self::nudge_edges(b, dx, dy, desktop, true),
            RegionNudge::Contract { dx, dy } => Self::nudge_edges(b, dx, dy, desktop, false),
            RegionNudge::Scroll { steps } => Self::scroll_bounds(b, steps, self.aspect, desktop),
        };
        self.bounds = Some(next);
        next != b
    }
    /// Set physical dimensions atomically, keeping the origin and clamping to the desktop.
    /// Active pointer/keyboard transactions must be finished before applying a draft.
    pub fn set_size(&mut self, width: u64, height: u64, desktop: Rect) -> bool {
        if self.drag.is_some() || self.keyboard_origin.is_some() {
            return false;
        }
        let Some(b) = self.bounds else { return false };
        let next = self.resized(
            b,
            width.min(i64::MAX as u64) as i64,
            height.min(i64::MAX as u64) as i64,
            SizeAxis::Width,
            desktop,
        );
        self.bounds = Some(next);
        next != b
    }
    /// Atomically apply a numeric draft and its constraint, outside active gestures.
    /// The return value reports geometry changes; constraint-only changes return false.
    pub fn apply_size(
        &mut self,
        width: u64,
        height: u64,
        aspect: Option<AspectRatio>,
        axis: SizeAxis,
        desktop: Rect,
    ) -> bool {
        self.apply_geometry((width, height), None, aspect, axis, desktop)
    }

    /// Apply a signed desktop origin and physical dimensions in one transaction.
    /// An explicitly positioned rectangle is sized first, then clamped as a whole.
    pub fn apply_geometry(
        &mut self,
        (width, height): (u64, u64),
        origin: Option<Point>,
        aspect: Option<AspectRatio>,
        axis: SizeAxis,
        desktop: Rect,
    ) -> bool {
        let Some(b) = self.bounds else {
            return false;
        };
        if self.dragging()
            || self.keyboard_adjusting()
            || desktop.left >= desktop.right
            || desktop.top >= desktop.bottom
        {
            return false;
        }
        if origin.is_none()
            && self.aspect == aspect
            && width == (i64::from(b.right) - i64::from(b.left)) as u64
            && height == (i64::from(b.bottom) - i64::from(b.top)) as u64
        {
            return false;
        }
        self.aspect = aspect;
        let anchor = if origin.is_some() { desktop } else { b };
        let placed = self.resized(
            anchor,
            width.min(i64::MAX as u64) as i64,
            height.min(i64::MAX as u64) as i64,
            axis,
            desktop,
        );
        let next = origin.map_or(placed, |p| positioned(placed, p, desktop));
        self.bounds = Some(next);
        next != b
    }
    /// Move a numeric position draft without altering the confirmed dimensions.
    pub fn apply_position(&mut self, origin: Point, desktop: Rect) -> bool {
        let Some(bounds) = self.bounds else {
            return false;
        };
        if self.dragging()
            || self.keyboard_adjusting()
            || i64::from(bounds.right) - i64::from(bounds.left)
                > i64::from(desktop.right) - i64::from(desktop.left)
            || i64::from(bounds.bottom) - i64::from(bounds.top)
                > i64::from(desktop.bottom) - i64::from(desktop.top)
        {
            return false;
        }
        let next = positioned(bounds, origin, desktop);
        self.bounds = Some(next);
        next != bounds
    }
    fn resized(&self, b: Rect, width: i64, height: i64, axis: SizeAxis, desktop: Rect) -> Rect {
        let Some(aspect) = self.aspect else {
            return resized(b, width, height, desktop);
        };
        let (w, h) = aspect.fit(
            axis,
            match axis {
                SizeAxis::Width => width,
                SizeAxis::Height => height,
            }
            .max(1) as u64,
            (i64::from(desktop.right) - i64::from(b.left)).max(1) as u64,
            (i64::from(desktop.bottom) - i64::from(b.top)).max(1) as u64,
        );
        Rect {
            right: (i64::from(b.left) + w as i64) as i32,
            bottom: (i64::from(b.top) + h as i64) as i32,
            ..b
        }
    }
    pub(super) fn nudge_edges(b: Rect, dx: i32, dy: i32, desktop: Rect, expand: bool) -> Rect {
        if dx == 0 && dy == 0 {
            return b;
        }
        let width = (i64::from(b.right) - i64::from(b.left)) as u64;
        let height = (i64::from(b.bottom) - i64::from(b.top)) as u64;
        let max_width = if dx < 0 {
            i64::from(b.right) - i64::from(desktop.left)
        } else {
            i64::from(desktop.right) - i64::from(b.left)
        }
        .max(1) as u64;
        let max_height = if dy < 0 {
            i64::from(b.bottom) - i64::from(desktop.top)
        } else {
            i64::from(desktop.bottom) - i64::from(b.top)
        }
        .max(1) as u64;
        let nudge_dimension = |size: u64, delta: i32, maximum| {
            let amount = u64::from(delta.unsigned_abs());
            if expand {
                (size + amount).min(maximum)
            } else {
                size.saturating_sub(amount).max(1)
            }
        };
        let w = nudge_dimension(width, dx, max_width);
        let h = nudge_dimension(height, dy, max_height);
        if (w, h) == (width, height) {
            return b;
        }
        let left = if dx < 0 {
            i64::from(b.right) - w as i64
        } else {
            i64::from(b.left)
        };
        let top = if dy < 0 {
            i64::from(b.bottom) - h as i64
        } else {
            i64::from(b.top)
        };
        Rect {
            left: left as i32,
            top: top as i32,
            right: (left + w as i64) as i32,
            bottom: (top + h as i64) as i32,
        }
    }
    pub fn finish_keyboard(&mut self) {
        self.keyboard_origin = None;
    }
    pub fn cancel_keyboard(&mut self) -> bool {
        if let Some(original) = self.keyboard_origin.take() {
            self.bounds = Some(original);
            true
        } else {
            false
        }
    }
    pub fn finish(&mut self) {
        self.drag = None;
    }
    pub fn cancel(&mut self) -> bool {
        if let Some(drag) = self.drag.take() {
            self.bounds = Some(drag.original);
            true
        } else {
            false
        }
    }
}

fn resized(b: Rect, width: i64, height: i64, desktop: Rect) -> Rect {
    Rect {
        right: (i64::from(b.left)
            + width.clamp(1, (i64::from(desktop.right) - i64::from(b.left)).max(1)))
            as i32,
        bottom: (i64::from(b.top)
            + height.clamp(1, (i64::from(desktop.bottom) - i64::from(b.top)).max(1)))
            as i32,
        ..b
    }
}

fn symmetric_drag(
    b: Rect,
    dx: i32,
    dy: i32,
    handle: usize,
    aspect: Option<AspectRatio>,
    desktop: Rect,
) -> Rect {
    let dx = i64::from(dx)
        * match handle {
            0 | 3 | 5 => -2,
            2 | 4 | 7 => 2,
            _ => 0,
        };
    let dy = i64::from(dy)
        * match handle {
            0..=2 => -2,
            5..=7 => 2,
            _ => 0,
        };
    if dx == 0 && dy == 0 {
        return b;
    }
    let width = i64::from(b.right) - i64::from(b.left);
    let height = i64::from(b.bottom) - i64::from(b.top);
    let axis =
        if i128::from(dx.abs()) * i128::from(height) >= i128::from(dy.abs()) * i128::from(width) {
            SizeAxis::Width
        } else {
            SizeAxis::Height
        };
    centered(b, width + dx, height + dy, aspect, axis, desktop)
}

fn centered(
    b: Rect,
    width: i64,
    height: i64,
    aspect: Option<AspectRatio>,
    axis: SizeAxis,
    desktop: Rect,
) -> Rect {
    let x = i64::from(b.left) + i64::from(b.right);
    let y = i64::from(b.top) + i64::from(b.bottom);
    let capacity = |center: i64, low: i32, high: i32| {
        (center - 2 * i64::from(low))
            .min(2 * i64::from(high) - center)
            .max(1)
    };
    let mw = capacity(x, desktop.left, desktop.right);
    let mh = capacity(y, desktop.top, desktop.bottom);
    let (w, h) = match aspect {
        Some(ratio) => {
            let value = match axis {
                SizeAxis::Width => width,
                SizeAxis::Height => height,
            };
            let (w, h) = ratio.fit(axis, value.max(1) as u64, mw as u64, mh as u64);
            (w as i64, h as i64)
        }
        None => (
            width.clamp(2 - x.rem_euclid(2), mw),
            height.clamp(2 - y.rem_euclid(2), mh),
        ),
    };
    let left = (x - w).div_euclid(2);
    let top = (y - h).div_euclid(2);
    Rect {
        left: left as i32,
        top: top as i32,
        right: (left + w) as i32,
        bottom: (top + h) as i32,
    }
}

fn positioned(b: Rect, origin: Point, desktop: Rect) -> Rect {
    let width = i64::from(b.right) - i64::from(b.left);
    let height = i64::from(b.bottom) - i64::from(b.top);
    let left = i64::from(origin.x).clamp(i64::from(desktop.left), i64::from(desktop.right) - width);
    let top = i64::from(origin.y).clamp(i64::from(desktop.top), i64::from(desktop.bottom) - height);
    Rect {
        left: left as i32,
        top: top as i32,
        right: (left + width) as i32,
        bottom: (top + height) as i32,
    }
}

/// Move the entire selection while keeping its bounds inside the desktop.
pub fn translated(b: Rect, dx: i32, dy: i32, desktop: Rect) -> Rect {
    let dx = dx.clamp(desktop.left - b.left, desktop.right - b.right);
    let dy = dy.clamp(desktop.top - b.top, desktop.bottom - b.bottom);
    Rect {
        left: b.left + dx,
        right: b.right + dx,
        top: b.top + dy,
        bottom: b.bottom + dy,
    }
}

#[cfg(test)]
mod editor_tests {
    use super::*;
    #[test]
    fn numeric_position_clamps_the_whole_rectangle_at_negative_desktop_edges() {
        let desktop = Rect {
            left: -800,
            top: -600,
            right: 900,
            bottom: 700,
        };
        let mut editor = RegionEditor::default();
        editor.select_display(Rect {
            left: 30,
            top: 40,
            right: 150,
            bottom: 100,
        });
        let aspect = Some(AspectRatio::new(2, 1));
        assert!(editor.apply_geometry(
            (400, 200),
            Some(Point { x: -950, y: 690 }),
            aspect,
            SizeAxis::Width,
            desktop,
        ));
        assert_eq!(
            editor.bounds(),
            Some(Rect {
                left: -800,
                top: 500,
                right: -400,
                bottom: 700
            })
        );
        assert_eq!(editor.aspect(), aspect);
    }
    #[test]
    fn screenshot_drag_keys_rebase_without_changing_the_cancel_origin() {
        let b = Rect {
            left: -200,
            top: -100,
            right: 120,
            bottom: 120,
        };
        let desktop = Rect {
            left: -500,
            top: -500,
            right: 500,
            bottom: 500,
        };
        let mut e = RegionEditor::new(b);
        let shift = RegionDragKeys {
            shift: true,
            ..Default::default()
        };
        let alt = RegionDragKeys {
            alt: true,
            ..Default::default()
        };
        let space = RegionDragKeys {
            space: true,
            ..Default::default()
        };
        assert!(e.begin(Point { x: 0, y: 0 }, 1., true));
        e.update_with_keys(Point { x: 65, y: 35 }, desktop, shift);
        assert_eq!(e.bounds(), Some(translated(b, 65, 0, desktop)));
        assert!(e.cancel());

        let corner = Point {
            x: b.right,
            y: b.bottom,
        };
        assert!(e.begin(corner, 1., true));
        let target = Point {
            x: corner.x + 67,
            y: corner.y + 37,
        };
        e.update_with_keys(target, desktop, shift);
        assert_eq!(
            e.bounds(),
            Some(Rect {
                right: 187,
                bottom: 287,
                ..b
            })
        );
        e.update_with_keys(target, desktop, alt);
        assert_eq!(
            e.bounds(),
            Some(Rect {
                left: -267,
                top: -137,
                right: 187,
                bottom: 157
            })
        );
        assert!(e.cancel());

        assert!(e.begin(corner, 1., true));
        e.update(Point { x: 124, y: 124 }, desktop);
        e.update_with_keys(target, desktop, space);
        let moved = Rect {
            left: -137,
            top: -67,
            right: 187,
            bottom: 157,
        };
        assert_eq!(e.bounds(), Some(moved));
        assert_eq!(e.adjustment(), Some(RegionAdjustment::Move));
        e.update(target, desktop);
        assert_eq!(e.bounds(), Some(moved));
        e.update(Point { x: 191, y: 160 }, desktop);
        assert_eq!(
            e.bounds(),
            Some(Rect {
                right: 191,
                bottom: 160,
                ..moved
            })
        );
        assert!(e.cancel());
        assert_eq!(e.bounds(), Some(b));
    }

    #[test]
    fn wheel_keeps_the_center_at_negative_coordinates_and_never_inverts_an_edge() {
        let b = Rect {
            left: -11,
            top: -10,
            right: 11,
            bottom: 11,
        };
        let desktop = Rect {
            left: -40,
            top: -30,
            right: 40,
            bottom: 31,
        };
        let mut e = RegionEditor::new(b);
        assert!(e.scroll(1, desktop));
        assert_eq!(
            e.bounds(),
            Some(Rect {
                left: -12,
                top: -11,
                right: 12,
                bottom: 12
            })
        );
        assert!(e.scroll(-1, desktop));
        assert_eq!(e.bounds(), Some(b));
        assert!(e.scroll(i32::MIN, desktop));
        assert_eq!(
            e.bounds(),
            Some(Rect {
                left: -1,
                top: 0,
                right: 1,
                bottom: 1
            })
        );
        assert!(!e.scroll(-1, desktop));
        assert!(e.scroll(i32::MAX, desktop));
        assert_eq!(e.bounds(), Some(desktop));
    }

    #[test]
    fn display_shortcut_uses_physical_monitor_bounds_and_cycles_the_desktop() {
        let left = Rect {
            left: -1920,
            top: -200,
            right: 0,
            bottom: 880,
        };
        let primary = Rect {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
        };
        let all = Rect {
            left: -1920,
            top: -200,
            right: 2560,
            bottom: 1440,
        };
        let displays = [primary, left];
        let mut cycle = DisplaySelection::default();
        assert_eq!(cycle.next(&displays, Point { x: -10, y: 1430 }), None);
        assert_eq!(cycle.next(&displays, Point { x: -10, y: 240 }), Some(left));
        assert_eq!(cycle.next(&displays, Point { x: -10, y: 240 }), Some(all));
        assert_eq!(
            cycle.next(&displays, Point { x: 100, y: 240 }),
            Some(primary)
        );
    }
    #[test]
    fn keyboard_expansion_changes_only_the_directional_edge_and_respects_desktop() {
        let desktop = Rect {
            left: -100,
            top: -50,
            right: 100,
            bottom: 100,
        };
        let original = Rect {
            left: -20,
            top: -10,
            right: 20,
            bottom: 10,
        };
        let mut editor = RegionEditor::new(original);
        assert!(editor.begin_keyboard());
        assert!(editor.nudge(RegionNudge::Expand { dx: -1, dy: 0 }, desktop));
        assert_eq!(
            editor.bounds(),
            Some(Rect {
                left: -21,
                ..original
            })
        );
        assert!(editor.nudge(RegionNudge::Expand { dx: 0, dy: -100 }, desktop));
        let clamped = Rect {
            left: -21,
            top: -50,
            ..original
        };
        assert_eq!(editor.bounds(), Some(clamped));
        assert!(!editor.nudge(RegionNudge::Expand { dx: 0, dy: -1 }, desktop));
        assert!(editor.cancel_keyboard());
        assert_eq!(editor.bounds(), Some(original));
    }

    #[test]
    fn keyboard_contraction_stops_at_one_pixel_and_leaves_the_other_edges_fixed() {
        let original = Rect {
            left: -20,
            top: -10,
            right: 20,
            bottom: 10,
        };
        for (dx, dy, expected) in [
            (
                -40,
                0,
                Rect {
                    left: 19,
                    ..original
                },
            ),
            (
                40,
                0,
                Rect {
                    right: -19,
                    ..original
                },
            ),
            (0, -40, Rect { top: 9, ..original }),
            (
                0,
                40,
                Rect {
                    bottom: -9,
                    ..original
                },
            ),
        ] {
            let mut editor = RegionEditor::new(original);
            assert!(editor.begin_keyboard());
            let action = RegionNudge::Contract { dx, dy };
            assert!(editor.nudge(action, original));
            assert_eq!(editor.bounds(), Some(expected));
            assert!(!editor.nudge(action, original));
            assert!(editor.cancel_keyboard());
            assert_eq!(editor.bounds(), Some(original));
        }
    }

    #[test]
    fn absolute_size_shares_resize_limits_and_preserves_transactions() {
        let desktop = Rect {
            left: -1920,
            top: -200,
            right: 2560,
            bottom: 1440,
        };
        let original = Rect {
            left: -50,
            top: -10,
            right: 150,
            bottom: 90,
        };
        let mut e = RegionEditor::new(original);
        assert!(!e.set_size(200, 100, desktop));
        assert!(e.set_size(0, 0, desktop));
        assert_eq!(
            e.bounds(),
            Some(Rect {
                right: -49,
                bottom: -9,
                ..original
            })
        );
        assert!(e.set_size(u64::MAX, u64::MAX, desktop));
        assert_eq!(
            e.bounds(),
            Some(Rect {
                right: desktop.right,
                bottom: desktop.bottom,
                ..original
            })
        );
        assert!(!e.set_size(u64::MAX, u64::MAX, desktop));
        for (w, h) in [(1, 1), (201, 110), (999999, 999999)] {
            let mut absolute = RegionEditor::new(original);
            absolute.set_size(w, h, desktop);
            let mut relative = RegionEditor::new(original);
            relative.begin_keyboard();
            relative.nudge(
                RegionNudge::Resize {
                    dw: w as i32 - 200,
                    dh: h as i32 - 100,
                },
                desktop,
            );
            assert_eq!(absolute.bounds(), relative.bounds());
        }
        e = RegionEditor::new(original);
        e.begin_keyboard();
        assert!(!e.set_size(20, 30, desktop));
        e.cancel_keyboard();
        assert_eq!(e.bounds(), Some(original));
        assert!(e.begin(Point { x: 0, y: 0 }, 1., true));
        assert!(!e.set_size(20, 30, desktop));
        e.cancel();
        assert_eq!(e.bounds(), Some(original));
    }

    #[test]
    fn keyboard_physical_steps_limits_and_cancel_snapshot() {
        let desktop = Rect {
            left: -1920,
            top: -200,
            right: 2560,
            bottom: 1440,
        };
        let original = Rect {
            left: -30,
            top: 50,
            right: 170,
            bottom: 150,
        };
        for step in [1, 10] {
            for (dx, dy) in [(-step, 0), (step, 0), (0, -step), (0, step)] {
                let mut e = RegionEditor::new(original);
                assert!(!e.nudge(RegionNudge::Move { dx, dy }, desktop));
                assert!(e.begin_keyboard());
                assert!(e.nudge(RegionNudge::Move { dx, dy }, desktop));
                let b = e.bounds().unwrap();
                assert_eq!(
                    b,
                    Rect {
                        left: original.left + dx,
                        right: original.right + dx,
                        top: original.top + dy,
                        bottom: original.bottom + dy
                    }
                );
                assert!(e.begin_keyboard()); // repeats retain the first snapshot
                assert!(e.nudge(
                    RegionNudge::Resize {
                        dw: step,
                        dh: -step
                    },
                    desktop
                ));
                assert!(e.cancel_keyboard());
                assert_eq!(e.bounds(), Some(original));
                assert!(!e.cancel_keyboard());
            }
            for (dw, dh) in [(-step, 0), (step, 0), (0, -step), (0, step)] {
                let mut e = RegionEditor::new(original);
                e.begin_keyboard();
                assert!(e.nudge(RegionNudge::Resize { dw, dh }, desktop));
                assert_eq!(
                    e.bounds(),
                    Some(Rect {
                        right: original.right + dw,
                        bottom: original.bottom + dh,
                        ..original
                    })
                );
                e.finish_keyboard();
                assert!(!e.cancel_keyboard());
            }
        }
        let mut e = RegionEditor::new(original);
        e.begin_keyboard();
        e.nudge(
            RegionNudge::Move {
                dx: i32::MIN,
                dy: i32::MAX,
            },
            desktop,
        );
        let edge = e.bounds().unwrap();
        assert_eq!((edge.left, edge.bottom), (desktop.left, desktop.bottom));
        assert_eq!((edge.right - edge.left, edge.bottom - edge.top), (200, 100));
        assert!(!e.nudge(RegionNudge::Move { dx: -10, dy: 10 }, desktop));
        e.nudge(
            RegionNudge::Resize {
                dw: i32::MIN,
                dh: i32::MIN,
            },
            desktop,
        );
        let tiny = e.bounds().unwrap();
        assert_eq!((tiny.right - tiny.left, tiny.bottom - tiny.top), (1, 1));
        assert!(!e.nudge(RegionNudge::Resize { dw: -1, dh: -10 }, desktop));
        e.nudge(
            RegionNudge::Resize {
                dw: i32::MAX,
                dh: i32::MAX,
            },
            desktop,
        );
        assert_eq!(
            e.bounds(),
            Some(Rect {
                right: desktop.right,
                bottom: desktop.bottom,
                ..tiny
            })
        );
        assert!(!e.nudge(RegionNudge::Resize { dw: 10, dh: 10 }, desktop));
        e.cancel_keyboard();
        assert_eq!(e.bounds(), Some(original));
    }
    #[test]
    fn pointer_and_keyboard_transactions_are_exclusive() {
        let b = Rect {
            left: 0,
            top: 0,
            right: 100,
            bottom: 100,
        };
        let mut e = RegionEditor::new(b);
        assert!(e.begin(Point { x: 50, y: 50 }, 1., true));
        assert!(!e.begin_keyboard());
        e.finish();
        assert!(e.begin_keyboard());
        assert!(!e.begin(Point { x: 50, y: 50 }, 1., true));
        e.finish_keyboard();
        assert!(e.begin(Point { x: 50, y: 50 }, 1., true));
        assert!(!RegionEditor::default().begin_keyboard());
    }
    #[test]
    fn crop_move_resize_all_handles_cancel_and_limits() {
        let original = Rect {
            left: -50,
            top: -30,
            right: 50,
            bottom: 30,
        };
        let desktop = Rect {
            left: -100,
            top: -100,
            right: 100,
            bottom: 100,
        };
        for handle in 0..8 {
            let geometry = super::super::annotation::Bounds {
                left: -50.,
                top: -30.,
                right: 50.,
                bottom: 30.,
            };
            let (x, y) = geometry.handles()[handle];
            let mut edit = RegionEditor::new(original);
            for scale in [1., 1.25] {
                assert_eq!(
                    edit.hit(
                        Point {
                            x: x as i32,
                            y: y as i32
                        },
                        scale,
                        true
                    ),
                    Some(RegionAdjustment::Resize(handle))
                );
            }
            assert!(edit.begin(
                Point {
                    x: x as i32,
                    y: y as i32
                },
                1.25,
                false
            ));
            assert_eq!(edit.adjustment(), Some(RegionAdjustment::Resize(handle)));
            edit.update(
                Point {
                    x: (x + 15.) as i32,
                    y: (y + 10.) as i32,
                },
                desktop,
            );
            assert_ne!(edit.bounds(), Some(original));
            assert_eq!(edit.adjustment(), Some(RegionAdjustment::Resize(handle)));
            assert!(edit.cancel());
            assert_eq!(edit.adjustment(), None);
            assert_eq!(edit.bounds(), Some(original));
        }
        let mut edit = RegionEditor::new(original);
        assert_eq!(edit.hit(Point { x: 0, y: 0 }, 1., false), None);
        assert_eq!(edit.hit(Point { x: 90, y: 90 }, 1., true), None);
        assert!(edit.begin(Point { x: 0, y: 0 }, 1., true));
        assert_eq!(edit.adjustment(), Some(RegionAdjustment::Move));
        edit.update(Point { x: 500, y: 500 }, desktop);
        edit.finish();
        assert_eq!(
            edit.bounds(),
            Some(Rect {
                left: 0,
                top: 40,
                right: 100,
                bottom: 100
            })
        );
        assert!(!edit.cancel());
    }
}
