//! Draft input for changing the frozen selection while keeping the annotation session open.
use super::*;
use crate::screen_interaction::size_label;
use lexift_core::domain::{
    screenshot::MaskChange,
    screenshot_combine::Mode,
    screenshot_freehand::Stroke,
    screenshot_windows::{DraftOutput, OutsideDrag, Selection},
};

pub(super) struct Draft {
    mode: Mode,
    shape: Shape,
    points: Vec<Point>,
    hover: Option<Point>,
    stroke: Option<Stroke>,
    windows: Option<Arc<Selection>>,
    window_output_reserved: bool,
    last_click: Option<(Point, Instant)>,
}

pub(super) struct Move {
    session: u64,
    request: u64,
    press: Point,
    from: Rect,
    to: Rect,
    current: Point,
    kind: MoveKind,
    phase: MovePhase,
    output_after_commit: Option<ScreenshotOutput>,
}

#[derive(Clone, Copy)]
enum MoveKind {
    Translate,
    DismissFreehand,
    ResizeWindow(OutsideDrag),
}

#[derive(Clone, Copy)]
pub(in crate::annotation) enum MaskMotion {
    Translation(Point),
    Resize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MovePhase {
    Held,
    Ending,
    Preparing,
}

/// Reserve terminal input before the deferred window work runs.
pub(in crate::annotation) fn end_move_on_input() {
    FLOW.with(|f| {
        if let Some(m) = f
            .borrow_mut()
            .mask_move
            .as_mut()
            .filter(|m| m.phase == MovePhase::Held)
        {
            m.phase = MovePhase::Ending;
        }
    });
}

pub(in crate::annotation) fn move_preview() -> Option<(Rect, MaskMotion)> {
    FLOW.with(|f| {
        let f = f.borrow();
        let m = f.mask_move.as_ref()?;
        if m.from == m.to {
            return None;
        }
        let motion = match m.kind {
            MoveKind::Translate => MaskMotion::Translation(m.offset()),
            MoveKind::ResizeWindow(_) => MaskMotion::Resize,
            MoveKind::DismissFreehand => return None,
        };
        Some((m.to, motion))
    })
}

pub(in crate::annotation) fn moving() -> bool {
    move_preview().is_some()
}

pub(in crate::annotation) fn hidden_freehand() -> bool {
    FLOW.with(|f| {
        let f = f.borrow();
        f.state
            .masked_edit
            .as_ref()
            .is_some_and(|edit| edit.freehand_presentation.hidden())
    })
}

pub(super) fn move_held() -> bool {
    FLOW.with(|f| {
        f.borrow()
            .mask_move
            .as_ref()
            .is_some_and(|m| m.phase == MovePhase::Held)
    })
}

/// Freeze the visible position at key-down, before a queued mouse-up can move it.
pub(super) fn output_held_move(kind: ScreenshotOutput) -> bool {
    let Some((session, request, event)) = FLOW.with(|f| {
        let mut f = f.borrow_mut();
        let m = f
            .mask_move
            .as_mut()
            .filter(|m| m.phase == MovePhase::Held)?;
        let (session, request) = (m.session, m.request);
        if m.from == m.to {
            f.mask_move = None;
            return Some((session, request, None));
        }
        m.output_after_commit = Some(kind);
        Some((session, request, Some(m.stage())))
    }) else {
        return false;
    };
    click::clear_candidate(session);
    if let Some(event) = event {
        slint::Timer::single_shot(Duration::ZERO, move || emit(event));
    } else {
        queue_committed_output(session, request, kind);
    }
    true
}

pub(super) fn queue_committed_output(session: u64, request: u64, kind: ScreenshotOutput) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        let current = FLOW.with(|f| {
            let f = f.borrow();
            f.state.session == session
                && f.state.phase == ScreenshotPhase::Editing
                && f.state
                    .masked_edit
                    .as_ref()
                    .is_some_and(|e| e.request == request)
        });
        if current {
            super::output(kind);
        }
    });
}

pub(super) fn pending_move_output() -> Option<ScreenshotOutput> {
    FLOW.with(|f| {
        f.borrow()
            .mask_move
            .as_ref()
            .and_then(|m| m.output_after_commit)
    })
}

