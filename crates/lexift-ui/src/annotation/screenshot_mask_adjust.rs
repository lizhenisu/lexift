//! Draft input for changing the frozen selection while keeping the annotation session open.
use super::*;
use crate::screen_interaction::size_label;
use lexift_core::domain::{
    screenshot::MaskChange, screenshot_combine::Mode, screenshot_freehand::Stroke,
};

pub(super) struct Draft {
    mode: Mode,
    shape: Shape,
    points: Vec<Point>,
    hover: Option<Point>,
    stroke: Option<Stroke>,
    last_click: Option<(Point, Instant)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Polygon,
    Freehand,
    Rectangle,
    Windows,
}

pub(in crate::annotation) fn active() -> bool {
    FLOW.with(|f| {
        let f = f.borrow();
        f.mask_draft.is_some() || f.state.mask_revision.is_some()
    })
}

pub(in crate::annotation) fn begin(add: bool) {
    REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(r) = slot.as_mut() else {
            return;
        };
        let Some(e) = r.screenshot.as_ref().filter(|e| e.pin.is_none()) else {
            return;
        };
        if r.gesture.is_some() || !r.pending_drawing.is_none() || mask_confirmation_open() {
            return;
        }
        let shape = FLOW.with(|f| {
            let f = f.borrow();
            let s = &f.state;
            (s.session == e.id
                && s.phase == ScreenshotPhase::Editing
                && s.masked_edit.is_some()
                && s.mask_revision.is_none())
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
        });
        let Some(shape) = shape else {
            return;
        };
        finish_text_edit_registry(r, true);
        r.finish_style_edit();
        r.close_watermark_input();
        r.close_panel();
        let mode = if add { Mode::Add } else { Mode::Remove };
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            f.mask_draft = if f.mask_draft.as_ref().is_some_and(|d| d.mode == mode) {
                None
            } else {
                Some(Draft {
                    mode,
                    shape,
                    points: Vec::new(),
                    hover: None,
                    stroke: None,
                    last_click: None,
                })
            };
        });
        sync(r);
        r.queue_render();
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
    let Some(event) = FLOW.with(|f| {
        let mut f = f.borrow_mut();
        if action == 0
            && let Some(revision) = f.state.mask_revision.as_ref()
        {
            return Some(Some(ScreenshotEvent::CancelMaskRevision(
                f.state.session,
                revision.edit.request,
            )));
        }
        let draft = f.mask_draft.as_mut()?;
        match action {
            0 => f.mask_draft = None,
            1 if draft.shape == Shape::Polygon && draft.points.len() >= 3 => {
                let change = MaskChange::Polygon(std::mem::take(&mut draft.points));
                return Some(submission(&mut f, change));
            }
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
            sync(r);
            r.queue_render();
        }
    });
    true
}

