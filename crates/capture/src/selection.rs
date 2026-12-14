//! One transient selection. A failed export never consumes its geometry.
use crate::{
    Frozen, Image, Layer, Mask, Point, Rect, RegionDragKeys, RegionEditor, RegionNudge,
    RegionSelection, Result, combine, freehand, layers, polygon, region,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Rectangle,
    Freehand,
    Polygon,
    Windows,
}

impl Mode {
    pub const ALL: [Self; 4] = [
        Self::Rectangle,
        Self::Freehand,
        Self::Polygon,
        Self::Windows,
    ];
    pub fn next(self, reverse: bool, windows_available: bool) -> Self {
        let count = if windows_available { 4 } else { 3 };
        let i = Self::ALL.iter().position(|&item| item == self).unwrap_or(0);
        Self::ALL[(i + if reverse { count - 1 } else { 1 }) % count]
    }
}

/// A frozen operation. Retain this object until the corresponding writer completes.
/// Comparing its identity also protects against results from another window.
#[derive(Clone)]
pub struct Output {
    cancelled: Arc<AtomicBool>,
    source: Frozen,
    bounds: Rect,
    mask: Option<Arc<Mask>>,
}
impl Output {
    pub fn frozen(&self) -> &Frozen {
        &self.source
    }
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
    pub fn mask(&self) -> Option<Arc<Mask>> {
        self.mask.clone()
    }
    pub fn cancelled(&self) -> &AtomicBool {
        &self.cancelled
    }
    pub fn image(&self) -> Result<Image> {
        let image = self.source.crop_cancellable(self.bounds, &self.cancelled)?;
        let Some(mask) = &self.mask else {
            return Ok(image);
        };
        let mut raster = image.into_raster()?;
        mask.clip(&mut raster.pixels, self.bounds, &self.cancelled)?;
        raster.into_image()
    }
}

#[derive(Clone, Copy)]
struct Drag {
    from: Rect,
    pressed: Point,
    outside: Option<layers::OutsideDrag>,
}

/// Physical coordinates, never window-local logical units. No callback is stored.
pub struct Selection {
    source: Frozen,
    layout: Vec<Rect>,
    mode: Mode,
    region: RegionSelection,
    editor: RegionEditor,
    drag: Option<Drag>,
    keys: RegionDragKeys,
    pressed: Option<Point>,
    current: Point,
    contour: polygon::Polygon,
    stroke: freehand::Stroke,
    radius: polygon::CornerRadius,
    adjustment: Option<combine::Mode>,
    windows: layers::Selection,
    mask: Option<Arc<Mask>>,
    keyboard_mask: Option<Arc<Mask>>,
    pending: Option<Arc<AtomicBool>>,
}

impl Drop for Selection {
    fn drop(&mut self) {
        self.cancel_output();
    }
}