impl Move {
    fn offset(&self) -> Point {
        Point {
            x: self.to.left - self.from.left,
            y: self.to.top - self.from.top,
        }
    }

    fn stage(&mut self) -> ScreenshotEvent {
        self.phase = MovePhase::Preparing;
        let change = match self.kind {
            MoveKind::Translate => {
                return ScreenshotEvent::MoveEditedMask {
                    session: self.session,
                    request: self.request,
                    from: self.from,
                    delta: self.offset(),
                };
            }
            MoveKind::DismissFreehand => MaskChange::DismissFreehand(self.press),
            MoveKind::ResizeWindow(_) => MaskChange::ResizeWindow {
                pressed: self.press,
                released: self.current,
            },
        };
        ScreenshotEvent::ReviseMask {
            session: self.session,
            request: self.request,
            mode: Mode::Add,
            change,
        }
    }
}

pub(in crate::annotation) fn take_pointer_move() -> Option<(u64, u64)> {
    FLOW.with(|f| {
        let mut f = f.borrow_mut();
        if f.mask_move.as_ref()?.phase == MovePhase::Preparing {
            return None;
        }
        let m = f.mask_move.take()?;
        Some((m.session, m.request))
    })
}

pub(super) fn finish_move(r: &mut Registry) {
    if FLOW.with(|f| f.borrow_mut().mask_move.take().is_some()) {
        super::queue_adjustment_toolbar(r);
    }
}

pub(super) fn move_pointer(r: &mut Registry, event: i32, point: Point, scale: f32) -> bool {
    let edit = FLOW.with(|f| {
        let f = f.borrow();
        let s = &f.state;
        if s.phase != ScreenshotPhase::Editing
            || s.combine.is_some()
            || s.mask_revision.is_some()
            || f.mask_confirmation.get().is_some()
        {
            return None;
        }
        let edit = s.masked_edit.as_ref().filter(|edit| !edit.preparing)?;
        let outside_resize = if event == 0 && !edit.bounds.contains(point) {
            s.windows
                .as_ref()
                .and_then(|windows| windows.begin_outside_drag(point, &s.layout))
        } else {
            None
        };
        Some((
            s.session,
            edit.request,
            edit.bounds,
            s.freehand,
            outside_resize,
        ))
    });
    let Some((session, request, from, freehand, outside_resize)) = edit else {
        return true;
    };
    if event == 0 {
        let body = from.contains(point);
        if click::press_editor(session, point, scale, body) {
            return true;
        }
        let (kind, to) = if body {
            (MoveKind::Translate, from)
        } else if let Some(drag) = outside_resize {
            (
                MoveKind::ResizeWindow(drag),
                drag.preview(point).unwrap_or(from),
            )
        } else if freehand {
            (MoveKind::DismissFreehand, from)
        } else {
            return true;
        };
        FLOW.with(|f| {
            f.borrow_mut().mask_move = Some(Move {
                session,
                request,
                press: point,
                from,
                to,
                current: point,
                kind,
                phase: MovePhase::Held,
                output_after_commit: None,
            })
        });
        if from != to {
            super::queue_adjustment_toolbar(r);
            r.queue_render();
        }
        return true;
    }
    if event == 3 {
        if FLOW.with(|f| {
            f.borrow()
                .mask_move
                .as_ref()
                .is_some_and(|m| m.phase != MovePhase::Held)
        }) {
            return true;
        }
        click::clear_candidate(session);
        finish_move(r);
        r.queue_render();
        return true;
    }
    if !matches!(event, 1 | 2) {
        return true;
    }
    if event == 1 {
        click::move_pressed(session, point);
    } else {
        click::release(session, point);
    }
    let desktop = r.screenshot.as_ref().unwrap().desktop_bounds();
    let before = moving();
    let action = FLOW.with(|f| {
        let mut f = f.borrow_mut();
        let m = f
            .mask_move
            .as_mut()
            .filter(|m| m.phase == MovePhase::Held)?;
        m.current = point;
        let changed = match m.kind {
            MoveKind::Translate => {
                m.to = lexift_core::domain::region_selection::translated(
                    m.from,
                    point.x.saturating_sub(m.press.x),
                    point.y.saturating_sub(m.press.y),
                    desktop,
                );
                m.to != m.from
            }
            MoveKind::ResizeWindow(drag) => {
                let bounds = drag.preview(point);
                m.to = bounds.unwrap_or(m.from);
                bounds != Some(m.from)
            }
            MoveKind::DismissFreehand => true,
        };
        if event == 1 {
            return None;
        }
        if !changed {
            f.mask_move = None;
            return None;
        }
        Some(m.stage())
    });
    if before != moving() {
        super::queue_adjustment_toolbar(r);
    }
    if let Some(action) = action {
        slint::Timer::single_shot(Duration::ZERO, move || emit(action));
    }
    if before || moving() {
        r.queue_render();
    }
    true
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Polygon,
    Freehand,
    Rectangle,
    Windows,
}

