//! Transient screen annotation state in physical virtual-desktop coordinates.
use crate::geometry::Rect;
mod mosaic;
mod sticker;
pub use sticker::{StickerAnnotation, StickerTexture};
#[cfg(test)]
mod history_tests;
mod sequence;
pub use mosaic::{MosaicAnnotation, MosaicEffect};
pub use sequence::{SequenceAnnotation, SequenceFormat, SequenceShape, sequence_label};

pub use lexift_capture::Bounds;

/// Centers a magnifier output frame around its sampled desktop region.
pub fn magnifier_output_for_source(source: Bounds, zoom: f32) -> Bounds {
    let zoom = zoom.clamp(1., 8.);
    let width = source.width() * zoom;
    let height = source.height() * zoom;
    let left = source.left - (width - source.width()) / 2.;
    let top = source.top - (height - source.height()) / 2.;
    Bounds {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Rectangle,
    Ellipse,
    SpotlightRectangle,
    SpotlightEllipse,
    Pencil,
    HighlightLine,
    HighlightRectangle,
    Arrow,
    Polyline,
    Magnifier,
    Text,
    Sequence,
    MosaicArea,
    MosaicBrush,
    StickerArea,
    StickerBrush,
}
/// Transient editing permission; never stored in document or undo snapshots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditScope {
    #[default]
    All,
    None,
    Geometry,
    Spotlight,
    Highlight,
    Arrow,
    Polyline,
    Magnifier,
    Text,
    Sequence,
    Mosaic,
    Sticker,
}
impl EditScope {
    pub fn allows(self, kind: Kind) -> bool {
        kind.is_editable() && (self == Self::All || self == kind.edit_scope())
    }
}
impl Kind {
    pub fn edit_scope(self) -> EditScope {
        match self {
            Self::Rectangle | Self::Ellipse => EditScope::Geometry,
            Self::SpotlightRectangle | Self::SpotlightEllipse => EditScope::Spotlight,
            Self::HighlightLine | Self::HighlightRectangle => EditScope::Highlight,
            Self::Arrow => EditScope::Arrow,
            Self::Polyline => EditScope::Polyline,
            Self::Magnifier => EditScope::Magnifier,
            Self::Text => EditScope::Text,
            Self::Sequence => EditScope::Sequence,
            Self::MosaicArea | Self::MosaicBrush => EditScope::Mosaic,
            Self::StickerArea | Self::StickerBrush => EditScope::Sticker,
            Self::Pencil => EditScope::None,
        }
    }
}
impl Kind {
    /// Completed freehand marks remain visible and erasable, but cannot be edited.
    pub fn is_editable(self) -> bool {
        !matches!(self, Self::Pencil | Self::MosaicBrush | Self::StickerBrush)
    }

    pub fn is_spotlight(self) -> bool {
        matches!(self, Self::SpotlightRectangle | Self::SpotlightEllipse)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub color: [u8; 3],
    pub width: f32,
    pub rounding: f32,
    pub fill: bool,
    pub dash: u8,
    pub outline: bool,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            color: [217, 71, 43],
            width: 4.,
            rounding: 21.,
            fill: false,
            dash: 0,
            outline: true,
        }
    }
}

/// Session-local identity. Drafts remain unassigned until document insertion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ObjectId(u64);

impl ObjectId {
    pub const DRAFT: Self = Self(0);