impl Selection {
    pub fn new(source: &Frozen) -> Self {
        Self {
            source: source.clone(),
            layout: source.layout(),
            mode: Mode::Rectangle,
            region: RegionSelection::default(),
            editor: RegionEditor::default(),
            drag: None,
            keys: RegionDragKeys::default(),
            pressed: None,
            current: Point::default(),
            contour: polygon::Polygon::default(),
            stroke: freehand::Stroke::default(),
            radius: polygon::CornerRadius::default(),
            adjustment: None,
            windows: layers::Selection::default(),
            mask: None,
            keyboard_mask: None,
            pending: None,
        }
    }
    pub fn frozen(&self) -> &Frozen {
        &self.source
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn set_mode(&mut self, mode: Mode) -> bool {
        if self.pending.is_some()
            || self.confirmed().is_some()
            || self.mode == mode
            || mode == Mode::Windows && !self.windows_available()
        {
            return false;
        }
        self.reset();
        self.mode = mode;
        true
    }
    pub fn set_radius(&mut self, radius: u8) {
        self.radius = polygon::CornerRadius::new(radius);
    }
    pub fn radius(&self) -> u8 {
        self.radius.get()
    }
    pub fn windows_available(&self) -> bool {
        self.windows.layers.iter().any(|l| l.selectable)
    }
    /// Install only the stack validated for this freeze, in front-to-back order.
    pub fn set_layers(&mut self, layers: Vec<Layer>) -> bool {
        if self.busy()
            || self.confirmed().is_some()
            || self.dragging()
            || !valid_stack(&layers)
            || (self.mode == Mode::Windows && !layers.iter().any(|l| l.selectable))
        {
            return false;
        }
        self.windows.layers = layers;
        true
    }
    /// A refresh must replace the complete frame set, never an individual monitor.
    pub fn refresh(&mut self, next: &Frozen, layers: Vec<Layer>) -> bool {
        if self.busy()
            || self.dragging()
            || !self.source.same_layout(next)
            || !valid_stack(&layers)
            || (self.mode == Mode::Windows && !layers.iter().any(|l| l.selectable))
        {
            return false;
        }
        self.source = next.clone();
        self.windows.layers = layers;
        self.windows.selected.clear();
        true
    }
    pub fn bounds(&self) -> Option<Rect> {
        self.region
            .bounds()
            .or_else(|| {
                let drag = self.drag?;
                if let Some(outside) = drag.outside {
                    outside.preview(self.current)
                } else {
                    Some(self.drag_bounds(drag))
                }
            })
            .or_else(|| self.confirmed())
    }
    pub fn confirmed(&self) -> Option<Rect> {
        self.editor.bounds()
    }
    pub fn editor(&self) -> &RegionEditor {
        &self.editor
    }
    pub fn editor_mut(&mut self) -> Option<&mut RegionEditor> {
        (self.mode == Mode::Rectangle && !self.busy()).then_some(&mut self.editor)
    }
    pub fn mask(&self) -> Option<Arc<Mask>> {
        let original = self.mask.as_ref()?;
        if let Some(drag) = self.drag {
            if let Some(outside) = drag.outside {
                if let Some(rect) = outside.preview(self.current) {
                    return Some(Arc::new(self.rect_mask(rect)));
                }
            } else {
                let b = self.drag_bounds(drag);
                let delta = Point {
                    x: b.left - drag.from.left,
                    y: b.top - drag.from.top,
                };
                return Some(Arc::new(original.translated(delta)));
            }
        }
        Some(original.clone())
    }
    pub fn filled(&self, point: Point) -> bool {
        self.bounds().is_some_and(|b| b.contains(point))
            && self
                .mask()
                .is_none_or(|m| m.iter().any(|r| r.contains(point)))
    }
    pub fn dragging(&self) -> bool {
        self.pressed.is_some() || self.editor.dragging()
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn contour(&self) -> &[Point] {
        &self.contour.points
    }
    pub fn trace(&self) -> &freehand::Stroke {
        &self.stroke
    }
    pub fn adjustment(&self) -> Option<combine::Mode> {
        self.adjustment
    }
    pub fn adjust(&mut self, mode: combine::Mode) -> bool {
        if self.busy() || self.dragging() || self.mask.is_none() || self.mode == Mode::Rectangle {
            return false;
        }
        self.finish_keyboard();
        self.cancel_draft();
        self.adjustment = Some(mode);
        self.windows.adjustment = Some(mode);
        true
    }
    /// Restore geometry from an accepted in-memory capture without copying its
    /// pixels. In particular a translated selection keeps the present source.
    pub fn restore(&mut self, bounds: Rect, mask: Option<Arc<Mask>>, mode: Mode) -> bool {
        if self.busy()
            || self.dragging()
            || !bounds.valid()
            || !self.source.bounds().contains_rect(bounds)
            || !self.layout.iter().any(|r| r.intersection(bounds).is_some())
        {
            return false;
        }
        let Some(mask) = mask else {
            return mode == Mode::Rectangle && self.select(bounds);
        };
        if mode == Mode::Rectangle || mask.bounds() != Some(bounds) {
            return false;
        }
        self.reset();
        self.mode = mode;
        if mode == Mode::Windows {
            self.windows.mask = mask.parts_arc().as_ref().clone();
        }
        self.set_mask(mask);
        true
    }
    pub fn select(&mut self, bounds: Rect) -> bool {
        if self.busy()
            || !self.source.bounds().contains_rect(bounds)
            || !self.layout.iter().any(|r| r.intersection(bounds).is_some())
        {
            return false;
        }
        self.reset();
        self.mode = Mode::Rectangle;
        self.editor = RegionEditor::new(bounds);
        true
    }
    pub fn begin(&mut self, p: Point, candidate: Option<Rect>, scale: f32) -> bool {
        if self.busy() || self.dragging() || !self.source.bounds().contains(p) {
            return false;
        }
        self.finish_keyboard();
        self.current = p;
        self.keys = RegionDragKeys::default();
        if let Some(from) = self.confirmed().filter(|_| self.adjustment.is_none()) {
            if self.mode == Mode::Rectangle {
                if !self.editor.begin(p, scale, true) {
                    return false;
                }
            } else if from.contains(p) {
                self.drag = Some(Drag {
                    from,
                    pressed: p,
                    outside: None,
                });
            } else if self.mode == Mode::Windows {
                let Some(outside) = self.windows.begin_outside_drag(p, &self.layout) else {
                    return false;
                };
                self.drag = Some(Drag {
                    from,
                    pressed: p,
                    outside: Some(outside),
                });
            } else if self.mode == Mode::Freehand {
                // Keep the old frame available for output while a replacement is drawn.
                self.stroke.push(p);
            } else {
                return false;
            }
        } else {
            match self.mode {
                Mode::Rectangle => self.region.begin_screenshot(
                    p,
                    candidate.filter(|b| b.contains(p) && self.source.bounds().contains_rect(*b)),
                ),
                Mode::Windows => self.region.begin_screenshot(p, None),
                Mode::Freehand => self.stroke.push(p),
                Mode::Polygon => {}
            }
        }
        self.pressed = Some(p);
        true
    }
    pub fn update(&mut self, p: Point, keys: RegionDragKeys) {
        if self.busy() {
            return;
        }
        let point = self.clamp(p);
        self.current = point;
        self.keys = keys;
        if self.pressed.is_none() {
            return;
        }
        if self.editor.dragging() {
            self.editor
                .update_with_keys(point, self.source.bounds(), keys);
        } else if self.region.active() {
            self.region.update(point);
        } else if self.mode == Mode::Freehand && self.drag.is_none() {
            self.stroke.push(point);
        }
    }
    pub fn finish(&mut self, p: Point) -> Result<bool> {
        if self.busy() || self.pressed.is_none() {
            return Ok(false);
        }
        self.update(p, self.keys);
        let pressed = self.pressed.take().expect("checked press");
        if self.editor.dragging() {
            self.editor.finish();
            return Ok(true);
        }
        if let Some(drag) = self.drag.take() {
            if drag.outside.is_some() {
                self.windows.finish_outside_drag(
                    drag.from,
                    pressed,
                    self.current,
                    &self.layout,
                    false,
                )?;
                self.commit_windows();
            } else {
                self.move_shape(drag.from, self.drag_bounds(drag));
            }
            return Ok(true);
        }
        let bounds = self.region.bounds();
        self.region.cancel();
        match self.mode {
            Mode::Rectangle => Ok(bounds.is_some_and(|rect| self.select(rect))),
            Mode::Windows => {
                if let Some(rect) = bounds {
                    self.windows.adjust_rect(rect, &self.layout)?;
                } else {
                    self.windows.pick(pressed, &self.layout)?;
                }
                self.commit_windows();
                Ok(self.confirmed().is_some())
            }
            Mode::Freehand => {
                let mut stroke = std::mem::take(&mut self.stroke);
                if self.adjustment.is_none()
                    && stroke.points.len() == 1
                    && let Some(bounds) = self.confirmed()
                {
                    self.set_mask(Arc::new(self.rect_mask(bounds)));
                    return Ok(true);
                }
                stroke.release_at(self.current);
                let drawn = stroke.finish(&self.layout)?;
                self.commit_contour(drawn)
            }
            Mode::Polygon => self.edit_polygon(polygon::Edit::Add(self.current)),
        }
    }
    pub fn double_click(&mut self, p: Point) -> Result<bool> {
        if self.busy() {
            return Ok(false);
        }
        if self.mode == Mode::Polygon && (self.adjustment.is_some() || self.confirmed().is_none()) {
            self.pressed = None;
            return self.edit_polygon(polygon::Edit::DoubleClick(self.clamp(p)));
        }
        Ok(self.bounds().is_some_and(|b| b.contains(p)))
    }
    pub fn close_polygon(&mut self) -> Result<bool> {
        if self.busy() || self.mode != Mode::Polygon || self.dragging() {
            return Ok(false);
        }
        self.edit_polygon(polygon::Edit::FinishDrawing)
    }
    fn edit_polygon(&mut self, edit: polygon::Edit) -> Result<bool> {
        self.contour
            .edit_rounded(edit, &self.layout, self.radius.get())?;
        if self.contour.mask.is_some() {
            let contour = std::mem::take(&mut self.contour);
            self.commit_contour(contour)
        } else {
            Ok(false)
        }
    }
    fn commit_contour(&mut self, contour: polygon::Polygon) -> Result<bool> {
        let Some(mut mask) = contour.mask else {
            return Ok(false);
        };
        if let (Some(base), Some(mode)) = (&self.mask, self.adjustment) {
            mask = Arc::new(base.combine(&mask, mode)?);
        }
        self.set_mask(mask);
        self.cancel_draft();
        Ok(self.confirmed().is_some())
    }
    fn commit_windows(&mut self) {
        self.set_mask(Arc::new(self.windows.mask.clone().into()));
        self.cancel_draft();
    }
    fn set_mask(&mut self, mask: Arc<Mask>) {
        if let Some(bounds) = mask.bounds() {
            self.editor = RegionEditor::new(bounds);
            self.mask = Some(mask);
        } else {
            self.editor = RegionEditor::default();
            self.mask = None;
        }
    }
    fn clamp(&self, p: Point) -> Point {
        let b = self.source.bounds();
        Point {
            x: p.x.clamp(b.left, b.right - 1),
            y: p.y.clamp(b.top, b.bottom - 1),
        }
    }
    fn rect_mask(&self, b: Rect) -> Mask {
        self.layout
            .iter()
            .filter_map(|r| r.intersection(b))
            .collect::<Vec<_>>()
            .into()
    }
    fn drag_bounds(&self, drag: Drag) -> Rect {
        region::translated(
            drag.from,
            self.current.x - drag.pressed.x,
            self.current.y - drag.pressed.y,
            self.source.bounds(),
        )
    }
    fn move_shape(&mut self, from: Rect, to: Rect) {
        if from == to {
            return;
        }
        let Some(mask) = self.mask.as_mut() else {
            return;
        };
        Arc::make_mut(mask).offset(Point {
            x: to.left - from.left,
            y: to.top - from.top,
        });
        if self.mode == Mode::Windows {
            self.windows.mask = mask.parts_arc().as_ref().clone();
            self.windows.selected.clear();
        }
        self.editor = RegionEditor::new(to);
    }
}
fn valid_stack(layers: &[Layer]) -> bool {
    layers.len() <= 4096
        && layers
            .iter()
            .all(|l| l.coverage.len() <= 4096 && l.coverage.iter().all(|r| r.valid()))
        && layers
            .windows(2)
            .all(|w| w[0].candidate.order < w[1].candidate.order)
}

impl Selection {
    /// Live contour for display only. A failed preview cannot change the committed pixels.
    pub fn preview_mask(&self) -> Option<Arc<Mask>> {
        let adjustment = self.mask.as_deref().zip(self.adjustment);
        let draft = match self.mode {
            Mode::Rectangle => None,
            Mode::Polygon => {
                polygon::preview(self.contour(), Some(self.current), adjustment, &self.layout)
            }
            Mode::Freehand => self.stroke.preview(adjustment, &self.layout),
            Mode::Windows => {
                let proposed = if let Some(rect) = self.region.bounds() {
                    self.windows.preview_rect(rect, &self.layout).ok().flatten()
                } else {
                    self.windows
                        .candidate_at(self.pressed.unwrap_or(self.current))
                        .and_then(|(i, _)| {
                            self.windows.preview_window(i, &self.layout).ok().flatten()
                        })
                };
                proposed.map(Mask::from)
            }
        };
        draft.map(Arc::new).or_else(|| self.mask())
    }
    /// Apply key repeats as one reversible gesture until key-up.
    pub fn nudge(&mut self, action: RegionNudge) -> bool {
        if self.busy() || self.dragging() || self.adjustment.is_some() {
            return false;
        }
        let Some(from) = self.confirmed() else {
            return false;
        };
        if self.mode == Mode::Rectangle {
            return self.editor.begin_keyboard() && self.editor.nudge(action, self.source.bounds());
        }
        if self.keyboard_mask.is_none() {
            self.keyboard_mask = self.mask.clone();
        }
        if let RegionNudge::Move { dx, dy } = action {
            let next = region::translated(from, dx, dy, self.source.bounds());
            self.move_shape(from, next);
        } else if self.mode == Mode::Windows
            && self
                .windows
                .nudge_rectangle(from, action, &self.layout)
                .is_ok()
        {
            self.commit_windows();
        }
        self.confirmed() != Some(from)
    }
    pub fn finish_keyboard(&mut self) {
        self.keyboard_mask = None;
        self.editor.finish_keyboard();
    }
    pub fn cancel_keyboard(&mut self) -> bool {
        if let Some(mask) = self.keyboard_mask.take() {
            if self.mode == Mode::Windows {
                self.windows.mask = mask.parts_arc().as_ref().clone();
            }
            self.set_mask(mask);
            true
        } else {
            self.editor.cancel_keyboard()
        }
    }
    fn cancel_draft(&mut self) {
        self.region.cancel();
        self.drag = None;
        self.pressed = None;
        self.editor.cancel();
        self.adjustment = None;
        self.windows.adjustment = None;
        self.stroke = freehand::Stroke::default();
        self.contour = polygon::Polygon::default();
    }
    /// Return true when Escape was consumed here. A second Escape may dismiss the host.
    pub fn cancel(&mut self) -> bool {
        if self.cancel_output() || self.cancel_keyboard() {
            return true;
        }
        if self.dragging() || self.adjustment.is_some() || !self.contour.points.is_empty() {
            self.cancel_draft();
            return true;
        }
        false
    }
    /// Right-click during a held adjustment discards both paths but keeps the
    /// active drawing mode. Losing capture uses cancel() and preserves the base.
    pub fn cancel_held_adjustment(&mut self) -> bool {
        if self.mode != Mode::Freehand
            || self.adjustment.is_none()
            || !self.dragging()
            || self.busy()
        {
            return false;
        }
        self.reset();
        true
    }
    pub fn reset(&mut self) {
        self.cancel_output();
        self.cancel_draft();
        self.editor = RegionEditor::default();
        self.windows.selected.clear();
        self.windows.mask.clear();
        self.mask = None;
        self.keyboard_mask = None;
    }
    pub fn begin_output(&mut self) -> Option<Output> {
        if self.busy() {
            return None;
        }
        let (bounds, mask) = if self.mode == Mode::Windows && self.adjustment.is_some() {
            let target = if let Some(b) = self.region.bounds() {
                layers::DraftOutput::Rectangle(b)
            } else {
                layers::DraftOutput::Window(
                    self.windows
                        .candidate_at(self.pressed.unwrap_or(self.current))?
                        .0,
                )
            };
            let mask = Mask::from(self.windows.output_target(target, &self.layout).ok()?);
            (mask.bounds()?, Some(Arc::new(mask)))
        } else {
            (self.bounds()?, self.mask())
        };
        bounds.pixel_bytes().ok()?;
        self.finish_keyboard();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.pending = Some(cancelled.clone());
        Some(Output {
            cancelled,
            source: self.source.clone(),
            bounds,
            mask,
        })
    }
    pub fn accepts(&self, output: &Output) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|id| Arc::ptr_eq(id, &output.cancelled))
            && !output.cancelled.load(Ordering::Acquire)
    }
    pub fn complete(&mut self, output: &Output, success: bool) -> bool {
        if !self.accepts(output) {
            return false;
        }
        self.pending = None;
        if success {
            self.reset();
        }
        true
    }
    pub fn cancel_output(&mut self) -> bool {
        if let Some(pending) = self.pending.take() {
            pending.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }
}