impl Shape {
    fn withdraw_controls(self) -> bool {
        self.is_contour() || self == Self::Windows
    }

    fn is_contour(self) -> bool {
        matches!(self, Self::Polygon | Self::Freehand)
    }
}

pub(in crate::annotation) fn active() -> bool {
    FLOW.with(|f| {
        let f = f.borrow();
        f.mask_draft.is_some() || f.mask_move.is_some() || f.state.mask_revision.is_some()
    })
}

pub(in crate::annotation) fn freehand_adjusting() -> bool {
    FLOW.with(|flow| {
        flow.borrow()
            .mask_draft
            .as_ref()
            .is_some_and(|draft| draft.shape == Shape::Freehand)
    })
}

pub(in crate::annotation) fn frozen_desktop(
    session: u64,
) -> Option<Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>> {
    FLOW.with(|f| {
        let f = f.borrow();
        if f.state.session != session {
            return None;
        }
        if f.state.windows.is_some() {
            return f.raw_frames.as_ref().or(f.frames.as_ref()).cloned();
        }
        f.frames.clone()
    })
}

pub(in crate::annotation) fn begin(add: bool) {
    let action = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let r = slot.as_mut()?;
        let e = r.screenshot.as_ref().filter(|e| e.pin.is_none())?;
        let session = e.id;
        if r.gesture.is_some() || !r.pending_drawing.is_none() || mask_confirmation_open() {
            return None;
        }
        let shape = FLOW.with(|f| {
            let f = f.borrow();
            let s = &f.state;
            (s.session == session
                && s.phase == ScreenshotPhase::Editing
                && s.masked_edit.is_some()
                && s.mask_revision.is_none()
                && !s.quick_directory_pending
                && f.mask_move.is_none())
            .then(|| {
                if s.windows.is_some() {
                    Shape::Windows
                } else if s.freehand {
                    Shape::Freehand
                } else if s.polygon.is_some() {
                    Shape::Polygon
                } else {
                    Shape::Rectangle
                }
            })
        })?;
        finish_text_edit_registry(r, true);
        r.finish_style_edit();
        r.close_watermark_input();
        r.close_panel();
        let mode = if add { Mode::Add } else { Mode::Remove };
        let cursor = (r.lifecycle.toolbar_cursor_position)();
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            f.mask_draft = if f.mask_draft.as_ref().is_some_and(|d| d.mode == mode) {
                None
            } else {
                let windows = f.state.windows.clone().map(|mut selection| {
                    selection.adjustment = Some(mode);
                    Arc::new(selection)
                });
                Some(Draft {
                    mode,
                    shape,
                    points: Vec::new(),
                    hover: windows.as_ref().and(cursor),
                    stroke: None,
                    windows,
                    window_output_reserved: false,
                    last_click: None,
                })
            };
        });
        let focus = shape
            .withdraw_controls()
            .then(|| handoff::from_toolbar(r))
            .flatten();
        Some((r.generation, session, focus))
    });
    let Some((generation, session, focus)) = action else {
        return;
    };
    if let Some(focus) = focus {
        focus.activate();
    }
    REGISTRY.with(|slot| {
        if let Some(r) = slot.borrow_mut().as_mut().filter(|r| {
            r.generation == generation && r.screenshot.as_ref().is_some_and(|e| e.id == session)
        }) {
            sync(r);
            r.queue_render();
        }
    });
}