    pub fn value(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    /// Local glyph frame at creation; geometry stays in original image coordinates.
    pub image_basis: super::image_transform::Orientation,
    pub erased: Vec<super::annotation_erase::ErasedCoverage>,
    pub id: ObjectId,
    pub bounds: Bounds,
    pub kind: Kind,
    pub style: Style,
    /// Physical desktop points for pencil strokes and line endpoints.
    pub points: Vec<(f32, f32)>,
    pub extra: Extra,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Endpoint {
    #[default]
    None,
    OpenArrow,
    Arrow,
    FilledArrow,
    Circle,
    OpenCircle,
    Diamond,
    OpenDiamond,
    Bar,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MagnifierConnector {
    #[default]
    Plain,
    Dot,
    Frame,
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextBackground {
    pub color: [u8; 3],
    pub opacity: u8,
    pub rounding: f32,
    pub padding: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextOutline {
    pub color: [u8; 3],
    pub width: f32,
}

/// Text geometry uses an unrotated `Object::bounds`; visual handles rotate about its center.
#[derive(Clone, Debug, PartialEq)]
pub struct TextAnnotation {
    pub content: String,
    pub font_family: String,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub outline: Option<TextOutline>,
    pub background: Option<TextBackground>,
    pub rotation: f32,
    pub linked_arrow: Option<(f32, f32)>,
    /// Scales intrinsic inset and caret allowance along with the font and frame.
    pub layout_scale: f32,
    pub linked_arrow_control: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WatermarkPosition {
    #[default]
    Tile,
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
    TopCenter,
    BottomCenter,
    Center,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Watermark {
    pub template: String,
    /// Time placeholders are resolved only when the user applies the watermark.
    pub content: String,
    pub font_family: String,
    pub font_size: f32,
    pub opacity: u8,
    pub color: [u8; 3],
    pub position: WatermarkPosition,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Extra {
    #[default]
    None,
    Arrow {
        curved: bool,
        head: bool,
        start: Endpoint,
        end: Endpoint,
    },
    Polyline {
        curved: bool,
        head: bool,
        start: Endpoint,
        end: Endpoint,
    },
    Magnifier {
        output: Bounds,
        zoom: f32,
        ellipse: bool,
        connector: MagnifierConnector,
        erase_annotations: bool,
        antialias: bool,
        shadow: bool,
    },
    Text(TextAnnotation),
    Sequence(SequenceAnnotation),
    Mosaic(MosaicAnnotation),
    Sticker(StickerAnnotation),
}

impl Kind {
    pub fn tool(self) -> usize {
        match self {
            Self::Pencil => 3,
            Self::HighlightLine | Self::HighlightRectangle => 4,
            Self::Arrow => 5,
            Self::Polyline => 6,
            Self::Magnifier => 7,
            Self::Text => 8,
            Self::Sequence => 10,
            Self::MosaicArea | Self::MosaicBrush => 11,
            Self::StickerArea | Self::StickerBrush => 12,
            Self::SpotlightRectangle | Self::SpotlightEllipse => 2,
            _ => 0,
        }
    }
}

impl Object {
    /// Editing permission is shared with filtered hit testing and tool scopes.
    pub fn is_editable(&self) -> bool {
        self.kind.is_editable()
    }
    pub fn toggle_text_arrow(&mut self, scale: f32) {
        if let Extra::Sequence(s) = &mut self.extra {
            s.caption.linked_arrow = if s.caption.linked_arrow.is_some() {
                None
            } else {
                Some((self.bounds.right + 100. * scale, self.bounds.center().1))
            };
            s.caption.linked_arrow_control = None;
            return;
        }
        let b = self.bounds;
        if let Extra::Text(text) = &mut self.extra {
            text.linked_arrow = if text.linked_arrow.is_some() {
                None
            } else {
                Some((b.right + 100. * scale, b.center().1))
            };
            text.linked_arrow_control = None;
        }
    }
    pub fn text_arrow_anchor(&self) -> Option<(f32, f32)> {
        if self.kind == Kind::Sequence {
            return self.sequence_badge_proxy()?.text_arrow_anchor();
        }
        let Extra::Text(text) = &self.extra else {
            return None;
        };
        let tip = text.linked_arrow?;
        let local_tip = unrotate_text_point(tip, self.bounds, text.rotation);
        let (cx, cy) = self.bounds.center();
        let (dx, dy) = (local_tip.0 - cx, local_tip.1 - cy);
        if dx.abs() <= f32::EPSILON && dy.abs() <= f32::EPSILON {
            return Some(rotate_text_point(
                (self.bounds.right, cy),
                self.bounds,
                text.rotation,
            ));
        }
        let half_w = self.bounds.width() / 2.;
        let half_h = self.bounds.height() / 2.;
        let factor = (half_w / dx.abs().max(f32::EPSILON)).min(half_h / dy.abs().max(f32::EPSILON));
        Some(rotate_text_point(
            (cx + dx * factor, cy + dy * factor),
            self.bounds,
            text.rotation,
        ))
    }
    /// Projects the text connector into the same geometry used by standalone arrows.
    pub fn text_link_arrow(&self) -> Option<Object> {
        if let Extra::Sequence(s) = &self.extra {
            let mut arrow = self.sequence_badge_proxy()?.text_link_arrow()?;
            arrow.style.width = (s.size * 0.12).max(1.);
            if let Extra::Arrow { end, .. } = &mut arrow.extra {
                *end = s.endpoint;
            }
            return Some(arrow);
        }
        let Extra::Text(text) = &self.extra else {
            return None;
        };
        let tip = text.linked_arrow?;
        let anchor = self.text_arrow_anchor()?;
        let mut points = vec![anchor, tip];
        if let Some(control) = text.linked_arrow_control {
            points.push(control);
        }
        Some(Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            kind: Kind::Arrow,
            bounds: Bounds::from_corners(anchor, tip),
            style: self.style,
            points,
            extra: Extra::Arrow {
                curved: text.linked_arrow_control.is_some(),
                head: true,
                start: Endpoint::None,
                end: Endpoint::FilledArrow,
            },
        })
    }
    /// Changes magnification while keeping the output frame at its current center.
    pub fn set_magnifier_zoom_centered(&mut self, requested_zoom: f32) {
        let Extra::Magnifier { output, zoom, .. } = &mut self.extra else {
            return;
        };
        let next_zoom = requested_zoom.clamp(1., 8.);
        if *zoom == next_zoom {
            return;
        }
        let center_x = (output.left + output.right) / 2.;
        let center_y = (output.top + output.bottom) / 2.;
        let half_width = self.bounds.width() * next_zoom / 2.;
        let half_height = self.bounds.height() * next_zoom / 2.;
        *output = Bounds {
            left: center_x - half_width,
            top: center_y - half_height,
            right: center_x + half_width,
            bottom: center_y + half_height,
        };
        *zoom = next_zoom;
    }

    /// Returns the displayed centerline, including interpolated curve segments.
    pub fn stroke_points(&self) -> Vec<(f32, f32)> {
        if self.kind == Kind::Arrow {
            if let Extra::Arrow { curved: true, .. } = self.extra
                && self.points.len() >= 3
            {
                let [a, b, c] = [self.points[0], self.points[1], self.points[2]];
                return (0..=32)
                    .map(|i| {
                        let t = i as f32 / 32.;
                        let u = 1. - t;
                        (
                            u * u * a.0 + 2. * u * t * c.0 + t * t * b.0,
                            u * u * a.1 + 2. * u * t * c.1 + t * t * b.1,
                        )
                    })
                    .collect();
            }
            return self.points.iter().take(2).copied().collect();
        }
        if self.kind != Kind::Polyline
            || !matches!(self.extra, Extra::Polyline { curved: true, .. })
            || self.points.len() < 3
        {
            return self.points.clone();
        }
        let mut result = Vec::with_capacity((self.points.len() - 1) * 12 + 1);
        for i in 0..self.points.len() - 1 {
            let p0 = self.points[i.saturating_sub(1)];
            let p1 = self.points[i];
            let p2 = self.points[i + 1];
            let p3 = self.points[(i + 2).min(self.points.len() - 1)];
            for step in 0..12 {
                let t = step as f32 / 12.;
                let axis = |a: f32, b: f32, c: f32, d: f32| {
                    0.5 * ((2. * b)
                        + (-a + c) * t
                        + (2. * a - 5. * b + 4. * c - d) * t * t
                        + (-a + 3. * b - 3. * c + d) * t * t * t)
                };
                result.push((axis(p0.0, p1.0, p2.0, p3.0), axis(p0.1, p1.1, p2.1, p3.1)));
            }
        }
        result.push(*self.points.last().unwrap());
        result
    }
    pub fn round_brush_diameter(&self) -> Option<f32> {
        match (&self.kind, &self.extra) {
            (Kind::MosaicBrush, Extra::Mosaic(m)) => Some(m.diameter),
            (Kind::StickerBrush, Extra::Sticker(s)) => Some(s.diameter),
            _ => None,
        }
    }
    pub fn coverage_scale(&self, fallback: f32) -> f32 {
        match &self.extra {
            Extra::Mosaic(m) => m.creation_scale,
            Extra::Sticker(s) => s.creation_scale,
            _ => fallback,
        }
    }
    pub fn refresh_bounds(&mut self) {
        if let Some(&(x, y)) = self.points.first() {
            self.bounds = Bounds::from_corners((x, y), (x, y));
            for &(x, y) in &self.points {
                self.bounds.left = self.bounds.left.min(x);
                self.bounds.top = self.bounds.top.min(y);
                self.bounds.right = self.bounds.right.max(x);
                self.bounds.bottom = self.bounds.bottom.max(y);
            }
            if let Some(diameter) = self.round_brush_diameter() {
                let radius = diameter / 2.;
                self.bounds.left -= radius;
                self.bounds.top -= radius;
                self.bounds.right += radius;
                self.bounds.bottom += radius;
            }
        }
    }
    /// Drops redundant samples while retaining corners and the newest endpoint.
    pub fn append_point(&mut self, point: (f32, f32), tolerance: f32) {
        if self.points.len() >= crate::MAX_POINTS {
            return;
        }
        if self
            .points
            .last()
            .is_some_and(|p| distance(*p, point) < tolerance)
        {
            return;
        }
        let n = self.points.len();
        if n >= 2
            && segment_distance(self.points[n - 1], self.points[n - 2], point) < tolerance * 0.25
        {
            self.points.pop();
        }
        self.points.push(point);
        self.refresh_bounds();
    }
    /// Glyph-local coordinates keep new text upright without rewriting original image geometry.
    pub fn image_point(&self, p: (f32, f32)) -> (f32, f32) {
        self.basis_point(p, self.image_basis)
    }
    pub fn local_point(&self, p: (f32, f32)) -> (f32, f32) {
        self.basis_point(p, self.image_basis.inverse())
    }
    fn basis_point(&self, p: (f32, f32), basis: super::image_transform::Orientation) -> (f32, f32) {
        if !matches!(self.kind, Kind::Text | Kind::Sequence) {
            return p;
        }
        let [a, b, c, d] = basis.matrix();
        let x = (self.bounds.left + self.bounds.right) * 0.5;
        let y = (self.bounds.top + self.bounds.bottom) * 0.5;
        (
            x + a as f32 * (p.0 - x) + b as f32 * (p.1 - y),
            y + c as f32 * (p.0 - x) + d as f32 * (p.1 - y),
        )
    }
    /// Text reflow preserves its source-space glyph anchor, including mirrored image frames.
    pub fn set_text_layout(&mut self, bounds: Bounds) {
        let anchor = self.image_point((self.bounds.left, self.bounds.top));
        self.bounds = bounds;
        let next = self.image_point((bounds.left, bounds.top));
        self.move_by(anchor.0 - next.0, anchor.1 - next.1);
    }
    pub fn hit_path(&self, point: (f32, f32), scale: f32) -> bool {
        let point = self.local_point(point);
        let tolerance = if let Some(diameter) = self.round_brush_diameter() {
            diameter / 2. + 6. * scale
        } else {
            (self.style.width / 2. + 6.) * scale
        };
        let rendered = self.stroke_points();
        let points = rendered.as_slice();
        if self.kind == Kind::Polyline
            && self.style.fill
            && rendered.len() >= 3
            && polygon_contains(point, &rendered)
        {
            return true;
        }
        points
            .first()
            .is_some_and(|p| distance(*p, point) <= tolerance)
            || points
                .windows(2)
                .any(|p| segment_distance(point, p[0], p[1]) <= tolerance)
    }
    pub fn edit_handles(&self, scale: f32) -> Vec<(f32, f32)> {
        self.local_edit_handles(scale)
            .into_iter()
            .map(|p| self.image_point(p))
            .collect()
    }
    fn local_edit_handles(&self, scale: f32) -> Vec<(f32, f32)> {
        if self.kind == Kind::Sequence {
            return self.sequence_handles(scale);
        }
        if !self.is_editable() {
            return Vec::new();
        }
        if let Extra::Text(text) = &self.extra {
            let b = self.bounds;
            // Keep the operation squares outside the editable body. On short text,
            // controls centred on the corners otherwise cover every body hit.
            let gap = 9. * scale;
            let corners = [
                (b.left - gap, b.top - gap),
                (b.right + gap, b.top - gap),
                (b.left - gap, b.bottom + gap),
                (b.right + gap, b.bottom + gap),
            ];
            let mut handles = corners
                .into_iter()
                .map(|point| rotate_text_point(point, b, text.rotation))
                .collect::<Vec<_>>();
            if let Some(tip) = text.linked_arrow {
                handles.push(tip);
                if let Some(arrow) = self.text_link_arrow() {
                    handles.push(arrow.edit_handles(scale)[2]);
                }
            }
            return handles;
        }
        if self.kind == Kind::Arrow && self.points.len() >= 2 {
            let a = self.points[0];
            let b = self.points[1];
            let midpoint = if matches!(self.extra, Extra::Arrow { curved: true, .. })
                && self.points.len() >= 3
            {
                let control = self.points[2];
                (
                    (a.0 + 2. * control.0 + b.0) / 4.,
                    (a.1 + 2. * control.1 + b.1) / 4.,
                )
            } else {
                ((a.0 + b.0) / 2., (a.1 + b.1) / 2.)
            };
            return vec![a, b, midpoint];
        }
        if matches!(
            self.kind,
            Kind::Arrow | Kind::Polyline | Kind::HighlightLine
        ) {
            return self.points.clone();
        }
        let mut handles = self.bounds.handles().to_vec();
        if let Extra::Magnifier { output, .. } = self.extra {
            handles.extend(output.handles());
        }
        if matches!(
            self.kind,
            Kind::HighlightRectangle | Kind::MosaicArea | Kind::StickerArea
        ) {
            handles = super::annotation_erase::RoundedRectangle {
                bounds: self.bounds,
                rounding: self.style.rounding,
                creation_scale: self.coverage_scale(scale),
            }
            .handles(scale);
        }
        handles
    }
    pub fn move_by(&mut self, dx: f32, dy: f32) {
        if !self.is_editable() {
            return;
        }
        for cut in &mut self.erased {
            cut.move_by(dx, dy);
        }
        self.bounds = self.bounds.moved(dx, dy);
        if let Extra::Sticker(sticker) = &mut self.extra {
            sticker.origin.0 += dx;
            sticker.origin.1 += dy;
        }
        if let Extra::Sequence(s) = &mut self.extra {
            s.caption_bounds = s.caption_bounds.moved(dx, dy);
        }
        for p in &mut self.points {
            p.0 += dx;
            p.1 += dy;
        }
        if let Extra::Magnifier { output, .. } = &mut self.extra {
            *output = output.moved(dx, dy);
        }
    }
    pub fn move_from(&mut self, origin: (f32, f32), dx: f32, dy: f32) {
        if let Extra::Magnifier { output, .. } = &mut self.extra {
            // The new object starts with the source inside the output frame.
            // Give the source precedence so its body still moves both regions.
            if inside(self.bounds, origin, 0.) {
                self.move_by(dx, dy);
            } else if inside(*output, origin, 0.) {
                use super::annotation_erase::ErasePart;
                *output = output.moved(dx, dy);
                if dx != 0. || dy != 0. {
                    self.erased
                        .retain(|cut| cut.part != ErasePart::MagnifierConnector);
                }
                for cut in &mut self.erased {
                    if cut.applies_to(ErasePart::MagnifierOutput) {
                        cut.move_by(dx, dy);
                    }
                }
            } else {
                self.move_by(dx, dy);
            }
        } else {
            self.move_by(dx, dy);
        }
    }
    pub fn resize_to(&mut self, target: Bounds) {
        if !self.is_editable() {
            return;
        }
        let b = self.bounds;
        if let Extra::Sticker(sticker) = &mut self.extra {
            sticker.resize(b, target);
        }
        for cut in &mut self.erased {
            cut.resize(b, target);
        }
        if let Some(original_diameter) = self.round_brush_diameter() {
            // Map the centreline inside the resized round-cap envelope. Using the
            // envelope itself would count the cap radius twice on every resize.
            let radius = original_diameter / 2.;
            let factor = ((target.width() / b.width().max(1.))
                * (target.height() / b.height().max(1.)))
            .sqrt();
            let diameter = (original_diameter * factor)
                .min(target.width().min(target.height()))
                .max(1.);
            let next_radius = diameter / 2.;
            for p in &mut self.points {
                let axis = |v: f32, old: f32, extent: f32, next: f32, size: f32| {
                    if extent <= original_diameter + f32::EPSILON {
                        next + size / 2.
                    } else {
                        next + next_radius
                            + (v - old - radius) / (extent - original_diameter) * (size - diameter)
                    }
                };
                p.0 = axis(p.0, b.left, b.width(), target.left, target.width());
                p.1 = axis(p.1, b.top, b.height(), target.top, target.height());
            }
            match &mut self.extra {
                Extra::Mosaic(m) => m.diameter = diameter,
                Extra::Sticker(s) => s.diameter = diameter,
                _ => {}
            }
            self.refresh_bounds();
            return;
        }
        for p in &mut self.points {
            p.0 = target.left + (p.0 - b.left) / b.width().max(1.) * target.width();
            p.1 = target.top + (p.1 - b.top) / b.height().max(1.) * target.height();
        }
        self.bounds = target;
    }
    pub fn edit_handle(&mut self, handle: usize, point: (f32, f32), scale: f32) {
        let point = self.local_point(point);
        let basis = self.image_basis;
        let old = (
            (self.bounds.left + self.bounds.right) * 0.5,
            (self.bounds.top + self.bounds.bottom) * 0.5,
        );
        self.image_basis = Default::default();
        self.local_edit_handle(handle, point, scale);
        let new = (
            (self.bounds.left + self.bounds.right) * 0.5,
            (self.bounds.top + self.bounds.bottom) * 0.5,
        );
        let [a, b, c, d] = basis.matrix();
        let x = new.0 - old.0;
        let y = new.1 - old.1;
        self.move_by(
            a as f32 * x + b as f32 * y - x,
            c as f32 * x + d as f32 * y - y,
        );
        self.image_basis = basis;
    }
    fn local_edit_handle(&mut self, handle: usize, point: (f32, f32), scale: f32) {
        if self.kind == Kind::Sequence {
            if matches!(handle, 5 | 6)
                && let Some(mut arrow) = self.text_link_arrow()
            {
                arrow.edit_handle(if handle == 5 { 1 } else { 2 }, point, scale);
                if let Extra::Sequence(s) = &mut self.extra {
                    s.caption.linked_arrow = Some(arrow.points[1]);
                    s.caption.linked_arrow_control = arrow.points.get(2).copied();
                }
            }
            return;
        }
        if !self.is_editable() {
            return;
        }
        if !point.0.is_finite() || !point.1.is_finite() {
            return;
        }
        let link_anchor = self.text_arrow_anchor();
        if let Extra::Text(text) = &mut self.extra {
            let center = self.bounds.center();
            match handle {
                0 => {
                    let initial = (self.bounds.top - center.1).atan2(self.bounds.left - center.0);
                    let previous = text.rotation;
                    text.rotation = (point.1 - center.1).atan2(point.0 - center.0) - initial;
                    for cut in &mut self.erased {
                        cut.rotate(center, text.rotation - previous);
                    }
                }
                4 => text.linked_arrow = Some(point),
                5 => {
                    if let (Some(anchor), Some(tip)) = (link_anchor, text.linked_arrow) {
                        let midpoint = ((anchor.0 + tip.0) / 2., (anchor.1 + tip.1) / 2.);
                        text.linked_arrow_control = if distance(point, midpoint) <= 2. * scale {
                            None
                        } else {
                            Some((2. * point.0 - midpoint.0, 2. * point.1 - midpoint.1))
                        };
                    }
                }
                3 => {
                    let anchored = rotate_text_point(
                        (self.bounds.left, self.bounds.top),
                        self.bounds,
                        text.rotation,
                    );
                    let local = unrotate_text_point(point, self.bounds, text.rotation);
                    let local = (local.0 - 9. * scale, local.1 - 9. * scale);
                    let old_width = self.bounds.width().max(1.);
                    let old_height = self.bounds.height().max(1.);
                    let anchor = (self.bounds.left, self.bounds.top);
                    let factor = ((local.0 - anchor.0) / old_width)
                        .max((local.1 - anchor.1) / old_height)
                        .max(5. / text.font_size);
                    if !factor.is_finite()
                        || !(text.font_size * factor).is_finite()
                        || !(old_width * factor).is_finite()
                        || !(old_height * factor).is_finite()
                        || !(text.layout_scale * factor).is_finite()
                    {
                        return;
                    }
                    let (width, height) = (old_width * factor, old_height * factor);
                    let (sin, cos) = text.rotation.sin_cos();
                    let left = anchored.0 - width / 2. + cos * width / 2. - sin * height / 2.;
                    let top = anchored.1 - height / 2. + sin * width / 2. + cos * height / 2.;
                    let next = Bounds {
                        left,
                        top,
                        right: left + width,
                        bottom: top + height,
                    };
                    if ![next.left, next.top, next.right, next.bottom]
                        .into_iter()
                        .all(f32::is_finite)
                    {
                        return;
                    }
                    for cut in &mut self.erased {
                        cut.rotate(self.bounds.center(), -text.rotation);
                        cut.resize(self.bounds, next);
                        cut.rotate(next.center(), text.rotation);
                    }
                    self.bounds = next;
                    text.font_size *= factor;
                    text.layout_scale *= factor;
                    if let Some(background) = &mut text.background {
                        background.padding *= factor;
                        background.rounding *= factor;
                    }
                    if let Some(outline) = &mut text.outline {
                        outline.width *= factor;
                    }
                }
                _ => {}
            }
        } else if self.kind == Kind::Arrow && handle == 2 && self.points.len() >= 2 {
            let a = self.points[0];
            let b = self.points[1];
            let midpoint = ((a.0 + b.0) / 2., (a.1 + b.1) / 2.);
            if distance(point, midpoint) <= 2. * scale {
                self.points.truncate(2);
                if let Extra::Arrow { curved, .. } = &mut self.extra {
                    *curved = false;
                }
            } else {
                let control = (2. * point.0 - midpoint.0, 2. * point.1 - midpoint.1);
                if self.points.len() == 2 {
                    self.points.push(control);
                } else {
                    self.points[2] = control;
                }
                if let Extra::Arrow { curved, .. } = &mut self.extra {
                    *curved = true;
                }
            }
            self.refresh_bounds();
        } else if matches!(
            self.kind,
            Kind::Arrow | Kind::Polyline | Kind::HighlightLine
        ) {
            if let Some(p) = self.points.get_mut(handle) {
                *p = point;
            }
            self.refresh_bounds();
        } else if let Extra::Magnifier { output, zoom, .. } = &mut self.extra {
            if handle >= 8 {
                let h = handle - 8;
                let resized = output.resized(h, point);
                *zoom = (if matches!(h, 1 | 6) {
                    resized.height() / self.bounds.height().max(1.)
                } else {
                    resized.width() / self.bounds.width().max(1.)
                })
                .clamp(1., 8.);
                let (width, height) = (self.bounds.width() * *zoom, self.bounds.height() * *zoom);
                if matches!(h, 0 | 3 | 5) {
                    output.left = output.right - width;
                } else {
                    output.right = output.left + width;
                }
                if matches!(h, 0..=2) {
                    output.top = output.bottom - height;
                } else {
                    output.bottom = output.top + height;
                }
            } else {
                self.bounds = self.bounds.resized(handle, point);
                // The source handle must not derive a new zoom from the old output size.
                output.right = output.left + self.bounds.width() * *zoom;
                output.bottom = output.top + self.bounds.height() * *zoom;
            }
        } else if handle >= 8
            && matches!(
                self.kind,
                Kind::HighlightRectangle | Kind::MosaicArea | Kind::StickerArea
            )
        {
            let mut geometry = super::annotation_erase::RoundedRectangle {
                bounds: self.bounds,
                rounding: self.style.rounding,
                creation_scale: self.coverage_scale(scale),
            };
            geometry.edit_handle(handle, point, scale);
            self.style.rounding = geometry.rounding;
        } else {
            self.resize_to(self.bounds.resized(handle, point));
        }
    }
}

fn polygon_contains(point: (f32, f32), polygon: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut previous = polygon.len() - 1;
    for current in 0..polygon.len() {
        let (xi, yi) = polygon[current];
        let (xj, yj) = polygon[previous];
        if (yi > point.1) != (yj > point.1) && point.0 < (xj - xi) * (point.1 - yi) / (yj - yi) + xi
        {
            inside = !inside;
        }
        previous = current;
    }
    inside
}

fn inside(bounds: Bounds, point: (f32, f32), margin: f32) -> bool {
    point.0 >= bounds.left - margin
        && point.0 <= bounds.right + margin
        && point.1 >= bounds.top - margin
        && point.1 <= bounds.bottom + margin
}

pub fn rotate_text_point(point: (f32, f32), bounds: Bounds, angle: f32) -> (f32, f32) {
    let (cx, cy) = bounds.center();
    let (sin, cos) = angle.sin_cos();
    let (x, y) = (point.0 - cx, point.1 - cy);
    (cx + x * cos - y * sin, cy + x * sin + y * cos)
}

pub fn unrotate_text_point(point: (f32, f32), bounds: Bounds, angle: f32) -> (f32, f32) {
    rotate_text_point(point, bounds, -angle)
}

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(f32::EPSILON))
        .clamp(0., 1.);
    distance(p, (a.0 + t * dx, a.1 + t * dy))
}

#[derive(Clone, Debug)]
struct Snapshot {
    bytes: u64,
    image_scale: super::image_resize::ImageScale,
    image_color: super::image_color::Color,
    image_orientation: super::image_transform::Orientation,
    image_crop: Option<Rect>,
    next_sequence: i32,
    objects: Vec<Object>,
    selected: Option<usize>,
    opacity: f32,
    watermark: Option<Watermark>,
    watermark_erased: Vec<super::annotation_erase::ErasedCoverage>,
    spotlight_erased: Vec<super::annotation_erase::ErasedCoverage>,
}

// A Vec clone can shrink the allocation, so the resource charge is not a
// document property. Identity, content and the selection must still match.
impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        self.selected == other.selected && self.same_content(other)
    }
}
impl Snapshot {
    fn same_content(&self, other: &Self) -> bool {
        self.image_scale == other.image_scale
            && self.image_color == other.image_color
            && self.image_orientation == other.image_orientation
            && self.image_crop == other.image_crop
            && self.next_sequence == other.next_sequence
            && self.objects == other.objects
            && self.opacity == other.opacity
            && self.watermark == other.watermark
            && self.watermark_erased == other.watermark_erased
            && self.spotlight_erased == other.spotlight_erased
    }

    /// A new arrow already has an undo checkpoint. Its first width adjustment can
    /// use that checkpoint only while every other part of the document still matches.
    fn follows_arrow_creation(&mut self, after: &Self, previous: &Self, id: ObjectId) -> bool {
        let (Some(original), Some(current)) = (self.objects.last_mut(), after.objects.last())
        else {
            return false;
        };
        if original.id != id || current.id != id || original.kind != Kind::Arrow {
            return false;
        }
        let width = std::mem::replace(&mut original.style.width, current.style.width);
        let width_only = self.same_content(after);
        let mut original = self.objects.pop().unwrap();
        original.style.width = width;
        let only_creation = self.same_content(previous);
        self.objects.push(original);
        width_only && only_creation
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Handle(usize),
    Object(usize),
}

/// Owns the undoable document; a drag is committed as one undo step on release.
#[derive(Clone, Default)]
pub struct Session {
    /// Image-origin parameter units follow the document into pins, including a restored 1:1 scale.
    /// This host contract does not participate in pixel history.
    pub image_pixel_parameters: bool,
    pub image_scale: super::image_resize::ImageScale,
    pub image_color: super::image_color::Color,
    pub image_orientation: super::image_transform::Orientation,
    /// Source-pixel visible range for image editors; None means the complete image.
    pub image_crop: Option<Rect>,
    /// Immutable editable image extent; extra effect samples are not editable pixels.
    pub image_source: Option<Rect>,
    /// Immutable source-space coverage for an editable shaped image.
    pub image_mask: Option<std::sync::Arc<super::mask::Mask>>,
    /// A frozen pointer belongs below ink, separately from unmodified effect samples.
    pub image_cursor: Option<std::sync::Arc<crate::cursor::Cursor>>,
    /// Physical corner radius for the visible image; zero preserves rectangular pixels.
    pub image_corner_radius: u32,
    /// Temporary rectangle decoration frozen in the screenshot output request.
    pub screenshot_decoration: Option<super::decoration::Decoration>,
    pub next_sequence: i32,
    pub objects: Vec<Object>,
    pub selected: Option<usize>,
    pub spotlight_opacity: f32,
    pub watermark: Option<Watermark>,
    pub watermark_erased: Vec<super::annotation_erase::ErasedCoverage>,
    pub spotlight_erased: Vec<super::annotation_erase::ErasedCoverage>,
    /// Current monitor layout for drawing one watermark consistently across magnified samples.
    pub displays: Vec<Rect>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    drag_before: Option<Snapshot>,
    next_object_id: u64,
    edit_scope: EditScope,
    pub(crate) rectangle_erase: Option<super::annotation_erase::RectangleEraseEdit>,
    erase_drag_before: Option<super::annotation_erase::RoundedRectangle>,
}

impl Session {
    pub fn image_contains(&self, point: super::geometry::Point) -> bool {
        self.image_mask.as_ref().is_none_or(|mask| {
            mask.iter().any(|b| {
                point.x >= b.left && point.x < b.right && point.y >= b.top && point.y < b.bottom
            })
        })
    }

    /// Allocation charge for an undo-free image snapshot, including variable-size
    /// object payloads. Call on `restored_image`, whose transaction buffers are empty.
    pub fn image_snapshot_bytes(&self) -> u64 {
        self.image_snapshot_bytes_without_mask().saturating_add(
            self.image_mask
                .as_ref()
                .map_or(0, |mask| mask.owned_bytes() as u64),
        )
    }

    /// Snapshot charge for undo or for a caller accounting shared mask buffers separately.
    pub fn image_snapshot_bytes_without_mask(&self) -> u64 {
        use std::mem::size_of;
        fn erased_bytes(items: &Vec<super::annotation_erase::ErasedCoverage>) -> usize {
            items.capacity() * size_of::<super::annotation_erase::ErasedCoverage>()
                + items
                    .iter()
                    .map(|item| match &item.region {
                        super::annotation_erase::EraseRegion::Brush { points, .. } => {
                            points.capacity() * size_of::<(f32, f32)>()
                        }
                        _ => 0,
                    })
                    .sum::<usize>()
        }
        fn text_bytes(t: &TextAnnotation) -> usize {
            t.content.capacity() + t.font_family.capacity()
        }
        (size_of::<Self>()
            + self.image_cursor.as_deref().map_or(0, |cursor| {
                size_of::<crate::cursor::Cursor>()
                    + match &cursor.pixels {
                        crate::cursor::Pixels::Alpha(p) => p.capacity(),
                        crate::cursor::Pixels::Raster { and, xor } => {
                            and.capacity() + xor.capacity()
                        }
                    }
            })
            + self.objects.capacity() * size_of::<Object>()
            + self.displays.capacity() * size_of::<Rect>()
            + erased_bytes(&self.watermark_erased)
            + erased_bytes(&self.spotlight_erased)
            + self.watermark.as_ref().map_or(0, |w| {
                w.content.capacity() + w.template.capacity() + w.font_family.capacity()
            })
            + self
                .objects
                .iter()
                .map(|o| {
                    o.points.capacity() * size_of::<(f32, f32)>()
                        + erased_bytes(&o.erased)
                        + match &o.extra {
                            Extra::Text(t) => text_bytes(t),
                            Extra::Sequence(s) => text_bytes(&s.caption),
                            _ => 0,
                        }
                })
                .sum::<usize>()) as u64
    }
    /// Start a new editable baseline from retained image content. Object identities,
    /// image coordinates and effect anchors survive; transactions and old history do
    /// not. Allocate future identities above every restored object, including objects
    /// outside the confirmed crop.
    pub fn restored_image(&self) -> Self {
        let mut restored = Self {
            image_scale: self.image_scale,
            image_color: self.image_color,
            image_orientation: self.image_orientation,
            image_crop: self.image_crop,
            image_source: self.image_source,
            image_mask: self.image_mask.clone(),
            image_cursor: self.image_cursor.clone(),
            image_corner_radius: self.image_corner_radius,
            image_pixel_parameters: self.image_pixel_parameters,
            next_sequence: self.next_sequence,
            objects: self.objects.clone(),
            spotlight_opacity: self.spotlight_opacity,
            watermark: self.watermark.clone(),
            watermark_erased: self.watermark_erased.clone(),
            spotlight_erased: self.spotlight_erased.clone(),
            displays: self.displays.clone(),
            next_object_id: self.next_object_id,
            edit_scope: EditScope::All,
            ..Self::default()
        };
        // Export snapshots normally contain committed identities. Treat any draft
        // defensively as a new object without retaining an undo step for insertion.
        restored.next_object_id = restored
            .objects
            .iter()
            .map(|o| o.id.0)
            .max()
            .unwrap_or(0)
            .max(restored.next_object_id);
        for object in &mut restored.objects {
            if object.id == ObjectId::DRAFT {
                restored.next_object_id = restored
                    .next_object_id
                    .checked_add(1)
                    .expect("annotation object identity exhausted");
                object.id = ObjectId(restored.next_object_id);
            }
        }
        restored
    }
    pub fn new() -> Self {
        Self {
            next_sequence: 1,
            spotlight_opacity: 0.1,
            ..Self::default()
        }
    }
    /// Keep undo history while adopting the visible export, including uncommitted drafts.
    /// Draft identities are assigned through normal insertion, so they remain editable.
    pub fn freeze_visible(&self, visible: &Session) -> Self {
        let mut frozen = self.clone();
        frozen.objects = visible
            .objects
            .iter()
            .filter(|o| o.id != ObjectId::DRAFT)
            .cloned()
            .collect();
        frozen.displays = visible.displays.clone();
        frozen.image_scale = visible.image_scale;
        frozen.image_color = visible.image_color;
        frozen.image_orientation = visible.image_orientation;
        frozen.image_crop = visible.image_crop;
        frozen.image_source = visible.image_source;
        frozen.image_pixel_parameters = visible.image_pixel_parameters;
        frozen.watermark = visible.watermark.clone();
        frozen.watermark_erased = visible.watermark_erased.clone();
        frozen.spotlight_erased = visible.spotlight_erased.clone();
        frozen.spotlight_opacity = visible.spotlight_opacity;
        if frozen.drag_before.is_none() && !frozen.snapshot().same_content(&self.snapshot()) {
            frozen.commit_snapshot(self.snapshot());
        }
        frozen.finish_drag();
        frozen.finish_rectangle_erase();
        for draft in visible.objects.iter().filter(|o| o.id == ObjectId::DRAFT) {
            frozen.add(draft.clone());
        }
        frozen.selected = None;
        frozen.set_edit_scope(EditScope::All);
        frozen
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            // Undo entries share no image pixels or immutable selection masks.
            bytes: self.image_snapshot_bytes_without_mask(),
            image_scale: self.image_scale,
            image_color: self.image_color,
            image_orientation: self.image_orientation,
            image_crop: self.image_crop,
            next_sequence: self.next_sequence,
            objects: self.objects.clone(),
            selected: self.editable_selected(),
            opacity: self.spotlight_opacity,
            watermark: self.watermark.clone(),
            watermark_erased: self.watermark_erased.clone(),
            spotlight_erased: self.spotlight_erased.clone(),
        }
    }
    /// Change interaction permissions without recording a document edit.
    pub fn set_edit_scope(&mut self, scope: EditScope) {
        self.edit_scope = scope;
        self.selected = self.editable_selected();
    }
    pub fn can_edit(&self, object: &Object) -> bool {
        object.is_editable() && self.edit_scope.allows(object.kind)
    }
    fn editable_selected(&self) -> Option<usize> {
        self.selected.filter(|&index| {
            self.objects
                .get(index)
                .is_some_and(|object| self.can_edit(object))
        })
    }
    /// One shared shadow and one selected shape, even during an outer slider drag.
    pub(crate) fn edit_spotlight(&mut self, id: ObjectId, style: Style, opacity: f32) {
        if !self.editable_selected().is_some_and(|index| {
            let selected = &self.objects[index];
            selected.id == id && selected.kind.is_spotlight()
        }) {
            return;
        }
        let standalone = self.drag_before.is_none();
        if standalone {
            self.begin_drag();
        }
        self.set_spotlight_opacity(opacity);
        self.update_selected(|item| item.style = style);
        if standalone {
            self.finish_drag();
        }
    }
    pub fn set_spotlight_opacity(&mut self, opacity: f32) {
        let opacity = opacity.clamp(0., 1.);
        if (self.spotlight_opacity - opacity).abs() > 0.0001 {
            if self.drag_before.is_none() {
                self.commit_snapshot(self.snapshot());
            }
            self.spotlight_opacity = opacity;
            self.spotlight_erased.clear();
        }
    }
    pub fn set_watermark(&mut self, watermark: Option<Watermark>) {
        if self.watermark != watermark || !self.watermark_erased.is_empty() {
            if self.drag_before.is_none() {
                self.commit_snapshot(self.snapshot());
            }
            self.watermark = watermark;
            self.watermark_erased.clear();
        }
    }
    /// Commit a validated non-destructive scale without modifying source geometry.
    pub fn resize_image(&mut self, scale: super::image_resize::ImageScale) -> crate::Result<bool> {
        let source = self
            .image_source
            .ok_or_else(|| crate::Error::new("Image source unavailable"))?;
        scale.validate(
            source,
            self.image_crop.unwrap_or(source),
            self.image_orientation,
        )?;
        if self.image_scale == scale {
            return Ok(false);
        }
        self.finish_drag();
        let before = self.snapshot();
        self.image_scale = scale;
        self.commit_snapshot(before);
        Ok(true)
    }
    /// Record one whole-composite color change in the shared chronology.
    pub fn color_image(&mut self, color: super::image_color::Color) -> bool {
        if self.image_source.is_none() || self.image_color == color {
            return false;
        }
        self.finish_drag();
        let before = self.snapshot();
        self.image_color = color;
        self.commit_snapshot(before);
        true
    }
    /// Record one whole-image orientation in the shared annotation chronology.
    pub fn orient_image(&mut self, orientation: super::image_transform::Orientation) -> bool {
        if self.image_source.is_none() || self.image_orientation == orientation {
            return false;
        }
        self.finish_drag();
        let before = self.snapshot();
        self.image_orientation = orientation;
        self.commit_snapshot(before);
        true
    }
    /// Commit one non-destructive crop in the shared annotation chronology.
    pub fn set_image_crop(&mut self, bounds: Rect, image: Rect) -> bool {
        if bounds.left < image.left
            || bounds.top < image.top
            || bounds.right > image.right
            || bounds.bottom > image.bottom
            || bounds.right <= bounds.left
            || bounds.bottom <= bounds.top
        {
            return false;
        }
        if self
            .image_scale
            .validate(image, bounds, self.image_orientation)
            .is_err()
        {
            return false;
        }
        let next = (bounds != image).then_some(bounds);
        if self.image_crop == next {
            return false;
        }
        self.commit_snapshot(self.snapshot());
        self.image_crop = next;
        true
    }
    /// Inspect the next whole-image direction without consuming its history entry.
    pub fn history_changes_image_orientation(&self, forward: bool) -> bool {
        (if forward {
            self.redo.last()
        } else {
            self.undo.last()
        })
        .is_some_and(|n| n.image_orientation != self.image_orientation)
    }
    /// Inspect the next history extent without cloning objects or consuming the entry.
    pub fn history_changes_image_extent(&self, forward: bool, full: Rect) -> bool {
        let next = if forward {
            self.redo.last()
        } else {
            self.undo.last()
        };
        let size = |crop: Option<Rect>, direction: super::image_transform::Orientation| {
            direction
                .rect(crop.unwrap_or(full), full)
                .ok()
                .map(|b| (b.right - b.left, b.bottom - b.top))
        };
        next.is_some_and(|n| {
            n.image_scale != self.image_scale
                || size(n.image_crop, n.image_orientation)
                    != size(self.image_crop, self.image_orientation)
        })
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    /// Only committed document changes invalidate the abandoned history branch.
    fn commit_snapshot(&mut self, before: Snapshot) {
        self.redo.clear();
        self.undo.push(before);
        self.limit_history();
    }
    pub fn history_bytes(&self) -> u64 {
        self.undo
            .iter()
            .chain(self.redo.iter())
            .map(|s| s.bytes)
            .sum()
    }
    fn limit_history(&mut self) {
        let mut charge = self.history_bytes();
        while self.undo.len() + self.redo.len() > crate::MAX_HISTORY_STEPS
            || charge > crate::MAX_HISTORY_BYTES
        {
            let stack = if self.undo.len() > self.redo.len() {
                &mut self.undo
            } else {
                &mut self.redo
            };
            if stack.is_empty() {
                break;
            }
            charge = charge.saturating_sub(stack.remove(0).bytes);
        }
    }
    /// Resolve a committed identity without retaining an index across document edits.
    pub fn object_index(&self, id: ObjectId) -> Option<usize> {
        (id != ObjectId::DRAFT)
            .then(|| self.objects.iter().position(|object| object.id == id))
            .flatten()
    }
    pub fn prepare_image_object(&self, object: &mut Object) {
        if object.id == ObjectId::DRAFT
            && matches!(
                object.kind,
                Kind::Text | Kind::Sequence | Kind::StickerArea | Kind::StickerBrush
            )
        {
            let basis = self.image_orientation.inverse();
            if object.image_basis != basis {
                object.image_basis = basis;
                if object.kind == Kind::Text {
                    let anchor = (object.bounds.left, object.bounds.top);
                    let next = object.image_point(anchor);
                    object.move_by(anchor.0 - next.0, anchor.1 - next.1);
                }
            }
        }
    }
    pub fn add(&mut self, object: Object) -> bool {
        self.insert(object, true)
    }
    /// A throwaway recording snapshot needs normal document identities,
    /// but no duplicate copy of every committed mark as an undo checkpoint.
    pub(crate) fn add_recording_draft(&mut self, object: Object) -> bool {
        self.insert(object, false)
    }
    fn insert(&mut self, mut object: Object, checkpoint: bool) -> bool {
        if self.objects.len() >= crate::MAX_OBJECTS
            || object.points.len() > crate::MAX_POINTS
            || self.image_snapshot_bytes().saturating_add(
                (object.points.capacity() * std::mem::size_of::<(f32, f32)>()) as u64,
            ) > crate::MAX_DOCUMENT_BYTES
        {
            return false;
        }
        self.prepare_image_object(&mut object);
        self.finish_rectangle_erase();
        if object.kind == Kind::Sequence && self.next_sequence == i32::MAX {
            return false;
        }
        if !matches!(
            object.kind,
            Kind::Pencil
                | Kind::HighlightLine
                | Kind::Arrow
                | Kind::Polyline
                | Kind::MosaicBrush
                | Kind::StickerBrush
        ) && (object.bounds.width() < 2. || object.bounds.height() < 2.)
        {
            return false;
        }
        // Creation can be part of a placement drag; its snapshot is committed on release.
        if checkpoint && self.drag_before.is_none() {
            self.commit_snapshot(self.snapshot());
        }
        if object.kind == Kind::Sequence {
            self.next_sequence = self.next_sequence.max(1) + 1;
        }
        self.next_object_id = self
            .next_object_id
            .checked_add(1)
            .expect("annotation identity exhausted");
        object.id = ObjectId(self.next_object_id);
        if let Extra::Mosaic(mosaic) = &mut object.extra {
            mosaic.id = object.id.value();
        }
        if object.kind.is_spotlight() {
            self.spotlight_erased.clear();
        }
        object.erased.clear();
        self.objects.push(object);
        self.selected = self
            .can_edit(self.objects.last().unwrap())
            .then_some(self.objects.len() - 1);
        true
    }
    pub fn begin_drag(&mut self) {
        if self.drag_before.is_none() {
            self.erase_drag_before = self.rectangle_erase_geometry();
            self.drag_before = Some(self.snapshot());
        }
    }
    pub fn finish_drag(&mut self) {
        self.finish_drag_with_creation(None);
    }

    pub fn finish_arrow_width_drag(&mut self, arrow: ObjectId) {
        self.finish_drag_with_creation(Some(arrow));
    }

    fn finish_drag_with_creation(&mut self, arrow: Option<ObjectId>) {
        if !self.complete_rectangle_erase() {
            return;
        }
        if let Some(mut before) = self.drag_before.take() {
            let after = self.snapshot();
            if !before.same_content(&after)
                && !(self.redo.is_empty()
                    && arrow.is_some_and(|id| {
                        self.undo.last().is_some_and(|previous| {
                            before.follows_arrow_creation(&after, previous, id)
                        })
                    }))
            {
                self.commit_snapshot(before);
            }
        }
        self.erase_drag_before = None;
    }
    /// Restore the baseline of a rectangular erase preview without ending its transaction.
    pub fn reset_drag_preview(&mut self) {
        if let Some(before) = self.drag_before.clone() {
            self.restore_snapshot(before);
        }
    }
    pub fn cancel_drag(&mut self) {
        if let Some(before) = self.drag_before.take() {
            self.restore_snapshot(before);
            if let (Some(edit), Some(geometry)) =
                (&mut self.rectangle_erase, self.erase_drag_before.take())
            {
                edit.geometry = geometry;
            } else {
                self.finish_rectangle_erase();
            }
        }
    }
    fn restore_snapshot(&mut self, before: Snapshot) {
        // Identity allocation belongs to the session lifetime, not undo history.
        self.image_scale = before.image_scale;
        self.image_color = before.image_color;
        self.image_orientation = before.image_orientation;
        self.image_crop = before.image_crop;
        self.objects = before.objects;
        self.next_sequence = before.next_sequence;
        self.selected = before.selected;
        self.selected = self.editable_selected();
        self.spotlight_opacity = before.opacity;
        self.watermark = before.watermark;
        self.watermark_erased = before.watermark_erased;
        self.spotlight_erased = before.spotlight_erased;
    }
    /// Replace geometry already normalized against the gesture's press snapshot.
    /// Its coverage is authoritative, independent of the preceding preview frame.
    pub fn replace_selected_geometry(&mut self, object: Object) {
        let Some(index) = self.editable_selected() else {
            return;
        };
        if self.objects[index].id != object.id || self.objects[index].kind != object.kind {
            return;
        }
        self.update_selected_with_coverage(|current| *current = object, true);
    }
    pub fn update_selected(&mut self, change: impl FnOnce(&mut Object)) {
        self.update_selected_with_coverage(change, false);
    }

    /// A keyboard adjustment changes only the current annotation. Previously
    /// recorded undo and redo states remain reachable.
    pub fn nudge_selected(&mut self, dx: i32, dy: i32) -> bool {
        if (dx == 0 && dy == 0) || self.drag_before.is_some() {
            return false;
        }
        let Some(index) = self.editable_selected() else {
            return false;
        };
        let object = &mut self.objects[index];
        object.move_by(dx as f32, dy as f32);
        if object.kind.is_spotlight() {
            self.spotlight_erased.clear();
        }
        true
    }

    fn update_selected_with_coverage(&mut self, change: impl FnOnce(&mut Object), preserve: bool) {
        let Some(index) = self.editable_selected() else {
            return;
        };
        // Continuous edits already own a snapshot. Avoid cloning the complete
        // document on every slider tick or pointer update inside that transaction.
        let before = self.drag_before.is_none().then(|| self.snapshot());
        let id = self.objects[index].id;
        let old = ((!preserve && !self.objects[index].erased.is_empty())
            || self.objects[index].kind.is_spotlight())
        .then(|| self.objects[index].clone());
        change(&mut self.objects[index]);
        if let Some(old) = old
            && self.objects[index] != old
        {
            if self.objects[index].kind.is_spotlight() {
                self.spotlight_erased.clear();
            }
            if !preserve && self.objects[index].erased == old.erased {
                self.objects[index].erased.clear();
            }
        }
        self.objects[index].id = id;
        if let Extra::Mosaic(mosaic) = &mut self.objects[index].extra {
            mosaic.id = id.value();
        }
        if let Some(before) = before
            && !before.same_content(&self.snapshot())
        {
            self.commit_snapshot(before);
        }
    }
    pub fn delete_selected(&mut self) {
        if let Some(index) = self.editable_selected() {
            if self.drag_before.is_none() {
                self.commit_snapshot(self.snapshot());
            }
            self.selected = None;
            if self.objects[index].kind.is_spotlight() {
                self.spotlight_erased.clear();
            }
            self.objects.remove(index);
        }
    }
    pub fn undo(&mut self) -> bool {
        let Some(before) = self.undo.pop() else {
            return false;
        };
        self.finish_rectangle_erase();
        self.redo.push(self.snapshot());
        self.limit_history();
        self.drag_before = None;
        self.restore_snapshot(before);
        true
    }
    /// Restore one committed edit without allocating new object identities.
    pub fn redo(&mut self) -> bool {
        if self.drag_before.is_some() {
            return false;
        }
        let Some(after) = self.redo.pop() else {
            return false;
        };
        self.finish_rectangle_erase();
        self.undo.push(self.snapshot());
        self.limit_history();
        self.restore_snapshot(after);
        true
    }
    /// Undoable document clear, distinct from session teardown.
    pub fn clear_all(&mut self) -> bool {
        self.finish_rectangle_erase();
        if !self.has_content() {
            return false;
        }
        if self.drag_before.is_none() {
            self.commit_snapshot(self.snapshot());
        }
        self.remove_annotations();
        true
    }

    /// Start annotation history over while retaining the current image and selection mask.
    pub fn reset_annotations(&mut self) -> bool {
        let changed =
            self.has_content() || self.can_undo() || self.can_redo() || self.next_sequence != 1;
        self.drag_before = None;
        self.rectangle_erase = None;
        self.erase_drag_before = None;
        self.undo.clear();
        self.redo.clear();
        self.remove_annotations();
        changed
    }

    fn remove_annotations(&mut self) {
        self.objects.clear();
        self.watermark = None;
        self.selected = None;
        self.next_sequence = 1;
        self.watermark_erased.clear();
        self.spotlight_erased.clear();
    }
    pub fn has_content(&self) -> bool {
        !self.objects.is_empty() || self.watermark.is_some()
    }
    /// Apply only targets with visible coverage, as resolved by the shared raster adapter.
    pub fn erase(
        &mut self,
        region: super::annotation_erase::EraseRegion,
        targets: &[super::annotation_erase::EraseTarget],
    ) {
        use super::annotation_erase::{ErasePart, EraseTarget, ErasedCoverage};
        let extra = match &region {
            super::annotation_erase::EraseRegion::Brush { points, .. } => points
                .len()
                .saturating_mul(std::mem::size_of::<(f32, f32)>()),
            _ => 0,
        };
        let increment = targets
            .len()
            .saturating_mul(3)
            .saturating_mul(std::mem::size_of::<ErasedCoverage>().saturating_add(extra));
        if self.image_snapshot_bytes().saturating_add(increment as u64) > crate::MAX_DOCUMENT_BYTES
        {
            return;
        }
        let cut = ErasedCoverage::new(region);
        let targets: Vec<_> = targets
            .iter()
            .copied()
            .filter(|target| {
                let cuts = match *target {
                    EraseTarget::Object(id) => {
                        let Some(i) = self.object_index(id) else {
                            return false;
                        };
                        &self.objects[i].erased
                    }
                    EraseTarget::Watermark => &self.watermark_erased,
                    EraseTarget::Spotlight => &self.spotlight_erased,
                };
                if let EraseTarget::Object(id) = *target
                    && self.objects[self.object_index(id).unwrap()].kind == Kind::Magnifier
                {
                    return [
                        ErasePart::MagnifierOutput,
                        ErasePart::MagnifierSource,
                        ErasePart::MagnifierConnector,
                    ]
                    .into_iter()
                    .any(|part| {
                        let mut candidate = cut.clone();
                        candidate.part = part;
                        !cuts.contains(&candidate)
                    });
                }
                !cuts.contains(&cut)
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        if self.drag_before.is_none() {
            self.commit_snapshot(self.snapshot());
        }
        for target in targets {
            if let EraseTarget::Object(id) = target {
                let i = self.object_index(id).unwrap();
                if self.objects[i].kind == Kind::Magnifier {
                    for part in [
                        ErasePart::MagnifierOutput,
                        ErasePart::MagnifierSource,
                        ErasePart::MagnifierConnector,
                    ] {
                        let mut component = cut.clone();
                        component.part = part;
                        if !self.objects[i].erased.contains(&component) {
                            self.objects[i].erased.push(component);
                        }
                    }
                    continue;
                }
            }
            let cuts = match target {
                EraseTarget::Object(id) => {
                    let i = self.object_index(id).unwrap();
                    &mut self.objects[i].erased
                }
                EraseTarget::Watermark => &mut self.watermark_erased,
                EraseTarget::Spotlight => &mut self.spotlight_erased,
            };
            if !cuts.contains(&cut) {
                cuts.push(cut.clone());
            }
        }
    }

    pub fn clear(&mut self) {
        let next_object_id = self.next_object_id;
        let edit_scope = self.edit_scope;
        *self = Self::new();
        self.next_object_id = next_object_id;
        self.edit_scope = edit_scope;
    }
    /// Reject provisional masks whose first capture failed, including their edits
    /// in history. Later operations on unrelated objects keep their original order.
    pub fn discard_mosaics(&mut self, ids: &[u64]) {
        fn remove(snapshot: &mut Snapshot, ids: &[u64]) {
            let selected = snapshot.selected;
            let mut next_selected = None;
            let mut index = 0;
            let mut kept = 0;
            snapshot.objects.retain(|object| {
                let keep = !matches!(&object.extra, Extra::Mosaic(m) if ids.contains(&m.id));
                if keep && selected == Some(index) {
                    next_selected = Some(kept);
                }
                if keep {
                    kept += 1;
                }
                index += 1;
                keep
            });
            snapshot.selected = next_selected;
        }
        fn same_document(a: &Snapshot, b: &Snapshot) -> bool {
            a.objects == b.objects
                && a.next_sequence == b.next_sequence
                && a.opacity == b.opacity
                && a.watermark == b.watermark
                && a.watermark_erased == b.watermark_erased
                && a.spotlight_erased == b.spotlight_erased
        }
        if ids.is_empty() {
            return;
        }
        let selected_removed = self
            .selected
            .and_then(|i| self.objects.get(i))
            .is_some_and(|o| matches!(&o.extra, Extra::Mosaic(m) if ids.contains(&m.id)));
        let previous_selection = selected_removed
            .then(|| {
                self.undo.iter().rev().find_map(|before| {
                    before
                        .selected
                        .and_then(|i| before.objects.get(i))
                        .filter(|o| !matches!(&o.extra, Extra::Mosaic(m) if ids.contains(&m.id)))
                        .cloned()
                })
            })
            .flatten();
        let mut current = self.snapshot();
        remove(&mut current, ids);
        for before in &mut self.undo {
            remove(before, ids);
        }
        for after in &mut self.redo {
            remove(after, ids);
        }
        // Redo is traversed from the end, so compare each remaining destination
        // with the preceding state in traversal order after failed masks vanish.
        let mut previous = &current;
        let mut redo = Vec::new();
        for after in self.redo.iter().rev() {
            if !after.same_content(previous) {
                redo.push(after.clone());
                previous = after;
            }
        }
        redo.reverse();
        self.redo = redo;
        if let Some(before) = &mut self.drag_before {
            remove(before, ids);
        }
        let old = std::mem::take(&mut self.undo);
        self.undo = old
            .iter()
            .enumerate()
            .filter_map(|(i, before)| {
                let after = old
                    .get(i + 1)
                    .unwrap_or(self.drag_before.as_ref().unwrap_or(&current));
                (!same_document(before, after)).then(|| before.clone())
            })
            .collect();
        self.objects = current.objects;
        self.selected = current.selected.or_else(|| {
            previous_selection
                .and_then(|previous| self.objects.iter().position(|object| object == &previous))
        });
        self.selected = self.editable_selected();
    }
    pub fn hit(&self, point: (f32, f32), scale: f32) -> Option<Hit> {
        if let Some(index) = self.editable_selected() {
            for (handle, (x, y)) in self.objects[index].edit_handles(scale).iter().enumerate() {
                let tolerance = if (self.objects[index].kind == Kind::Arrow && handle == 2)
                    || (self.objects[index].kind == Kind::Text && (handle < 4 || handle == 5))
                    || (self.objects[index].kind == Kind::Sequence && (handle < 5 || handle == 6))
                {
                    9. * scale
                } else {
                    6. * scale
                };
                if (point.0 - x).abs() <= tolerance && (point.1 - y).abs() <= tolerance {
                    return Some(Hit::Handle(handle));
                }
            }
        }
        self.objects
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, object)| {
                if !self.can_edit(object)
                    || (object.kind != Kind::Magnifier
                        && object.erased.iter().any(|cut| cut.contains(point)))
                {
                    return None;
                }
                let local = object.local_point(point);
                if let Extra::Sequence(s) = &object.extra {
                    let point = local;
                    return (inside(object.bounds, point, 6. * scale)
                        || (!s.caption.content.is_empty()
                            && inside(s.caption_bounds, point, 6. * scale))
                        || object
                            .text_link_arrow()
                            .is_some_and(|a| a.hit_path(point, scale)))
                    .then_some(Hit::Object(index));
                }
                if !object.is_editable() {
                    return None;
                }
                if let Extra::Text(text) = &object.extra {
                    if object
                        .text_link_arrow()
                        .is_some_and(|arrow| arrow.hit_path(local, scale))
                    {
                        return Some(Hit::Object(index));
                    }
                    let local = unrotate_text_point(local, object.bounds, text.rotation);
                    return inside(object.bounds, local, 6. * scale).then_some(Hit::Object(index));
                }
                if matches!(
                    object.kind,
                    Kind::Pencil
                        | Kind::HighlightLine
                        | Kind::Arrow
                        | Kind::Polyline
                        | Kind::MosaicBrush
                        | Kind::StickerBrush
                ) {
                    return object.hit_path(point, scale).then_some(Hit::Object(index));
                }
                if let Extra::Magnifier { output, .. } = object.extra {
                    use super::annotation_erase::ErasePart;
                    let visible = |part| {
                        !object
                            .erased
                            .iter()
                            .any(|cut| cut.applies_to(part) && cut.contains(point))
                    };
                    return ((inside(output, point, 6. * scale)
                        && visible(ErasePart::MagnifierOutput))
                        || (inside(object.bounds, point, 6. * scale)
                            && visible(ErasePart::MagnifierSource)))
                    .then_some(Hit::Object(index));
                }
                let b = object.bounds;
                if point.0 < b.left - 6. * scale
                    || point.0 > b.right + 6. * scale
                    || point.1 < b.top - 6. * scale
                    || point.1 > b.bottom + 6. * scale
                {
                    return None;
                }
                if object.style.fill
                    || object.kind.is_spotlight()
                    || object.kind == Kind::HighlightRectangle
                    || matches!(object.kind, Kind::MosaicArea | Kind::StickerArea)
                {
                    return Some(Hit::Object(index));
                }
                let x = ((point.0 - b.left) / b.width().max(1.) * 2. - 1.).abs();
                let y = ((point.1 - b.top) / b.height().max(1.) * 2. - 1.).abs();
                let edge = if matches!(object.kind, Kind::Ellipse) {
                    (x * x + y * y).sqrt()
                } else {
                    x.max(y)
                };
                let tolerance = (object.style.width * scale / 2. + 6. * scale)
                    / (b.width().min(b.height()) / 2.).max(1.);
                (edge >= 1. - tolerance && edge <= 1. + tolerance).then_some(Hit::Object(index))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restored_image_keeps_content_and_identity_but_starts_a_fresh_history() {
        let mut source = Session::new();
        source.add(text_object());
        source.add(text_object());
        source.undo();
        let image = Rect {
            left: -200,
            top: -100,
            right: 300,
            bottom: 600,
        };
        let crop = Rect {
            left: -150,
            top: 0,
            right: 200,
            bottom: 400,
        };
        source.image_source = Some(image);
        source.displays = vec![image];
        assert!(source.set_image_crop(crop, image));
        source.begin_drag();
        let mut restored = source.restored_image();
        assert_eq!(restored.objects, source.objects);
        assert_eq!(restored.image_crop, Some(crop));
        assert_eq!(restored.image_source, Some(image));
        assert_eq!(restored.displays, source.displays);
        assert_eq!(restored.selected, None);
        assert!(!restored.can_undo());
        assert!(!restored.can_redo());
        assert!(restored.drag_before.is_none());
        restored.add(text_object());
        assert!(restored.objects.last().unwrap().id.0 > source.next_object_id);
        assert!(restored.undo());
        assert_eq!(restored.objects, source.objects);
        assert_eq!(restored.image_crop, Some(crop));
        assert!(source.can_undo());
    }
    #[test]
    fn frozen_visible_drafts_receive_identity_and_preserve_independent_undo() {
        let mut source = Session::new();
        source.add(text_object());
        let original = source.objects[0].bounds;
        let mut visible = source.clone();
        visible.objects[0].move_by(40., 20.);
        visible.objects.push(text_object());
        let mut pin = source.freeze_visible(&visible);
        assert_eq!(source.objects.len(), 1);
        assert_eq!(source.objects[0].bounds, original);
        assert_eq!(pin.objects.len(), 2);
        let draft = pin.objects[1].id;
        assert_ne!(draft, ObjectId::DRAFT);
        assert_eq!(pin.object_index(draft), Some(1));
        assert!(pin.undo());
        assert_eq!(pin.objects.len(), 1);
        assert_eq!(pin.objects[0].bounds, visible.objects[0].bounds);
        assert!(pin.undo());
        assert_eq!(pin.objects[0].bounds, original);
        assert!(pin.undo());
        assert!(pin.objects.is_empty());
        assert_eq!(source.objects.len(), 1);
    }

    #[test]
    fn object_identity_survives_edits_and_undo_but_is_never_reused() {
        let mut session = Session::new();
        let draft = text_object();
        assert_eq!(draft.id, ObjectId::DRAFT);
        assert!(session.add(draft.clone()));
        let first = session.objects[0].id;
        session.update_selected(|object| *object = draft.clone());
        assert_eq!(session.objects[0].id, first);
        assert_eq!(session.object_index(first), Some(0));
        assert_eq!(session.object_index(ObjectId::DRAFT), None);
        session.begin_drag();
        assert!(session.add(draft.clone()));
        let cancelled = session.objects[1].id;
        session.cancel_drag();
        assert_eq!(session.object_index(cancelled), None);
        assert_eq!(session.object_index(first), Some(0));
        assert!(session.add(draft.clone()));
        let second = session.objects[1].id;
        assert!(second.value() > cancelled.value());
        session.selected = Some(0);
        session.delete_selected();
        assert_eq!(session.object_index(second), Some(0));
        assert_eq!(session.object_index(first), None);
        assert!(session.undo());
        assert_eq!(session.object_index(first), Some(0));
        assert_eq!(session.object_index(second), Some(1));
        session.clear();
        assert!(session.add(draft));
        assert!(session.objects[0].id.value() > second.value());
    }

    #[test]
    fn cloned_committed_objects_get_distinct_identity_on_insertion() {
        let mut session = Session::new();
        assert!(session.add(text_object()));
        let committed = session.objects[0].clone();
        assert!(session.add(committed.clone()));
        assert_ne!(session.objects[1].id, committed.id);
        assert_eq!(session.object_index(committed.id), Some(0));
        session.update_selected(|object| object.bounds = committed.bounds.moved(10., 0.));
        let edited = session.objects[1].id;
        assert!(session.undo());
        assert_eq!(session.objects[1].id, edited);
        assert!(session.undo());
        assert_eq!(session.object_index(edited), None);
        assert_eq!(session.object_index(committed.id), Some(0));
    }

    #[test]
    fn continuous_edits_share_the_original_transaction_including_deletion() {
        let mut session = Session::new();
        session.add(text_object());
        let original = session.objects[0].clone();
        session.begin_drag();
        session.update_selected(|object| object.style.width = 10.);
        session.begin_drag();
        session.update_selected(|object| object.style.width = 20.);
        session.cancel_drag();
        assert_eq!(session.objects[0], original);
        session.begin_drag();
        session.update_selected(|object| object.style.width = 30.);
        session.delete_selected();
        session.finish_drag();
        assert!(session.objects.is_empty());
        assert!(session.undo());
        assert_eq!(session.objects, vec![original]);
        assert!(session.undo());
        assert!(session.objects.is_empty());
        assert!(!session.can_undo());
    }
    #[test]
    fn edit_scope_matrix_keeps_families_distinct_and_freehand_locked() {
        let families = [
            (EditScope::Geometry, vec![Kind::Rectangle, Kind::Ellipse]),
            (
                EditScope::Spotlight,
                vec![Kind::SpotlightRectangle, Kind::SpotlightEllipse],
            ),
            (
                EditScope::Highlight,
                vec![Kind::HighlightLine, Kind::HighlightRectangle],
            ),
            (EditScope::Arrow, vec![Kind::Arrow]),
            (EditScope::Polyline, vec![Kind::Polyline]),
            (EditScope::Magnifier, vec![Kind::Magnifier]),
            (EditScope::Text, vec![Kind::Text]),
            (EditScope::Sequence, vec![Kind::Sequence]),
            (EditScope::Mosaic, vec![Kind::MosaicArea]),
            (EditScope::Sticker, vec![Kind::StickerArea]),
        ];
        for (scope, kinds) in &families {
            for (other_scope, other_kinds) in &families {
                for &kind in other_kinds {
                    assert_eq!(scope.allows(kind), scope == other_scope);
                    assert_eq!(kind.edit_scope(), *other_scope);
                    assert!(EditScope::All.allows(kind));
                    assert!(!EditScope::None.allows(kind));
                }
            }
            for kind in [Kind::Pencil, Kind::MosaicBrush, Kind::StickerBrush] {
                assert!(!scope.allows(kind));
                assert!(!kind.is_editable());
            }
            for &kind in kinds {
                let mut session = Session::new();
                let mut object = text_object();
                object.kind = kind;
                session.add(object);
                session.set_edit_scope(*scope);
                session.update_selected(|o| o.style.width = 12.);
                assert_eq!(session.objects[0].style.width, 12.);
                let before = session.objects[0].clone();
                session.set_edit_scope(EditScope::None);
                assert_eq!(session.selected, None);
                session.selected = Some(0); // Reject stale callers, not just UI deselection.
                session.update_selected(|o| o.move_by(100., 100.));
                session.delete_selected();
                assert_eq!(session.objects, vec![before]);
            }
        }
        for kind in [Kind::Pencil, Kind::MosaicBrush, Kind::StickerBrush] {
            assert!(!EditScope::All.allows(kind));
            assert!(!EditScope::None.allows(kind));
        }
    }

    #[test]
    fn completed_freehand_rejects_stale_edits_and_remains_erasable() {
        use crate::annotation_erase::{EraseRegion, EraseTarget};
        for scale in [1., 1.25] {
            for kind in [Kind::Pencil, Kind::MosaicBrush, Kind::StickerBrush] {
                let mut session = Session::new();
                let mut base = text_object();
                base.kind = Kind::Rectangle;
                base.extra = Extra::None;
                base.style.fill = true;
                session.add(base);
                let mut mark = text_object();
                mark.kind = kind;
                mark.extra = Extra::None;
                mark.points = vec![(-90., 40.), (10., 40.)];
                session.add(mark);
                assert_eq!(session.selected, None);
                let mark = session.objects[1].clone();
                assert!(mark.edit_handles(scale).is_empty());
                session.set_edit_scope(EditScope::All);
                assert_eq!(session.hit((-40., 40.), scale), Some(Hit::Object(0)));
                session.set_edit_scope(kind.edit_scope());
                session.selected = Some(1); // Simulate an outdated UI target.
                assert_eq!(session.hit((-100., 20.), scale), None);
                session.begin_drag();
                session.update_selected(|o| {
                    o.move_by(20., 30.);
                    o.resize_to(Bounds::from_corners((0., 0.), (200., 200.)));
                    o.style.width = 50.;
                });
                session.finish_drag();
                session.delete_selected();
                assert_eq!(session.objects[1], mark);
                session.begin_drag();
                session.erase(
                    EraseRegion::Rectangle(Bounds::from_corners((-60., 30.), (-20., 50.))),
                    &[EraseTarget::Object(mark.id)],
                );
                session.finish_drag();
                assert!(!session.objects[1].erased.is_empty());
                assert!(session.undo());
                assert_eq!(session.objects[1], mark);
                assert_eq!(session.selected, None);
                assert!(session.clear_all());
                assert!(session.undo());
                assert_eq!(session.objects[1], mark);
                assert_eq!(session.selected, None);
                assert!(session.undo());
                assert_eq!(session.objects.len(), 1, "rejected edits add no undo entry");
            }
        }
    }

    #[test]
    fn filtered_hit_skips_foreign_overlays_and_scope_survives_undo_and_clear() {
        for scale in [1., 1.25] {
            let mut session = Session::new();
            let mut rectangle = text_object();
            rectangle.kind = Kind::Rectangle;
            rectangle.extra = Extra::None;
            rectangle.style.fill = true;
            session.add(rectangle.clone());
            let mut overlay = rectangle;
            overlay.kind = Kind::HighlightRectangle;
            session.add(overlay);
            session.set_edit_scope(EditScope::Geometry);
            assert_eq!(session.selected, None);
            assert_eq!(session.hit((-40., 40.), scale), Some(Hit::Object(0)));
            session.selected = Some(0);
            assert!(matches!(
                session.hit((-100., 20.), scale),
                Some(Hit::Handle(_))
            ));
            session.set_edit_scope(EditScope::Magnifier);
            assert_eq!(session.hit((-100., 20.), scale), None);
            assert!(session.undo());
            assert_eq!(session.selected, None);
            assert_eq!(session.hit((-40., 40.), scale), None);
            session.clear();
            session.add(text_object());
            assert_eq!(session.selected, None);
            session.set_edit_scope(EditScope::Text);
            assert_eq!(session.hit((-40., 40.), scale), Some(Hit::Object(0)));
            assert_eq!(session.selected, None, "switching back does not reselect");
        }
    }

    fn text_object() -> Object {
        Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            bounds: Bounds::from_corners((-100., 20.), (20., 70.)),
            kind: Kind::Text,
            style: Style::default(),
            points: Vec::new(),
            extra: Extra::Text(TextAnnotation {
                content: "文字".into(),
                font_family: "Segoe UI".into(),
                font_size: 20.,
                bold: false,
                italic: false,
                outline: None,
                background: None,
                rotation: 0.,
                layout_scale: 1.,
                linked_arrow_control: None,
                linked_arrow: None,
            }),
        }
    }

    #[test]
    fn new_image_text_and_reflow_preserve_clicked_glyph_anchor_without_double_preparing() {
        for orientation in super::super::image_transform::Orientation::ALL {
            let mut session = Session::new();
            session.image_orientation = orientation;
            let mut object = text_object();
            object.bounds = Bounds::from_corners((145., 500.), (345., 530.));
            let anchor = (object.bounds.left, object.bounds.top);
            session.prepare_image_object(&mut object);
            assert_eq!(
                object.image_point((object.bounds.left, object.bounds.top)),
                anchor
            );
            let prepared = object.clone();
            session.prepare_image_object(&mut object);
            assert_eq!(object, prepared);
            let next = Bounds::from_corners(
                (object.bounds.left, object.bounds.top),
                (object.bounds.right + 120., object.bounds.bottom + 30.),
            );
            object.set_text_layout(next);
            assert_eq!(
                object.image_point((object.bounds.left, object.bounds.top)),
                anchor
            );
        }
    }
    #[test]
    fn oriented_text_arrow_hit_and_sticker_geometry_use_distinct_local_frames() {
        for orientation in super::super::image_transform::Orientation::ALL {
            let mut session = Session::new();
            session.image_source = Some(Rect {
                left: -500,
                top: -500,
                right: 500,
                bottom: 500,
            });
            session.image_orientation = orientation;
            let mut object = text_object();
            if let Extra::Text(text) = &mut object.extra {
                text.linked_arrow = Some((180., 210.));
            }
            session.add(object);
            session.set_edit_scope(EditScope::Text);
            session.selected = None;
            let object = &session.objects[0];
            let tip = object.image_point((180., 210.));
            assert_eq!(
                session.hit(tip, 1.),
                Some(Hit::Object(0)),
                "{orientation:?}"
            );
            let mut sticker = object.clone();
            sticker.kind = Kind::StickerBrush;
            sticker.points = vec![(-90., 30.), (10., 60.)];
            let p = (-80., 40.);
            assert_eq!(sticker.image_point(p), p);
            assert_eq!(sticker.local_point(p), p);
        }
    }
    #[test]
    fn short_text_body_is_not_covered_by_corner_controls() {
        let mut session = Session::new();
        let mut object = text_object();
        object.bounds = Bounds::from_corners((100., 100.), (129., 130.));
        session.add(object);
        for scale in [1., 1.25] {
            assert_eq!(session.hit((114., 115.), scale), Some(Hit::Object(0)));
            let handles = session.objects[0].edit_handles(scale);
            for (index, handle) in handles.into_iter().enumerate() {
                assert_eq!(session.hit(handle, scale), Some(Hit::Handle(index)));
            }
        }
    }

    #[test]
    fn text_scaling_has_no_fixed_upper_limit_and_keeps_its_anchor() {
        for scale in [1., 1.25] {
            for rotation in [0., 0.6] {
                let mut object = text_object();
                if let Extra::Text(text) = &mut object.extra {
                    text.rotation = rotation;
                }
                let original = object.clone();
                let b = object.bounds;
                let anchor = rotate_text_point((b.left, b.top), b, rotation);
                let target = rotate_text_point(
                    (
                        b.left + b.width() * 100. + 9. * scale,
                        b.top + b.height() * 100. + 9. * scale,
                    ),
                    b,
                    rotation,
                );
                object.edit_handle(3, target, scale);
                let Extra::Text(text) = &object.extra else {
                    unreachable!()
                };
                assert!(text.font_size > 1000.);
                assert!((text.layout_scale - 100.).abs() < 0.001);
                let now = rotate_text_point(
                    (object.bounds.left, object.bounds.top),
                    object.bounds,
                    rotation,
                );
                assert!(distance(anchor, now) < 0.01);
                let snapshot = object.clone();
                object.edit_handle(3, (f32::INFINITY, 0.), scale);
                assert_eq!(object, snapshot);
                let b = object.bounds;
                let target = rotate_text_point(
                    (
                        b.left + original.bounds.width() + 9. * scale,
                        b.top + original.bounds.height() + 9. * scale,
                    ),
                    b,
                    rotation,
                );
                object.edit_handle(3, target, scale);
                assert!((object.bounds.width() - original.bounds.width()).abs() < 0.01);
            }
        }
    }

    #[test]
    fn text_arrow_toggle_bend_endpoint_and_undo_share_arrow_geometry() {
        let mut session = Session::new();
        session.add(text_object());
        let before = session.objects[0].clone();
        session.update_selected(|object| object.toggle_text_arrow(1.25));
        let handles = session.objects[0].edit_handles(1.25);
        assert_eq!(handles.len(), 6);
        let target = (handles[5].0, handles[5].1 - 60.);
        session.begin_drag();
        session.objects[0].edit_handle(5, target, 1.25);
        session.finish_drag();
        assert!(distance(session.objects[0].edit_handles(1.25)[5], target) < 0.001);
        assert_eq!(session.hit(target, 1.25), Some(Hit::Handle(5)));
        let arrow = session.objects[0].text_link_arrow().unwrap();
        assert!(arrow.hit_path(target, 1.25));
        let mut centered_tip = session.objects[0].clone();
        centered_tip.edit_handle(4, centered_tip.bounds.center(), 1.25);
        assert_ne!(
            centered_tip.text_arrow_anchor().unwrap(),
            centered_tip.bounds.center()
        );
        let straight = (
            (arrow.points[0].0 + arrow.points[1].0) / 2.,
            (arrow.points[0].1 + arrow.points[1].1) / 2.,
        );
        session.objects[0].edit_handle(5, straight, 1.25);
        assert_eq!(
            session.objects[0].text_link_arrow().unwrap().points.len(),
            2
        );
        session.update_selected(|object| object.toggle_text_arrow(1.25));
        assert_eq!(session.objects[0].edit_handles(1.25).len(), 4);
        assert!(session.undo());
        assert!(session.objects[0].text_link_arrow().is_some());
        assert!(session.undo());
        assert!(session.undo());
        assert_eq!(session.objects[0], before);
    }

    #[test]
    fn rotated_text_handles_hit_resize_and_undo() {
        let mut session = Session::new();
        assert!(session.add(text_object()));
        let before = session.objects[0].clone();
        session.begin_drag();
        session.objects[0].edit_handle(0, (-100., 70.), 1.);
        let handles = session.objects[0].edit_handles(1.);
        let body = rotate_text_point(
            (-40., 45.),
            session.objects[0].bounds,
            match &session.objects[0].extra {
                Extra::Text(text) => text.rotation,
                _ => unreachable!(),
            },
        );
        assert_eq!(session.hit(body, 1.), Some(Hit::Object(0)));
        assert_eq!(session.hit(handles[0], 1.), Some(Hit::Handle(0)));
        let anchor = handles[0];
        session.objects[0].edit_handle(3, (handles[3].0 + 50., handles[3].1 + 50.), 1.);
        let resized = session.objects[0].edit_handles(1.);
        assert!((resized[0].0 - anchor.0).abs() < 0.01);
        assert!((resized[0].1 - anchor.1).abs() < 0.01);
        session.objects[0].toggle_text_arrow(1.);
        assert!(session.objects[0].text_arrow_anchor().is_some());
        session.finish_drag();
        assert!(session.undo());
        assert_eq!(session.objects[0], before);
    }

    #[test]
    fn watermark_is_single_undoable_session_state() {
        let mut session = Session::new();
        let watermark = Watermark {
            template: "test".into(),
            content: "test".into(),
            font_family: "Segoe UI".into(),
            font_size: 24.,
            opacity: 50,
            color: [255, 0, 0],
            position: WatermarkPosition::Tile,
        };
        session.set_watermark(Some(watermark.clone()));
        session.begin_drag();
        let mut next = watermark.clone();
        next.opacity = 60;
        session.set_watermark(Some(next));
        session.finish_drag();
        assert!(session.undo());
        assert_eq!(session.watermark, Some(watermark));
        assert!(session.undo());
        assert_eq!(session.watermark, None);
    }
    fn brush(kind: Kind, points: Vec<(f32, f32)>) -> Object {
        let mut o = Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            kind,
            points,
            style: Style {
                width: 12.,
                ..Style::default()
            },
            bounds: Bounds::from_corners((0., 0.), (0., 0.)),
            extra: Extra::None,
        };
        o.refresh_bounds();
        o
    }
    #[test]
    fn keyboard_object_moves_keep_geometry_and_redo_without_an_extra_undo_step() {
        let mut session = Session::new();
        assert!(session.add(brush(Kind::Arrow, vec![(20., 60.), (80., 80.)])));
        let id = session.objects[0].id;
        session.begin_drag();
        assert!(!session.nudge_selected(1, 0));
        session.cancel_drag();
        assert!(session.nudge_selected(1, 0));
        assert!(session.nudge_selected(0, -1));
        assert_eq!(session.objects[0].points, [(21., 59.), (81., 79.)]);
        assert_eq!(session.objects[0].id, id);
        assert!(session.undo());
        assert!(session.objects.is_empty());
        assert!(session.redo());
        assert_eq!(session.objects[0].points, [(21., 59.), (81., 79.)]);
        assert_eq!(session.objects[0].id, id);

        let arrow = session.objects[0].clone();
        assert!(session.add(brush(Kind::Arrow, vec![(20., 80.), (80., 110.)])));
        assert!(session.undo());
        assert!(session.nudge_selected(1, 0));
        assert!(session.redo());
        assert_eq!(session.objects.len(), 2);
        assert_eq!(session.objects[0], arrow);
    }

    #[test]
    fn width_drag_can_share_only_the_current_arrow_creation_checkpoint() {
        let mut session = Session::new();
        assert!(session.add(brush(Kind::Arrow, vec![(20., 60.), (80., 80.)])));
        let arrow = session.objects[0].id;
        session.begin_drag();
        session.update_selected(|object| object.style.width = 16.);
        session.finish_arrow_width_drag(arrow);
        assert!(session.undo());
        assert!(session.objects.is_empty());
        assert!(session.redo());
        assert_eq!(session.objects[0].id, arrow);
        assert_eq!(session.objects[0].style.width, 16.);

        // A separate edit makes the most recent checkpoint different from creation.
        session.update_selected(|object| object.move_by(1., 0.));
        session.begin_drag();
        session.update_selected(|object| object.style.width = 20.);
        session.finish_arrow_width_drag(arrow);
        assert!(session.undo());
        assert_eq!(session.objects[0].points, [(21., 60.), (81., 80.)]);
        assert_eq!(session.objects[0].style.width, 16.);
    }

    #[test]
    fn pencil_sampling_is_preserved_but_completed_strokes_cannot_be_edited() {
        let mut o = brush(Kind::Pencil, vec![(-100., -100.)]);
        o.append_point((-100., -100.), 0.5);
        o.append_point((-50., -100.), 0.5);
        o.append_point((0., -100.), 0.5);
        o.append_point((0., 0.), 0.5);
        assert_eq!(o.points.len(), 3);
        assert!(o.hit_path((-50., -100.), 1.));
        assert!(!o.hit_path((-50., -50.), 1.));
        let mut s = Session::new();
        assert!(s.add(o.clone()));
        o.id = s.objects[0].id;
        assert_eq!(s.selected, None);
        assert!(o.edit_handles(1.).is_empty());
        assert_eq!(s.hit((-50., -100.), 1.), None);
        // Stale selection must not unlock style, deletion, or geometry changes.
        s.selected = Some(0);
        s.begin_drag();
        s.objects[0].move_by(10., 20.);
        s.objects[0].resize_to(Bounds::from_corners((0., 0.), (200., 200.)));
        s.objects[0].edit_handle(7, (300., 300.), 1.);
        s.update_selected(|object| object.style.width = 40.);
        s.delete_selected();
        s.finish_drag();
        assert_eq!(s.objects[0], o);
        assert!(s.add(brush(Kind::Pencil, vec![(20., 20.)])));
        assert_eq!(s.selected, None);
        assert!(s.undo());
        assert_eq!(s.objects, vec![o]);
        assert_eq!(s.selected, None);
        assert!(s.undo());
        assert!(s.objects.is_empty());
        assert!(!s.can_undo());
    }
    #[test]
    fn pencil_does_not_block_editable_objects_beneath_it_at_either_dpi() {
        for dpi in [1., 1.25] {
            let mut s = Session::new();
            s.add(brush(
                Kind::HighlightLine,
                vec![(-100., -100.), (100., -100.)],
            ));
            s.add(brush(Kind::Pencil, vec![(-100., -100.), (100., -100.)]));
            assert_eq!(s.hit((0., -100.), dpi), Some(Hit::Object(0)));
            s.selected = Some(0);
            s.update_selected(|object| object.style.width = 24.);
            assert_eq!(s.objects[0].style.width, 24.);
            assert_eq!(s.objects[1].style.width, 12.);
            s.objects[0].move_by(0., 100.);
            assert_eq!(s.hit((0., -100.), dpi), None);
            s.clear();
            assert!(s.objects.is_empty());
            assert!(!s.can_undo());
        }
    }
    #[test]
    fn highlight_endpoints_rounding_and_cancel() {
        let mut line = brush(Kind::HighlightLine, vec![(0., 0.), (100., 0.)]);
        assert_eq!(line.edit_handles(1.).len(), 2);
        line.edit_handle(0, (-50., 20.), 1.);
        assert_eq!(line.points[0], (-50., 20.));
        let mut s = Session::new();
        assert!(s.add(line.clone()));
        line.id = s.objects[0].id;
        s.begin_drag();
        s.objects[0].edit_handle(1, (200., 100.), 1.);
        s.cancel_drag();
        assert_eq!(s.objects[0], line);
        let mut rect = Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            kind: Kind::HighlightRectangle,
            points: vec![],
            style: Style::default(),
            bounds: Bounds::from_corners((0., 0.), (100., 80.)),
            extra: Extra::None,
        };
        rect.edit_handle(8, (200., 200.), 2.);
        assert_eq!(rect.style.rounding, 20.);
        assert_eq!(rect.edit_handles(2.).len(), 12);
        rect.edit_handle(8, (-50., -50.), 2.);
        assert_eq!(rect.style.rounding, 0.);
    }
    #[test]
    fn drawing_selection_and_undo() {
        let mut s = Session::new();
        let obj = Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            bounds: Bounds::from_corners((120., 80.), (-30., -20.)),
            kind: Kind::Rectangle,
            style: Style::default(),
            points: Vec::new(),
            extra: Extra::None,
        };
        assert!(s.add(obj));
        assert_eq!(s.objects[0].bounds.left, -30.);
        assert_eq!(s.hit((-30., -20.), 1.), Some(Hit::Handle(0)));
        s.begin_drag();
        s.objects[0].bounds = s.objects[0].bounds.moved(20., 10.);
        s.finish_drag();
        assert!(s.undo());
        assert_eq!(s.objects[0].bounds.left, -30.);
        s.delete_selected();
        assert!(s.objects.is_empty());
        assert!(s.undo());
        assert_eq!(s.objects.len(), 1);
    }

    #[test]
    fn continuous_style_adjustment_is_one_undo_step() {
        let mut s = Session::new();
        s.add(Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            bounds: Bounds::from_corners((0., 0.), (100., 100.)),
            kind: Kind::SpotlightRectangle,
            style: Style::default(),
            points: Vec::new(),
            extra: Extra::None,
        });
        s.begin_drag();
        s.set_spotlight_opacity(0.6);
        s.set_spotlight_opacity(0.7);
        s.update_selected(|object| object.style.width = 8.);
        s.finish_drag();
        assert!(s.undo());
        assert_eq!(s.spotlight_opacity, 0.1);
        assert_eq!(s.objects[0].style.width, 4.);
        assert!(s.undo());
        assert!(s.objects.is_empty());
    }

    #[test]
    fn curved_arrow_uses_its_visible_midpoint_for_hit_and_edit() {
        let mut session = Session::new();
        let mut arrow = Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            bounds: Bounds::from_corners((0., 0.), (100., 0.)),
            kind: Kind::Arrow,
            style: Style::default(),
            points: vec![(0., 0.), (100., 0.), (50., 100.)],
            extra: Extra::Arrow {
                curved: true,
                head: true,
                start: Endpoint::None,
                end: Endpoint::FilledArrow,
            },
        };
        arrow.refresh_bounds();
        assert!(session.add(arrow));
        assert_eq!(session.objects[0].edit_handles(1.)[2], (50., 50.));
        assert_eq!(session.hit((50., 50.), 1.), Some(Hit::Handle(2)));
        assert_eq!(session.hit((58., 50.), 1.), Some(Hit::Handle(2)));
        assert_ne!(session.hit((50., 100.), 1.), Some(Hit::Handle(2)));
        session.begin_drag();
        session.objects[0].edit_handle(2, (50., 75.), 1.);
        assert_eq!(session.objects[0].points[2], (50., 150.));
        assert_eq!(session.objects[0].edit_handles(1.)[2], (50., 75.));
        session.finish_drag();
        assert!(session.undo());
        assert_eq!(session.objects[0].points[2], (50., 100.));
    }

    #[test]
    fn straight_arrow_midpoint_bends_and_snaps_back_to_straight() {
        let mut arrow = Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            bounds: Bounds::from_corners((-100., -50.), (0., -50.)),
            kind: Kind::Arrow,
            style: Style::default(),
            points: vec![(-100., -50.), (0., -50.)],
            extra: Extra::Arrow {
                curved: false,
                head: true,
                start: Endpoint::None,
                end: Endpoint::FilledArrow,
            },
        };
        assert_eq!(arrow.edit_handles(1.)[2], (-50., -50.));
        arrow.edit_handle(2, (-50., -10.), 1.);
        assert_eq!(arrow.points[2], (-50., 30.));
        assert_eq!(arrow.edit_handles(1.)[2], (-50., -10.));
        assert!(matches!(arrow.extra, Extra::Arrow { curved: true, .. }));
        arrow.edit_handle(2, (-50., -50.), 1.);
        assert_eq!(arrow.points.len(), 2);
        assert!(matches!(arrow.extra, Extra::Arrow { curved: false, .. }));
    }