pub(super) fn pointer(r: &mut Registry, index: usize, event: i32, x: f32, y: f32) -> bool {
    let Some(layer) = r.canvas_state.canvases.get(index) else {
        return false;
    };
    let (x, y) = crate::screen_interaction::screen_point(layer.bounds, (x, y), layer.input_scale());
    let point = Point {
        x: x.round() as i32,
        y: y.round() as i32,
    };
    if event == 0
        && r.gesture.is_none()
        && let Some((add, busy)) = FLOW.with(|f| {
            let f = f.borrow();
            let (session, revision, bar) = f.presented_mask_bar.as_ref()?;
            (f.state.session == *session && layer.revision() == *revision)
                .then(|| bar.hit(point).map(|add| (add, bar.busy)))
                .flatten()
        })
    {
        if !busy {
            let generation = r.generation;
            slint::Timer::single_shot(Duration::ZERO, move || {
                if REGISTRY.with(|s| {
                    s.borrow()
                        .as_ref()
                        .is_some_and(|r| r.generation == generation)
                }) {
                    begin(add);
                }
            });
        }
        return true;
    }
    if !active() {
        return false;
    }
    let request = FLOW.with(|f| {
        let mut f = f.borrow_mut();
        let d = f.mask_draft.as_mut()?;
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
                let near = |p: Point| {
                    (p.x.abs_diff(point.x) as f32).max(p.y.abs_diff(point.y) as f32)
                        <= 5. * layer.scale()
                };
                if d.points.len() >= 3
                    && (near(d.points[0])
                        || d.last_click.is_some_and(|(p, at)| {
                            now.duration_since(at) <= Duration::from_millis(500) && near(p)
                        }))
                {
                    change = Some(MaskChange::Polygon(std::mem::take(&mut d.points)));
                } else if d.points.len() < 512 && !d.points.contains(&point) {
                    d.points.push(point);
                }
                d.last_click = Some((point, now));
                d.hover = Some(point);
            }
            (Shape::Freehand, 0) => {
                let mut stroke = Stroke::default();
                stroke.push(point);
                d.stroke = Some(stroke);
            }
            (Shape::Freehand, 1 | 2) => {
                if let Some(stroke) = d.stroke.as_mut() {
                    stroke.push(point);
                }
                if event == 2 {
                    change = d.stroke.take().map(MaskChange::Freehand);
                }
            }
            (Shape::Rectangle | Shape::Windows, 0) => {
                d.points.clear();
                d.points.push(point);
                d.hover = Some(point);
            }
            (Shape::Rectangle | Shape::Windows, 2) => {
                if let Some(start) = d.points.pop() {
                    if d.shape == Shape::Windows
                        && start.x.abs_diff(point.x).max(start.y.abs_diff(point.y)) <= 3
                    {
                        change = Some(MaskChange::Window(point));
                    } else {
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

pub(in crate::annotation) fn presented(session: u64, bar: Option<(u64, Bar)>) {
    FLOW.with(|f| {
        let mut f = f.borrow_mut();
        if f.state.session == session {
            f.presented_mask_bar = bar.map(|(revision, bar)| (session, revision, bar));
        }
    });
}

#[derive(Clone)]
pub(in crate::annotation) struct Bar {
    label: size_label::Feedback,
    buttons: [Rect; 2],
    selected: Option<Mode>,
    busy: bool,
}

impl Bar {
    pub(in crate::annotation) fn host(&self) -> Rect {
        self.label.host
    }

    fn hit(&self, point: Point) -> Option<bool> {
        self.buttons
            .iter()
            .position(|b| {
                point.x >= b.left && point.x < b.right && point.y >= b.top && point.y < b.bottom
            })
            .map(|i| i == 0)
    }

    pub(in crate::annotation) fn paint(&self, frame: &mut tiny_skia::Pixmap, host: Rect) {
        if self.label.host != host {
            return;
        }
        self.label.paint(frame, host);
        for (i, bounds) in self.buttons.iter().enumerate() {
            let color = |c: slint::Color| {
                let mut p = tiny_skia::Paint::default();
                p.set_color_rgba8(c.red(), c.green(), c.blue(), c.alpha());
                p.anti_alias = true;
                p
            };
            let active = self.selected == Some(if i == 0 { Mode::Add } else { Mode::Remove });
            let p = color(self.label.action_background(active));
            let x = (bounds.left - host.left) as f32;
            let y = (bounds.top - host.top) as f32;
            let side = (bounds.right - bounds.left) as f32;
            let r = side / 7.;
            let mut shape = tiny_skia::PathBuilder::new();
            shape.move_to(x + r, y);
            shape.line_to(x + side - r, y);
            shape.quad_to(x + side, y, x + side, y + r);
            shape.line_to(x + side, y + side - r);
            shape.quad_to(x + side, y + side, x + side - r, y + side);
            shape.line_to(x + r, y + side);
            shape.quad_to(x, y + side, x, y + side - r);
            shape.line_to(x, y + r);
            shape.quad_to(x, y, x + r, y);
            shape.close();
            frame.fill_path(
                &shape.finish().unwrap(),
                &p,
                tiny_skia::FillRule::Winding,
                tiny_skia::Transform::identity(),
                None,
            );
            self.label.paint_action(frame, *bounds, i, self.busy);
        }
    }
}

pub(in crate::annotation) fn bar(r: &Registry) -> Option<Bar> {
    r.document.session.image_mask.as_ref()?;
    let editing = r
        .screenshot
        .as_ref()
        .filter(|e| e.pin.is_none() && !e.toolbar_hidden_by_user)?;
    let bounds = editing.region.bounds()?;
    let (selected, busy) = FLOW.with(|f| {
        let f = f.borrow();
        (f.state.session == editing.id
            && f.state.phase == ScreenshotPhase::Editing
            && f.state.masked_edit.is_some())
        .then_some((
            f.mask_draft.as_ref().map(|d| d.mode),
            f.state.mask_revision.is_some(),
        ))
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
    let mut label = size_label::layout(bounds, &screens, area)?;
    let layer = r
        .canvas_state
        .canvases
        .iter()
        .find(|c| c.bounds == label.host)?;
    let width = label.bounds.right - label.bounds.left;
    let side = label.bounds.bottom - label.bounds.top;
    let gap = (layer.scale() * 4.).round() as i32;
    let available = area.unwrap_or(label.host).right.min(label.host.right);
    let excess = (label.bounds.right + 2 * (side + gap) - available).max(0);
    label.bounds.left = (label.bounds.left - excess).max(label.host.left);
    label.bounds.right = label.bounds.left + width;
    let button = |i: i32| {
        let left = label.bounds.right + gap + i * (side + gap);
        Rect {
            left,
            right: left + side,
            top: label.bounds.top,
            bottom: label.bounds.bottom,
        }
    };
    Some(Bar {
        buttons: [button(0), button(1)],
        label,
        selected,
        busy,
    })
}

#[derive(Clone)]
pub(in crate::annotation) struct Outline {
    points: Vec<Point>,
    color: slint::Color,
}
pub(in crate::annotation) fn outline(bar: Option<&Bar>) -> Option<Outline> {
    let bar = bar?;
    FLOW.with(|f| {
        let f = f.borrow();
        let d = f.mask_draft.as_ref()?;
        let mut points = d
            .stroke
            .as_ref()
            .map_or_else(|| d.points.clone(), |s| s.points.clone());
        if let (Some(&a), Some(b)) = (points.first(), d.hover) {
            match d.shape {
                Shape::Rectangle | Shape::Windows => {
                    points = vec![a, Point { x: b.x, y: a.y }, b, Point { x: a.x, y: b.y }, a]
                }
                Shape::Polygon => points.push(b),
                Shape::Freehand => {}
            }
        }
        (!points.is_empty()).then_some(Outline {
            points,
            color: bar.label.action_outline(d.mode == Mode::Remove),
        })
    })
}
impl Outline {
    pub(in crate::annotation) fn paint(
        &self,
        frame: &mut tiny_skia::Pixmap,
        monitor: Rect,
        scale: f32,
    ) {
        let mut path = tiny_skia::PathBuilder::new();
        let mut paint = tiny_skia::Paint::default();
        let c = self.color;
        paint.set_color_rgba8(c.red(), c.green(), c.blue(), c.alpha());
        paint.anti_alias = true;
        for (i, p) in self.points.iter().enumerate() {
            let (x, y) = ((p.x - monitor.left) as f32, (p.y - monitor.top) as f32);
            if i == 0 {
                path.move_to(x, y);
                path.line_to(x + 0.1, y);
            } else {
                path.line_to(x, y);
            }
        }
        if let Some(path) = path.finish() {
            frame.stroke_path(
                &path,
                &paint,
                &tiny_skia::Stroke {
                    width: 2. * scale,
                    line_cap: tiny_skia::LineCap::Round,
                    ..Default::default()
                },
                tiny_skia::Transform::identity(),
                None,
            );
        }
    }
}

pub(super) fn sync(r: &Registry) {
    if r.document.session.image_mask.is_none() {
        return;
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
            main.set_output_busy(
                f.mask_draft.is_some()
                    || state.mask_revision.is_some()
                    || state.quick_directory_pending
                    || state.phase != ScreenshotPhase::Editing,
            );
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
