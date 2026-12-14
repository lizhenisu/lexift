//! Bidirectional tool parameters without retaining a mutable object across callbacks.
use crate::{
    Editor, Extra, Kind, Object, Session, Settings, Tool, annotation_sequence, annotation_text,
};

impl Settings {
    pub fn for_object(item: &Object, session: &Session) -> Self {
        let mut values = Self::for_tool(item.kind.into());
        values.style = item.style;
        match &item.extra {
            Extra::Arrow {
                curved,
                head,
                start,
                end,
            }
            | Extra::Polyline {
                curved,
                head,
                start,
                end,
            } => {
                values.curved = *curved;
                values.head = *head;
                values.line_start = *start;
                values.line_end = *end;
            }
            Extra::Magnifier {
                zoom,
                ellipse,
                connector,
                erase_annotations,
                antialias,
                shadow,
                ..
            } => {
                values.zoom = *zoom;
                values.lens_ellipse = *ellipse;
                values.connector = *connector;
                values.include_annotations = !*erase_annotations;
                values.antialias = *antialias;
                values.shadow = *shadow;
            }
            Extra::Text(text) => values.text = text.clone(),
            Extra::Sequence(sequence) => {
                values.text = sequence.caption.clone();
                values.text.font_size = sequence.size;
                values.caption_ratio = sequence.caption_ratio;
                values.caption_color = sequence
                    .caption_custom_color
                    .then_some(sequence.caption_color);
                values.sequence_format = sequence.format;
                values.sequence_shape = sequence.shape;
                values.guide = sequence.guide;
                values.line_end = sequence.endpoint;
            }
            Extra::Mosaic(mosaic) => {
                values.effect = mosaic.effect;
                values.diameter = (mosaic.diameter / mosaic.creation_scale).clamp(1., 100.);
                values.strength = mosaic.strength;
            }
            Extra::Sticker(sticker) => {
                values.texture = sticker.texture;
                values.texture_size =
                    (sticker.texture_size / sticker.creation_scale).clamp(1., 64.);
                values.diameter = (sticker.diameter / sticker.creation_scale).clamp(1., 100.);
                values.strength = sticker.opacity;
            }
            Extra::None => {}
        }
        if item.kind.is_spotlight() {
            values.strength = (session.spotlight_opacity * 100.).round() as u8;
        }
        values
    }

    /// Preserve identity, orientation, control points and the original press scale.
    pub fn update_object(&self, item: &mut Object) {
        item.style = self.style;
        item.set_magnifier_zoom_centered(self.zoom);
        let scale = annotation_text::object_scale(item);
        match &mut item.extra {
            Extra::Arrow {
                curved,
                head,
                start,
                end,
            }
            | Extra::Polyline {
                curved,
                head,
                start,
                end,
            } => {
                *curved = self.curved;
                *head = self.head;
                *start = self.line_start;
                *end = self.line_end;
                if item.kind == Kind::Arrow {
                    if self.curved && item.points.len() == 2 {
                        let (x, y) = item.points[0];
                        let (u, v) = item.points[1];
                        item.points
                            .push(((x + u) / 2. + (v - y) * 0.2, (y + v) / 2. - (u - x) * 0.2));
                    } else if !self.curved {
                        item.points.truncate(2);
                    }
                    item.refresh_bounds();
                }
            }
            Extra::Magnifier {
                ellipse,
                connector,
                erase_annotations,
                antialias,
                shadow,
                ..
            } => {
                *ellipse = self.lens_ellipse;
                *connector = self.connector;
                *erase_annotations = !self.include_annotations;
                *antialias = self.antialias;
                *shadow = self.shadow;
            }
            Extra::Text(text) => {
                if *text != self.text {
                    *text = self.text.clone();
                    let bounds = annotation_text::text_bounds(
                        (item.bounds.left, item.bounds.top),
                        text,
                        scale,
                    );
                    item.set_text_layout(bounds);
                }
            }
            Extra::Sequence(sequence) => {
                sequence.size = self.text.font_size;
                sequence.caption = self.text.clone();
                sequence.caption_ratio = self.caption_ratio;
                sequence.caption_custom_color = self.caption_color.is_some();
                sequence.caption_color = self.caption_color.unwrap_or(self.style.color);
                sequence.format = self.sequence_format;
                sequence.shape = self.sequence_shape;
                sequence.guide = self.guide;
                sequence.endpoint = self.line_end;
                annotation_sequence::layout(item);
            }
            Extra::Mosaic(mosaic) => {
                mosaic.effect = self.effect;
                mosaic.strength = self.strength;
                if item.kind == Kind::MosaicBrush {
                    mosaic.diameter = self.diameter * mosaic.creation_scale;
                }
            }
            Extra::Sticker(sticker) => {
                sticker.texture = self.texture;
                sticker.texture_size = self.texture_size * sticker.creation_scale;
                sticker.opacity = self.strength;
                if item.kind == Kind::StickerBrush {
                    sticker.diameter = self.diameter * sticker.creation_scale;
                }
            }
            Extra::None => {}
        }
    }
}