fn submission(f: &mut Flow, change: MaskChange) -> Option<ScreenshotEvent> {
    let draft = f.mask_draft.take()?;
    Some(ScreenshotEvent::ReviseMask {
        session: f.state.session,
        request: f.state.masked_edit.as_ref()?.request,
        mode: draft.mode,
        change,
    })
}

pub(in crate::annotation) fn key(action: i32) -> bool {
    let clear_freehand_selection = matches!(action, 0 | 3) && freehand_adjusting();
    let Some(event) = FLOW.with(|f| {
        let mut f = f.borrow_mut();
        if matches!(action, 0 | 3)
            && let Some(revision) = f.state.mask_revision.as_ref()
        {
            return Some(Some(ScreenshotEvent::CancelMaskRevision(
                f.state.session,
                revision.edit.request,
            )));
        }
        let draft = f.mask_draft.as_mut()?;
        match action {
            1 | 3 if draft.shape == Shape::Polygon && draft.points.len() >= 3 => {
                let change = MaskChange::Polygon {
                    points: std::mem::take(&mut draft.points),
                    double_click: None,
                };
                return Some(submission(&mut f, change));
            }
            0 | 3 => f.mask_draft = None,
            2 if draft.shape == Shape::Polygon => {
                draft.points.pop();
                draft.last_click = None;
            }
            _ => {}
        }
        Some(None)
    }) else {
        return false;
    };
    if let Some(event) = event {
        emit(event);
    }
    REGISTRY.with(|s| {
        if let Ok(mut slot) = s.try_borrow_mut()
            && let Some(r) = slot.as_mut()
        {
            if clear_freehand_selection {
                r.document.session.selected = None;
            }
            sync(r);
            r.queue_render();
        }
    });
    true
}

pub(super) fn pointer(r: &mut Registry, index: usize, event: i32, x: f32, y: f32) -> bool {
    if FLOW.with(|f| f.borrow().mask_move.is_some()) {
        return false;
    }
    let Some(layer) = r.canvas_state.canvases.get(index) else {
        return false;
    };
    let (x, y) = crate::screen_interaction::screen_point(layer.bounds, (x, y), layer.input_scale());
    let point = Point {
        x: x.round() as i32,
        y: y.round() as i32,
    };
    if event == 0 && hidden_freehand() {
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            if f.state.phase == ScreenshotPhase::Editing
                && f.state.mask_revision.is_none()
                && f.mask_draft.is_none()
            {
                f.mask_draft = Some(Draft {
                    mode: Mode::Add,
                    shape: Shape::Freehand,
                    points: Vec::new(),
                    hover: None,
                    stroke: None,
                    windows: None,
                    window_output_reserved: false,
                    last_click: None,
                });
            }
        });
    }
    if !active() {
        return false;
    }
    let request = FLOW.with(|f| {
        let mut f = f.borrow_mut();
        let d = f.mask_draft.as_mut()?;
        if d.window_output_reserved {
            return None;
        }
        let mut change = None;
        match (d.shape, event) {
            (_, 3) => {
                d.stroke = None;
                if d.shape != Shape::Polygon {
                    d.points.clear();
                }
                d.hover = None;
            }
            (_, 4) => d.hover = None,
            (Shape::Polygon, 0) => {
                let now = Instant::now();
                let double = d
                    .last_click
                    .take()
                    .is_some_and(|(p, at)| click::closes_polygon(p, point, now.duration_since(at)));
                let new_point = d.points.len() < 512 && !d.points.contains(&point);
                if double && d.points.len() + usize::from(new_point) >= 3 {
                    change = Some(MaskChange::Polygon {
                        points: std::mem::take(&mut d.points),
                        double_click: Some(point),
                    });
                } else if new_point {
                    d.points.push(point);
                    if !double {
                        d.last_click = Some((point, now));
                    }
                }
                d.hover = Some(point);
            }
            (Shape::Freehand, 0) => {
                let mut stroke = Stroke::default();
                stroke.push(point);
                d.stroke = Some(stroke);
            }
            (Shape::Freehand, 1) => {
                if let Some(stroke) = d.stroke.as_mut() {
                    stroke.push(point);
                }
            }
            (Shape::Freehand, 2) => {
                if let Some(mut stroke) = d.stroke.take() {
                    stroke.release_at(point);
                    change = Some(MaskChange::Freehand(stroke));
                }
            }
            (Shape::Rectangle | Shape::Windows, 0) => {
                d.points.clear();
                d.points.push(point);
                d.hover = Some(point);
            }
            (Shape::Windows, 2) => {
                if let Some(start) = d.points.pop() {
                    change = Some(
                        window_drag(start, point)
                            .map_or(MaskChange::Window(point), MaskChange::Rectangle),
                    );
                }
            }
            (Shape::Rectangle, 2) => {
                if let Some(start) = d.points.pop() {
                    let rect = Rect {
                        left: start.x.min(point.x),
                        top: start.y.min(point.y),
                        right: start.x.max(point.x),
                        bottom: start.y.max(point.y),
                    };
                    if rect.left < rect.right && rect.top < rect.bottom {
                        change = Some(MaskChange::Rectangle(rect));
                    }
                }
            }
            (_, 1) => d.hover = Some(point),
            _ => {}
        }
        change.and_then(|change| submission(&mut f, change))
    });
    if let Some(event) = request {
        slint::Timer::single_shot(Duration::ZERO, move || emit(event));
    }
    sync(r);
    r.queue_render();
    true
}