    #[test]
    fn smooth_filled_polyline_hits_interior_and_keeps_editable_nodes() {
        let mut shape = Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            bounds: Bounds::from_corners((0., 0.), (0., 0.)),
            kind: Kind::Polyline,
            style: Style {
                fill: true,
                ..Style::default()
            },
            points: vec![(0., 0.), (100., 0.), (50., 100.)],
            extra: Extra::Polyline {
                curved: true,
                head: false,
                start: Endpoint::None,
                end: Endpoint::None,
            },
        };
        shape.refresh_bounds();
        assert!(shape.stroke_points().len() > shape.points.len());
        assert!(shape.hit_path((50., 40.), 1.));
        assert_eq!(shape.edit_handles(1.).len(), 3);
        shape.edit_handle(1, (120., 0.), 1.);
        assert_eq!(shape.points[1], (120., 0.));
    }

    #[test]
    fn magnifier_repeated_erasure_restores_missing_component_coverage_only_once() {
        use super::super::annotation_erase::{ErasePart, EraseRegion, EraseTarget};
        let mut session = Session::new();
        session.add(Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            kind: Kind::Magnifier,
            bounds: Bounds::from_corners((-100., -40.), (-60., 0.)),
            points: vec![],
            style: Style::default(),
            extra: Extra::Magnifier {
                output: Bounds::from_corners((20., -40.), (100., 40.)),
                zoom: 2.,
                ellipse: false,
                connector: MagnifierConnector::Plain,
                erase_annotations: true,
                antialias: true,
                shadow: true,
            },
        });
        let target = EraseTarget::Object(session.objects[0].id);
        let region = EraseRegion::Rectangle(Bounds::from_corners((20., -10.), (40., 10.)));
        session.erase(region.clone(), &[target]);
        assert_eq!(session.objects[0].erased.len(), 3);
        session.objects[0]
            .erased
            .retain(|c| c.part != ErasePart::MagnifierConnector);
        let before = session.objects[0].clone();
        session.erase(region.clone(), &[target]);
        assert_eq!(session.objects[0].erased.len(), 3);
        session.erase(region, &[target]);
        assert_eq!(session.objects[0].erased.len(), 3);
        assert!(session.undo());
        assert_eq!(
            session.objects[0], before,
            "duplicate coverage must not create history"
        );
    }

    #[test]
    fn magnifier_source_and_output_edit_independently_with_undo() {
        let source = Bounds::from_corners((-200., 50.), (-100., 100.));
        let output = Bounds::from_corners((0., 50.), (150., 125.));
        let mut session = Session::new();
        session.add(Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            bounds: source,
            kind: Kind::Magnifier,
            style: Style::default(),
            points: vec![],
            extra: Extra::Magnifier {
                output,
                zoom: 1.5,
                ellipse: false,
                connector: MagnifierConnector::Plain,
                erase_annotations: true,
                antialias: true,
                shadow: false,
            },
        });
        assert_eq!(session.objects[0].edit_handles(1.).len(), 16);
        assert!(matches!(session.hit((40., 80.), 1.), Some(Hit::Object(0))));
        session.begin_drag();
        session.objects[0].move_from((40., 80.), 20., 0.);
        session.finish_drag();
        assert_eq!(session.objects[0].bounds, source);
        assert!(session.undo());
        assert_eq!(
            session.objects[0].extra,
            Extra::Magnifier {
                output,
                zoom: 1.5,
                ellipse: false,
                connector: MagnifierConnector::Plain,
                erase_annotations: true,
                antialias: true,
                shadow: false
            }
        );
        session.begin_drag();
        session.objects[0].move_from((-150., 75.), 30., -10.);
        session.finish_drag();
        assert_eq!(session.objects[0].bounds, source.moved(30., -10.));
        assert!(
            matches!(session.objects[0].extra, Extra::Magnifier { output: moved, .. } if moved == output.moved(30., -10.))
        );
        assert!(session.undo());
        assert_eq!(session.objects[0].bounds, source);
    }

    #[test]
    fn magnifier_source_handles_preserve_zoom_and_output_aspect_ratio() {
        let source = Bounds::from_corners((0., 0.), (100., 60.));
        let output = Bounds::from_corners((200., 10.), (350., 100.));
        let object = Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            bounds: source,
            kind: Kind::Magnifier,
            style: Style::default(),
            points: vec![],
            extra: Extra::Magnifier {
                output,
                zoom: 1.5,
                ellipse: false,
                connector: MagnifierConnector::Plain,
                erase_annotations: true,
                antialias: true,
                shadow: false,
            },
        };
        let targets = [
            (-30., -20.),
            (50., -20.),
            (130., -20.),
            (-30., 30.),
            (130., 30.),
            (-30., 90.),
            (50., 90.),
            (130., 90.),
        ];
        for (handle, target) in targets.into_iter().enumerate() {
            let mut edited = object.clone();
            for point in [target, source.handles()[handle], (99., 59.)] {
                edited.edit_handle(handle, point, 1.);
                let Extra::Magnifier {
                    output: resized,
                    zoom,
                    ..
                } = edited.extra
                else {
                    unreachable!();
                };
                assert_eq!(zoom, 1.5, "handle {handle}");
                assert_eq!(resized.left, output.left, "handle {handle}");
                assert_eq!(resized.top, output.top, "handle {handle}");
                assert_eq!(resized.width(), edited.bounds.width() * zoom);
                assert_eq!(resized.height(), edited.bounds.height() * zoom);
            }
        }
    }

    #[test]
    fn centered_magnifier_output_keeps_source_body_draggable() {
        let source = Bounds::from_corners((-180., -120.), (-30., -30.));
        assert_eq!(
            source,
            Bounds::from_corners((-30., -30.), (-180., -120.)),
            "reverse dragging keeps the same sampled area"
        );
        let output = magnifier_output_for_source(source, 1.5);
        assert_eq!(output, Bounds::from_corners((-217.5, -142.5), (7.5, -7.5)));
        assert_eq!(magnifier_output_for_source(source, 1.), source);
        assert_eq!(magnifier_output_for_source(source, 8.).width(), 1200.);
        let mut object = Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            bounds: source,
            kind: Kind::Magnifier,
            style: Style::default(),
            points: Vec::new(),
            extra: Extra::Magnifier {
                output,
                zoom: 1.5,
                ellipse: false,
                connector: MagnifierConnector::Plain,
                erase_annotations: true,
                antialias: true,
                shadow: false,
            },
        };
        object.move_from((-100., -75.), 20., 10.);
        assert_eq!(object.bounds, source.moved(20., 10.));
        assert!(
            matches!(object.extra, Extra::Magnifier { output: moved, .. } if moved == output.moved(20., 10.))
        );
    }

    #[test]
    fn toolbar_zoom_keeps_moved_output_center_and_is_undoable() {
        let source = Bounds::from_corners((-180., -120.), (-80., -60.));
        let output = Bounds::from_corners((200., 100.), (350., 190.));
        let object = Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            bounds: source,
            kind: Kind::Magnifier,
            style: Style::default(),
            points: Vec::new(),
            extra: Extra::Magnifier {
                output,
                zoom: 1.5,
                ellipse: false,
                connector: MagnifierConnector::Plain,
                erase_annotations: true,
                antialias: true,
                shadow: false,
            },
        };
        let mut session = Session::new();
        assert!(session.add(object.clone()));
        let object = session.objects[0].clone();
        session.begin_drag();
        session.update_selected(|selected| selected.set_magnifier_zoom_centered(2.));
        session.update_selected(|selected| selected.set_magnifier_zoom_centered(8.));
        session.finish_drag();
        assert_eq!(session.objects[0].bounds, source);
        assert!(
            matches!(session.objects[0].extra, Extra::Magnifier { output: resized, zoom: 8., .. }
            if resized == Bounds::from_corners((-125., -95.), (675., 385.)))
        );
        assert!(session.undo());
        assert_eq!(session.objects[0], object);

        session.update_selected(|selected| selected.set_magnifier_zoom_centered(1.));
        assert!(
            matches!(session.objects[0].extra, Extra::Magnifier { output: resized, zoom: 1., .. }
            if resized == Bounds::from_corners((225., 115.), (325., 175.)))
        );
        let unchanged = session.objects[0].clone();
        session.update_selected(|selected| selected.set_magnifier_zoom_centered(1.));
        assert_eq!(session.objects[0], unchanged);
    }
    #[test]
    fn erasing_locked_objects_is_one_cancellable_operation_and_new_objects_do_not_inherit_it() {
        use super::super::annotation_erase::{EraseRegion, EraseTarget};
        let mut s = Session::new();
        let mut object = text_object();
        object.kind = Kind::Pencil;
        object.extra = Extra::None;
        assert!(s.add(object));
        let id = s.objects[0].id;
        s.set_edit_scope(EditScope::None);
        let region = EraseRegion::Rectangle(Bounds::from_corners((-90., 30.), (-50., 50.)));
        s.begin_drag();
        s.erase(region.clone(), &[EraseTarget::Object(id)]);
        s.cancel_drag();
        assert!(s.objects[0].erased.is_empty());
        s.begin_drag();
        s.erase(region.clone(), &[EraseTarget::Object(id)]);
        s.erase(region, &[EraseTarget::Object(id)]);
        s.finish_drag();
        assert_eq!(s.objects[0].erased.len(), 1);
        assert!(!s.can_edit(&s.objects[0]));
        let clone = s.objects[0].clone();
        assert!(s.add(clone));
        assert!(s.objects[1].erased.is_empty());
        s.undo();
        s.undo();
        assert_eq!(s.objects.len(), 1);
        assert!(s.objects[0].erased.is_empty());
        s.undo();
        assert!(!s.has_content());
    }
    #[test]
    fn erased_body_hits_and_affine_holes_follow_object_and_parameter_restore_is_undoable() {
        use super::super::annotation_erase::{EraseRegion, EraseTarget};
        let mut s = Session::new();
        s.add(text_object());
        let id = s.objects[0].id;
        let region = EraseRegion::Rectangle(Bounds::from_corners((-80., 30.), (-40., 60.)));
        s.erase(region, &[EraseTarget::Object(id)]);
        s.selected = None;
        assert_eq!(s.hit((-60., 45.), 1.), None);
        assert_eq!(s.hit((-10., 45.), 1.), Some(Hit::Object(0)));
        s.selected = Some(0);
        s.update_selected(|o| o.move_by(20., 40.));
        assert!(s.objects[0].erased[0].contains((-40., 85.)));
        let bounds = s.objects[0].bounds;
        s.update_selected(|o| {
            o.resize_to(Bounds {
                right: bounds.left + bounds.width() * 2.,
                ..bounds
            })
        });
        assert!(s.objects[0].erased[0].contains((0., 85.)));
        s.update_selected(|o| o.style.color = [12, 34, 56]);
        assert!(s.objects[0].erased.is_empty());
        s.undo();
        assert_eq!(s.objects[0].erased.len(), 1);
        assert_ne!(s.objects[0].style.color, [12, 34, 56]);
    }
    #[test]
    fn clear_all_restores_entire_document_numbering_and_global_cuts_but_teardown_does_not() {
        use super::super::annotation_erase::{EraseRegion, EraseTarget};
        let mut s = Session::new();
        s.add(text_object());
        s.next_sequence = 19;
        let cut = EraseRegion::Brush {
            points: vec![(-70., 40.)],
            diameter: 12.,
        };
        s.erase(
            cut,
            &[
                EraseTarget::Object(s.objects[0].id),
                EraseTarget::Watermark,
                EraseTarget::Spotlight,
            ],
        );
        let before = s.snapshot();
        assert!(s.clear_all());
        assert!(!s.has_content());
        assert_eq!(s.next_sequence, 1);
        assert!(!s.clear_all());
        assert!(s.undo());
        assert_eq!(s.snapshot(), before);
        s.clear();
        assert!(!s.can_undo());
        assert!(s.watermark_erased.is_empty() && s.spotlight_erased.is_empty());
    }

    #[test]
    fn resetting_annotations_drops_both_history_branches_and_preserves_the_image() {
        use super::super::mask::Mask;

        let bounds = Rect {
            left: -80,
            top: -20,
            right: 120,
            bottom: 180,
        };
        let mask = std::sync::Arc::new(Mask::from(vec![bounds]));
        let mut session = Session::new();
        session.image_source = Some(bounds);
        session.image_mask = Some(mask.clone());
        session.image_corner_radius = 5;
        assert!(session.add(text_object()));
        assert!(session.add(text_object()));
        assert!(session.undo());
        assert!(session.can_redo());
        assert!(session.reset_annotations());
        assert!(!session.has_content());
        assert!(!session.undo() && !session.redo());
        assert_eq!(session.image_source, Some(bounds));
        assert_eq!(session.image_corner_radius, 5);
        assert!(std::sync::Arc::ptr_eq(
            &mask,
            session.image_mask.as_ref().unwrap()
        ));
        assert!(session.add(text_object()));
        assert!(session.undo());
        assert!(!session.has_content());
    }
}