impl Editor {
    pub fn active_settings(&self) -> Settings {
        self.selected().map_or_else(
            || self.settings().clone(),
            |item| Settings::for_object(item, self.session()),
        )
    }
    pub fn set_parameters(&mut self, values: Settings) -> bool {
        if self.has_draft() || !values.valid() {
            return false;
        }
        if self.active_settings() == values {
            return true;
        }
        if let Some(item) = self.selected() {
            let id = item.id;
            let spotlight = item.kind.is_spotlight();
            let session = self.session_mut();
            if spotlight {
                session.set_spotlight_opacity(f32::from(values.strength) / 100.);
            } else {
                session.update_selected(|object| {
                    if object.id == id {
                        values.update_object(object)
                    }
                });
            }
        } else if matches!(
            self.tool(),
            Tool::SpotlightRectangle | Tool::SpotlightEllipse
        ) {
            self.session_mut()
                .set_spotlight_opacity(f32::from(values.strength) / 100.);
        }
        // A style remains available for the next drawing, never its text or link geometry.
        let mut next = values;
        next.text.content.clear();
        next.text.linked_arrow = None;
        next.text.linked_arrow_control = None;
        next.text.rotation = 0.;
        next.text.layout_scale = 1.;
        *self.settings_mut() = next;
        true
    }
    pub fn sequence_value(&self) -> i32 {
        self.selected()
            .and_then(|o| {
                if let Extra::Sequence(s) = &o.extra {
                    Some(s.value)
                } else {
                    None
                }
            })
            .unwrap_or(self.session().next_sequence)
    }
    pub fn set_sequence_value(&mut self, value: i32) -> bool {
        if self.tool() != Tool::Sequence || self.has_draft() || !(1..=999_999).contains(&value) {
            return false;
        }
        if self.selected().is_some() {
            self.session_mut().update_selected(|item| {
                if let Extra::Sequence(s) = &mut item.extra {
                    s.value = value;
                    annotation_sequence::layout(item);
                }
            });
        } else {
            let session = self.session_mut();
            session.begin_drag();
            session.next_sequence = value;
            session.finish_drag();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MosaicEffect, SequenceFormat, TextAnnotation, TextOutline};
    #[test]
    fn property_round_trips_preserve_anchor_identity_and_do_not_duplicate_text() {
        let mut e = Editor::new();
        e.set_tool(Tool::Text);
        e.begin((-51., -30.), 1.25);
        e.finish((-51., -30.), false);
        let request = e.text_request().unwrap();
        e.commit_text(
            &request,
            TextAnnotation {
                content: "输入 Test".into(),
                ..Default::default()
            },
        );
        let before = e.selected().unwrap().clone();
        let mut values = e.active_settings();
        values.text.italic = true;
        values.text.outline = Some(TextOutline {
            color: [37, 125, 86],
            width: 2.,
        });
        values.text.font_size = 42.;
        assert!(e.set_parameters(values.clone()));
        assert_eq!(e.selected().unwrap().id, before.id);
        assert_eq!(e.active_settings(), values);
        assert_eq!(e.selected().unwrap().bounds.left, before.bounds.left);
        assert!(e.settings().text.content.is_empty());
        assert!(e.undo());
        assert_eq!(e.selected(), Some(&before));
        assert!(e.redo());
        let mut invalid = e.active_settings();
        invalid.style.width = f32::NAN;
        assert!(!e.set_parameters(invalid));
        assert_eq!(e.active_settings(), values);
    }
    #[test]
    fn changing_effects_preserves_original_physical_creation_scale() {
        let mut e = Editor::new();
        e.set_tool(Tool::MosaicArea);
        e.begin((-140., -30.), 1.25);
        e.finish((100., 30.), false);
        let id = e.selected().unwrap().id;
        let mut values = e.active_settings();
        values.effect = MosaicEffect::Blur;
        values.strength = 84;
        assert!(e.set_parameters(values));
        let Extra::Mosaic(mask) = &e.selected().unwrap().extra else {
            panic!()
        };
        assert_eq!(mask.id, id.value());
        assert_eq!(mask.creation_scale, 1.25);
        assert_eq!(mask.effect, MosaicEffect::Blur);
        assert!(e.undo());
        assert_eq!(e.active_settings().effect, MosaicEffect::Pixelate);
    }
    #[test]
    fn changes_to_an_earlier_number_do_not_renumber_future_badges() {
        let mut e = Editor::new();
        e.set_tool(Tool::Sequence);
        assert!(e.set_sequence_value(26));
        e.begin((-140., -30.), 1.25);
        e.finish((-140., -30.), false);
        let mut values = e.active_settings();
        values.sequence_format = SequenceFormat::UpperAlpha;
        values.caption_ratio = 4;
        assert!(e.set_parameters(values));
        assert!(e.set_sequence_value(35));
        assert_eq!(e.sequence_value(), 35);
        assert_eq!(e.session().next_sequence, 27);
        assert!(e.undo());
        assert_eq!(e.sequence_value(), 26);
        assert_eq!(e.session().next_sequence, 27);
        assert!(!e.set_sequence_value(0));
    }
}