fn window_drag(start: Point, end: Point) -> Option<Rect> {
    (start.x.abs_diff(end.x).max(start.y.abs_diff(end.y)) > 3).then(|| Rect {
        left: start.x.min(end.x),
        top: start.y.min(end.y),
        right: start.x.max(end.x).saturating_add(1),
        bottom: start.y.max(end.y).saturating_add(1),
    })
}

fn window_output_target(draft: &Draft) -> Option<DraftOutput> {
    let windows = draft.windows.as_ref()?;
    let point = draft.hover?;
    draft
        .points
        .first()
        .and_then(|&start| window_drag(start, point))
        .map(DraftOutput::Rectangle)
        .or_else(|| {
            windows
                .candidate_at(point)
                .map(|(index, _)| DraftOutput::Window(index))
        })
}

pub(super) fn window_output_available() -> bool {
    FLOW.with(|f| {
        f.borrow().mask_draft.as_ref().is_some_and(|draft| {
            draft.window_output_reserved || window_output_target(draft).is_some()
        })
    })
}

/// Keep the target seen at key-down. Pointer-up may arrive before the output callback.
pub(super) fn request_window_output(kind: ScreenshotOutput) -> bool {
    let pending = FLOW.with(|f| {
        let mut f = f.borrow_mut();
        let session = f.state.session;
        let request = f.state.masked_edit.as_ref()?.request;
        let draft = f.mask_draft.as_mut()?;
        if draft.window_output_reserved {
            return Some(None);
        }
        let target = window_output_target(draft)?;
        draft.window_output_reserved = true;
        Some(Some((session, request, target)))
    });
    if let Some(Some((session, request, target))) = pending {
        slint::Timer::single_shot(Duration::ZERO, move || {
            let current = FLOW.with(|f| {
                let mut f = f.borrow_mut();
                if f.state.session != session
                    || f.state.phase != ScreenshotPhase::Editing
                    || f.state
                        .masked_edit
                        .as_ref()
                        .is_none_or(|edit| edit.request != request)
                    || !f
                        .mask_draft
                        .as_ref()
                        .is_some_and(|draft| draft.window_output_reserved)
                {
                    return false;
                }
                f.mask_draft = None;
                true
            });
            if current {
                super::output_window_draft(kind, request, target);
            }
        });
    }
    pending.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_window_adjustment_includes_both_pointer_pixels() {
        let start = Point { x: -4, y: 12 };
        let end = Point { x: 6, y: 7 };
        let expected = Rect {
            left: -4,
            top: 7,
            right: 7,
            bottom: 13,
        };
        assert_eq!(window_drag(start, end), Some(expected));
        assert_eq!(window_drag(end, start), Some(expected));
        assert_eq!(window_drag(start, Point { x: -1, y: 9 }), None);
        assert_eq!(
            window_drag(start, Point { x: -4, y: 17 }).unwrap().right,
            -3
        );
    }
}

