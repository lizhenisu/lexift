use crate::Document;
use gpui_kit::{Pixels, Point, Window, point, px};
use lexift_capture::Rect;
use lexift_picture::{PinState, PreciseViewport, Projection};

pub(crate) const HEADER: f32 = 48.;
pub(crate) const FOOTER: f32 = 42.;
pub(crate) const GUTTER: f64 = 24.;

/// Preferred *physical* size. Respect the current work area on the first frame.
pub fn editor_size(image: [u32; 2], work_area: Rect, dpi_scale: f32) -> [u32; 2] {
    let dpi = if dpi_scale.is_finite() && dpi_scale > 0. {
        dpi_scale
    } else {
        1.
    };
    let area = [work_area.width(), work_area.height()];
    std::array::from_fn(|i| {
        // A short landscape source may become taller after a resize and
        // quarter-turn. Leave room without resizing the window during edits.
        let min = [780., 600.][i] * dpi;
        let ideal = [1160., 820.][i] * dpi;
        // Keep the centered image clear of the normal two-row annotation
        // toolbar when the work area permits. A zoomed image can still
        // extend beneath the movable toolbar.
        let inset = lexift_annotation_ui::Toolbar::STANDARD_HEIGHT_DIP + GUTTER as f32;
        let border = [96., HEADER + FOOTER + 2. * inset][i] * dpi;
        let cap = (area[i] as f32 * 0.9).floor();
        (image[i] as f32 + border)
            .clamp(min, ideal)
            .min(cap)
            .max(1.)
            .round() as u32
    })
}
/// Keep the default strip stable across pan/zoom. When a centered document
/// nearly fits above the strip at 1:1, share the spare space with the footer.
/// An oversized document necessarily runs underneath. Ease back to the normal
/// floating margin as overlap grows instead of jumping at the fit boundary.
pub(crate) fn toolbar_top(stage_px: f64, image_px: u32, dpi: f32, strip: f32) -> f32 {
    let last = (stage_px as f32 / dpi - strip).max(0.);
    let bottom = ((stage_px + f64::from(image_px)) / 2.).ceil() as f32 / dpi;
    let inset = ((last - bottom).abs() * 0.5).min(14.);
    (last - inset).max(0.)
}

#[derive(Clone)]
pub(crate) struct Layout {
    pub view: PreciseViewport,
    pub projection: Projection,
    pub dpi: f32,
    pub top: f32,
    pub left: f32,
    surface: Surface,
    placing: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    Editor,
    PassivePin,
    EditingPin,
}

impl Layout {
    pub fn new(document: &Document, window: &Window, pin: Option<PinState>, editing: bool) -> Self {
        let passive = pin.filter(|_| !editing);
        let dpi = window.scale_factor().max(0.25);
        let size = window.viewport_size();
        let top = if passive.is_some() { 0. } else { HEADER };
        let bottom = if passive.is_some() { 0. } else { FOOTER };
        let screen = [
            size.width.as_f32().max(1.),
            (size.height.as_f32() - top - bottom).max(1.),
        ];
        let projection = match passive {
            Some(state) => document.pin_projection(state.marks_hidden),
            None => document.projection(),
        }
        .expect("validated source");
        let extent = projection.size.map(f64::from);
        let content = [0., 0., extent[0], extent[1]];
        let size = screen.map(|n| f64::from(n * dpi).round().max(1.));
        let mut state = Self {
            projection,
            view: if pin.is_some() {
                PreciseViewport::new(content, size)
            } else {
                PreciseViewport::editor(content, size)
            },
            dpi,
            top,
            left: 0.,
            surface: match (pin, editing) {
                (None, _) => Surface::Editor,
                (Some(_), true) => Surface::EditingPin,
                (Some(_), false) => Surface::PassivePin,
            },
            placing: true,
        };
        state.fit();
        state
    }
    pub fn width(&self) -> f32 {
        self.view.size[0] as f32 / self.dpi
    }
    pub fn height(&self) -> f32 {
        self.view.size[1] as f32 / self.dpi
    }
    pub fn fit(&mut self) {
        let passive = self.surface == Surface::PassivePin;
        let padding = if passive {
            0.
        } else {
            GUTTER * 2. * f64::from(self.dpi)
        };
        let max = if passive { f64::INFINITY } else { 1. };
        let size = self.projection.size.map(f64::from);
        let scale = (0..2)
            .map(|i| (self.view.size[i] - padding).max(1.) / size[i])
            .fold(max, f64::min);
        self.view.center_at_scale(scale);
        // Preserve the source point at the center of a reduced document.
        // Rounding here at 2% would move its anchor by up to 25 source
        // pixels when the user returns to 1:1. A native-size image or a
        // pin still starts on the physical pixel grid.
        if self.surface != Surface::Editor || self.view.scale >= 1. {
            self.view.offset = self.view.offset.map(f64::round);
        }
    }
    /// Native frame sizing can replace the provisional GPUI client area
    /// during the first presentation. Follow that change only until the
    /// editor becomes active, then retain the physical scale and center.
    pub fn resize_client(&mut self, size: [f64; 2], dpi: f32) {
        self.dpi = dpi;
        self.view.resize(size);
        if self.placing {
            self.fit();
        }
    }
    pub fn end_placement(&mut self) {
        self.placing = false;
    }
    pub fn zoom(&mut self, scale: f64) -> bool {
        if !self.view.zoom_at(self.center(), scale) {
            return false;
        }
        self.end_placement();
        true
    }
    pub fn wheel(&mut self, point: [f64; 2], delta: f64) -> bool {
        if !self.view.wheel(point, delta) {
            return false;
        }
        self.end_placement();
        true
    }
    pub fn finish_pan(&mut self, original: [f64; 2]) {
        self.view.finish_pan();
        if self.view.offset != original {
            self.end_placement();
        }
    }
    pub fn center(&self) -> [f64; 2] {
        self.view.size.map(|n| n * 0.5)
    }
    pub fn local(&self, at: Point<Pixels>) -> [f64; 2] {
        [
            f64::from((at.x.as_f32() - self.left) * self.dpi),
            f64::from((at.y.as_f32() - self.top) * self.dpi),
        ]
    }
    pub fn source(&self, p: [f64; 2]) -> [f64; 2] {
        self.projection.inverse(self.view.source(p))
    }
    pub fn screen(&self, p: [f64; 2]) -> [f32; 2] {
        let pos = self.view.screen(self.projection.forward(p));
        pos.map(|n| n as f32 / self.dpi)
    }
    pub fn tile_at(&self) -> Point<Pixels> {
        point(
            px(self.view.offset[0] as f32 / self.dpi),
            px(self.view.offset[1] as f32 / self.dpi),
        )
    }
    pub fn units(&self) -> f32 {
        let extent = if self.projection.orientation.swaps_axes() {
            self.projection.visible.height()
        } else {
            self.projection.visible.width()
        };
        (extent as f32 / self.projection.size[0] as f32).clamp(0.25, 16.)
    }
    pub fn reset_projection(&mut self, projection: Projection) {
        let old = self.projection;
        self.projection = projection;
        if old.visible != projection.visible
            || old.orientation != projection.orientation
            || old.size != projection.size
        {
            let dims = projection.size.map(f64::from);
            self.view.content = [0., 0., dims[0], dims[1]];
            self.fit();
        }
    }
    pub fn stage_point(&self, point: [f64; 2]) -> bool {
        (0..2).all(|i| point[i] >= 0. && point[i] < self.view.size[i])
    }
}
