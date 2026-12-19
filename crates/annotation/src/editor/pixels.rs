//! Image gestures are stored in source coordinates. Toolbars work in the
//! final document's pixels, regardless of viewing zoom or the host monitor.
//! Keep a retained object's local scale separate from the source partition
//! used when painting ordinary strokes and watermarks.
use super::{Editor, Extra, Object, Position, Settings, Style, TextAnnotation, annotation_text};

#[derive(Clone, Copy)]
pub(crate) struct ImageUnits {
    document: f32,
    stroke: f32,
}

#[derive(Clone, Copy)]
enum Direction {
    ToPanel,
    ToSource,
}

impl Direction {
    fn length(self, value: f32, old: Option<f32>, factor: f32, min: f32, max: f32) -> f32 {
        let display = |v: f32| (v * factor).clamp(min, max);
        match self {
            Self::ToPanel => display(value),
            // A color-only edit must not quantize a previously scaled length,
            // even when the toolbar's legal range clips its displayed value.
            Self::ToSource => old
                .filter(|v| display(*v) == value)
                .unwrap_or(value / factor),
        }
    }

    fn text(self, value: &mut TextAnnotation, old: Option<&TextAnnotation>, factor: f32) {
        // Keep the displayed range in sync with the property inputs. The
        // original value survives edits to other properties at either limit.
        value.font_size = self.length(value.font_size, old.map(|v| v.font_size), factor, 5., 144.);
        value.layout_scale = self.length(
            value.layout_scale,
            old.map(|v| v.layout_scale),
            factor,
            0.01,
            64.,
        );
        if let Some(outline) = &mut value.outline {
            let prior = old.and_then(|v| v.outline.as_ref());
            outline.width = self.length(outline.width, prior.map(|v| v.width), factor, 1., 20.);
        }
        if let Some(bg) = &mut value.background {
            let prior = old.and_then(|v| v.background.as_ref());
            bg.padding = self.length(bg.padding, prior.map(|v| v.padding), factor, 0., 100.);
            bg.rounding = self.length(bg.rounding, prior.map(|v| v.rounding), factor, 0., 100.);
        }
    }
}

impl ImageUnits {
    pub(super) fn creation_scale(self) -> f32 {
        self.document.recip()
    }
    pub(super) fn creation_style(self, mut style: Style) -> Style {
        style.width /= self.stroke;
        style.rounding /= self.stroke;
        style
    }
    pub(super) fn width_after_ticks(self, width: f32, ticks: i32) -> f32 {
        (width * self.stroke + ticks as f32).clamp(1., 100.) / self.stroke
    }
    pub(super) fn text_to_panel(self, text: &mut TextAnnotation, scale: f32) {
        Direction::ToPanel.text(text, None, self.document * scale);
    }
    pub(super) fn text_to_source(
        self,
        text: &mut TextAnnotation,
        previous: Option<&TextAnnotation>,
        scale: f32,
    ) {
        Direction::ToSource.text(text, previous, self.document * scale);
    }
    pub(crate) fn panel_values(self, object: &Object, values: &mut Settings) {
        self.map_settings(Direction::ToPanel, object, values);
    }
    pub(crate) fn source_values(self, object: &Object, values: &mut Settings) {
        self.map_settings(Direction::ToSource, object, values);
    }
    fn map_settings(self, direction: Direction, object: &Object, values: &mut Settings) {
        let style = &mut values.style;
        style.width =
            direction.length(style.width, Some(object.style.width), self.stroke, 1., 100.);
        style.rounding = direction.length(
            style.rounding,
            Some(object.style.rounding),
            self.stroke,
            0.,
            100.,
        );
        let brush = |value, raw, scale, limit| {
            let original = raw / scale;
            let v = if matches!(direction, Direction::ToPanel) {
                original
            } else {
                value
            };
            direction.length(v, Some(original), self.document * scale, 1., limit)
        };
        match &object.extra {
            Extra::Text(text) => direction.text(
                &mut values.text,
                Some(text),
                self.document * annotation_text::object_scale(object),
            ),
            Extra::Sequence(sequence) => {
                let mut original = sequence.caption.clone();
                original.font_size = sequence.size;
                direction.text(
                    &mut values.text,
                    Some(&original),
                    self.document * sequence.scale,
                );
            }
            Extra::Mosaic(m) => {
                values.diameter = brush(values.diameter, m.diameter, m.creation_scale, 100.);
            }
            Extra::Sticker(s) => {
                values.diameter = brush(values.diameter, s.diameter, s.creation_scale, 100.);
                values.texture_size =
                    brush(values.texture_size, s.texture_size, s.creation_scale, 64.);
            }
            _ => {}
        }
    }
}

impl Editor {
    pub(crate) fn image_units(&self, point: Position) -> Option<ImageUnits> {
        let session = self.session();
        if !session.image_pixel_parameters || session.image_source.is_none() {
            return None;
        }
        let document = session.image_scale.factor() as f32;
        Some(ImageUnits {
            document,
            stroke: document * self.scale_at(point),
        })
    }

    fn watermark_units(&self) -> Option<ImageUnits> {
        let area = self.session.image_source?;
        self.image_units((
            (area.left as f32 + area.right as f32) * 0.5,
            (area.top as f32 + area.bottom as f32) * 0.5,
        ))
    }
    pub fn watermark_font_size(&self, stored: f32) -> f32 {
        self.watermark_units().map_or(stored, |units| {
            Direction::ToPanel.length(stored, None, units.stroke, 5., 144.)
        })
    }
    pub(super) fn source_watermark_size(&self, value: f32) -> f32 {
        self.watermark_units().map_or(value, |units| {
            let old = self.session.watermark.as_ref().map(|w| w.font_size);
            Direction::ToSource.length(value, old, units.stroke, 5., 144.)
        })
    }
    pub(super) fn source_style(&self, at: Position) -> Style {
        let style = self.settings().style;
        self.image_units(at)
            .map_or(style, |units| units.creation_style(style))
    }
    pub(super) fn source_motion(&self, dx: i32, dy: i32) -> Position {
        let session = self.session();
        let Some(full) = session
            .image_source
            .filter(|_| session.image_pixel_parameters)
        else {
            return (dx as f32, dy as f32);
        };
        let Ok(projection) = crate::image_resize::Projection::new(
            full,
            session.image_crop.unwrap_or(full),
            session.image_orientation,
            session.image_scale,
        ) else {
            return (0., 0.);
        };
        let start = projection.inverse([0., 0.]);
        let end = projection.inverse([f64::from(dx), f64::from(dy)]);
        ((end[0] - start[0]) as f32, (end[1] - start[1]) as f32)
    }
}

#[cfg(test)]
mod tests;