pub(in crate::annotation) fn presented(r: &Registry, session: u64, label_presented: bool) {
    let restore = FLOW.with(|f| {
        let mut f = f.borrow_mut();
        if f.state.session != session {
            return false;
        }
        label_presented
            && f.mask_draft.is_none()
            && f.state.mask_revision.is_none()
            && std::mem::take(&mut f.mask_toolbar_suppressed)
    });
    if restore {
        let generation = r.generation;
        let revision = r.toolbar_state.main.revision();
        slint::Timer::single_shot(Duration::ZERO, move || {
            crate::annotation::toolbar_workflow::show_main(generation, revision, 0);
        });
    }
}

/// The contour keeps its colors and geometry while the size controls are withdrawn.
pub(in crate::annotation) fn feedback(
    r: &Registry,
) -> (Option<size_label::Feedback>, Option<Outline>) {
    if moving() {
        return (None, None);
    }
    let label = label(r);
    let mut outline = outline(label.as_ref());
    if let Some(window) = outline.as_mut().and_then(|outline| outline.window.as_mut())
        && let Some(WindowTarget::Rectangle(rect)) = window.target
    {
        let screens: Vec<_> = r
            .canvas_state
            .canvases
            .iter()
            .map(|layer| (layer.bounds, layer.scale()))
            .collect();
        let area = (r.lifecycle.popup_work_area)(Point {
            x: rect.left,
            y: rect.top,
        });
        window.label = size_label::layout(rect, &screens, area);
    }
    let hide_controls = FLOW.with(|f| {
        let f = f.borrow();
        f.mask_draft
            .as_ref()
            .is_some_and(|draft| draft.shape.withdraw_controls())
            || (f.state.mask_revision.is_some() && f.mask_toolbar_suppressed)
    });
    (
        label.filter(|_| !hide_controls && !hidden_freehand()),
        outline,
    )
}

fn label(r: &Registry) -> Option<size_label::Feedback> {
    r.document.session.image_mask.as_ref()?;
    let editing = r
        .screenshot
        .as_ref()
        .filter(|e| e.pin.is_none() && !e.toolbar_hidden_by_user)?;
    let bounds = editing.region.bounds()?;
    FLOW.with(|f| {
        let f = f.borrow();
        (f.state.session == editing.id
            && f.state.phase == ScreenshotPhase::Editing
            && f.state.masked_edit.is_some())
        .then_some(())
    })?;
    let screens: Vec<_> = r
        .canvas_state
        .canvases
        .iter()
        .map(|c| (c.bounds, c.scale()))
        .collect();
    let area = (r.lifecycle.popup_work_area)(Point {
        x: bounds.left,
        y: bounds.top,
    });
    size_label::layout(bounds, &screens, area)
}

#[derive(Clone)]
pub(in crate::annotation) struct Outline {
    points: Vec<(f64, f64)>,
    color: slint::Color,
    boundary_color: slint::Color,
    pub contour: Option<ContourFeedback>,
    pub window: Option<WindowFeedback>,
}

#[derive(Clone)]
pub(in crate::annotation) enum ContourFeedback {
    Freehand(Mode, Option<Stroke>),
    Polygon(Mode, Vec<Point>),
}

impl ContourFeedback {
    pub(in crate::annotation) fn preview(
        &self,
        base: Option<&lexift_core::domain::screenshot_mask::Mask>,
        displays: &[Rect],
    ) -> Option<lexift_core::domain::screenshot_mask::Mask> {
        match self {
            Self::Freehand(mode, stroke) => stroke
                .as_ref()?
                .preview(base.map(|mask| (mask, *mode)), displays),
            Self::Polygon(mode, points) => lexift_core::domain::screenshot_polygon::preview(
                points,
                None,
                base.map(|mask| (mask, *mode)),
                displays,
            ),
        }
    }
}
#[derive(Clone)]
pub(in crate::annotation) struct WindowFeedback {
    pub selection: Arc<Selection>,
    pub target: Option<WindowTarget>,
    label: Option<size_label::Feedback>,
}

#[derive(Clone, Copy)]
pub(in crate::annotation) enum WindowTarget {
    Candidate(usize),
    Rectangle(Rect),
}

fn window_outline(
    draft: &Draft,
    selection: &Arc<Selection>,
    label: &size_label::Feedback,
) -> Outline {
    let target = window_output_target(draft).map(|target| match target {
        DraftOutput::Rectangle(rect) => WindowTarget::Rectangle(rect),
        DraftOutput::Window(index) => WindowTarget::Candidate(index),
    });
    let rect = match target {
        Some(WindowTarget::Rectangle(rect)) => Some(rect),
        Some(WindowTarget::Candidate(index)) => Some(selection.layers[index].candidate.bounds),
        None => None,
    };
    Outline {
        points: rect.map_or_else(Vec::new, |b| {
            [
                (b.left, b.top),
                (b.right, b.top),
                (b.right, b.bottom),
                (b.left, b.bottom),
                (b.left, b.top),
            ]
            .into_iter()
            .map(|(x, y)| (f64::from(x), f64::from(y)))
            .collect()
        }),
        color: if draft.mode == Mode::Add {
            label.addition_outline()
        } else {
            label.action_outline(true)
        },
        boundary_color: label.action_outline(false),
        contour: None,
        window: Some(WindowFeedback {
            selection: selection.clone(),
            target,
            label: None,
        }),
    }
}

fn outline(label: Option<&size_label::Feedback>) -> Option<Outline> {
    let label = label?;
    FLOW.with(|f| {
        let f = f.borrow();
        let d = f.mask_draft.as_ref()?;
        if let Some(selection) = &d.windows {
            return Some(window_outline(d, selection, label));
        }
        let mut points = d.points.clone();
        if let (Some(&a), Some(b)) = (points.first(), d.hover) {
            match d.shape {
                Shape::Rectangle | Shape::Windows => {
                    points = vec![a, Point { x: b.x, y: a.y }, b, Point { x: a.x, y: b.y }, a]
                }
                Shape::Polygon => points.push(b),
                Shape::Freehand => {}
            }
        }
        let contour = match d.shape {
            Shape::Freehand => Some(ContourFeedback::Freehand(d.mode, d.stroke.clone())),
            Shape::Polygon => Some(ContourFeedback::Polygon(d.mode, points.clone())),
            _ => None,
        };
        let points: Vec<_> = if let Some(stroke) = &d.stroke {
            stroke.trace_path()
        } else {
            points
                .into_iter()
                .map(|p| (f64::from(p.x), f64::from(p.y)))
                .collect()
        };
        (!points.is_empty() || contour.is_some()).then_some(Outline {
            points,
            color: if d.shape.is_contour() && d.mode == Mode::Add {
                label.addition_outline()
            } else {
                label.action_outline(d.mode == Mode::Remove)
            },
            boundary_color: label.action_outline(false),
            contour,
            window: None,
        })
    })
}
impl Outline {
    pub(in crate::annotation) fn paint_boundary(
        &self,
        frame: &mut tiny_skia::Pixmap,
        mask: &lexift_core::domain::screenshot_mask::Mask,
        monitor: Rect,
        scale: f32,
    ) {
        paint_mask_boundary(frame, mask, monitor, scale, self.boundary_color);
    }

    pub(in crate::annotation) fn paint(
        &self,
        frame: &mut tiny_skia::Pixmap,
        monitor: Rect,
        scale: f32,
    ) {
        let mut path = tiny_skia::PathBuilder::new();
        for (i, &(x, y)) in self.points.iter().enumerate() {
            let (x, y) = (
                (x - f64::from(monitor.left)) as f32,
                (y - f64::from(monitor.top)) as f32,
            );
            if i == 0 {
                path.move_to(x, y);
                path.line_to(x + 0.1, y);
            } else {
                path.line_to(x, y);
            }
        }
        if matches!(self.contour, Some(ContourFeedback::Polygon(..))) && self.points.len() >= 3 {
            path.close();
        }
        draw_outline(frame, path, self.color, scale, self.window.is_some());
        if let Some(label) = self
            .window
            .as_ref()
            .and_then(|window| window.label.as_ref())
        {
            label.paint(frame, monitor);
        }
    }
}

pub(in crate::annotation) fn paint_mask_boundary(
    frame: &mut tiny_skia::Pixmap,
    mask: &lexift_core::domain::screenshot_mask::Mask,
    monitor: Rect,
    scale: f32,
    color: slint::Color,
) {
    let mut path = tiny_skia::PathBuilder::new();
    let edge = |path: &mut tiny_skia::PathBuilder, (ax, ay): (f64, f64), (bx, by): (f64, f64)| {
        path.move_to(
            (ax - f64::from(monitor.left)) as f32,
            (ay - f64::from(monitor.top)) as f32,
        );
        path.line_to(
            (bx - f64::from(monitor.left)) as f32,
            (by - f64::from(monitor.top)) as f32,
        );
    };
    if let Some(edges) = mask.outline_edges() {
        for (start, end) in edges {
            edge(&mut path, start, end);
        }
    } else {
        for (a, b) in crate::screen_interaction::selection::mask_boundary(mask) {
            edge(
                &mut path,
                (f64::from(a.x), f64::from(a.y)),
                (f64::from(b.x), f64::from(b.y)),
            );
        }
    }
    paint_outline(frame, path, color, scale);
}

fn paint_outline(
    frame: &mut tiny_skia::Pixmap,
    path: tiny_skia::PathBuilder,
    color: slint::Color,
    scale: f32,
) {
    draw_outline(frame, path, color, scale, false);
}

fn draw_outline(
    frame: &mut tiny_skia::Pixmap,
    path: tiny_skia::PathBuilder,
    color: slint::Color,
    scale: f32,
    dashed: bool,
) {
    if let Some(path) = path.finish() {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(color.red(), color.green(), color.blue(), color.alpha());
        paint.anti_alias = true;
        frame.stroke_path(
            &path,
            &paint,
            &tiny_skia::Stroke {
                width: 2. * scale,
                line_cap: tiny_skia::LineCap::Round,
                dash: if dashed {
                    tiny_skia::StrokeDash::new(vec![12. * scale, 4. * scale], 0.)
                } else {
                    None
                },
                ..Default::default()
            },
            tiny_skia::Transform::identity(),
            None,
        );
    }
}

pub(super) fn sync(r: &Registry) {
    let motion_history = r.document.session.image_mask.is_some() && freehand_adjusting();
    for layer in &r.canvas_state.canvases {
        if let canvas::Surface::Canvas(window) = &layer.window {
            (r.lifecycle.set_stroke_motion_history)(window.window(), motion_history);
        }
    }
    if r.document.session.image_mask.is_none() {
        return;
    }
    let hide_toolbar = FLOW.with(|f| {
        let f = f.borrow();
        !f.mask_toolbar_suppressed
            && f.mask_draft
                .as_ref()
                .is_some_and(|draft| draft.shape.withdraw_controls())
    });
    if hide_toolbar
        && let Some(toolbar) = r.toolbar_state.main.get()
        && toolbar.window().is_visible()
        && toolbar.hide().is_ok()
    {
        FLOW.with(|f| f.borrow_mut().mask_toolbar_suppressed = true);
    }
    FLOW.with(|f| {
        let f = f.borrow();
        let state = &f.state;
        if let Some(main) = r
            .toolbar_state
            .main
            .get()
            .filter(|w| w.get_masked_screenshot())
        {
            let busy = state.mask_revision.is_some()
                || state.quick_directory_pending
                || state.phase != ScreenshotPhase::Editing;
            main.set_mask_adjust_busy(busy);
            main.set_mask_adjust_mode(
                f.mask_draft
                    .as_ref()
                    .map_or(0, |draft| if draft.mode == Mode::Add { 1 } else { 2 }),
            );
            main.set_output_busy(busy || f.mask_draft.is_some());
        }
        for layer in &r.canvas_state.canvases {
            if let canvas::Surface::Canvas(window) = &layer.window {
                window.set_mask_adjust_busy(state.mask_revision.is_some());
                window.set_mask_adjust_mode(
                    f.mask_draft
                        .as_ref()
                        .map_or(0, |d| if d.mode == Mode::Add { 1 } else { 2 }),
                );
            }
        }
    });
}
