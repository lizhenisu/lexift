//! Resolve each character's face, advance and exact ink bounds together.
//! Metrics never cross a layout boundary, so the font, zoom, weight and
//! synthetic italic transform are fixed for the lifetime of this cache.
use super::{FontCatalog, TextAnnotation, glyph_path};
use ab_glyph::{Font, GlyphId, ScaleFont};
use fontdb::ID;
use std::collections::HashMap;

const LIMIT: usize = 2048;

#[derive(Clone, Copy)]
pub(super) struct Glyph {
    pub face: Option<(ID, GlyphId)>,
    pub advance: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Metric {
    pub glyph: Glyph,
    pub ink: Option<tiny_skia::Rect>,
}

pub(super) struct Run<'a> {
    text: &'a TextAnnotation,
    size: f32,
    by_character: HashMap<char, Metric>,
}

impl<'a> Run<'a> {
    pub(super) fn new(text: &'a TextAnnotation, size: f32) -> Self {
        Self {
            text,
            size,
            by_character: HashMap::new(),
        }
    }

    pub(super) fn get(&mut self, fonts: &mut FontCatalog, ch: char) -> Metric {
        if let Some(&metric) = self.by_character.get(&ch) {
            return metric;
        }
        let metric = self.resolve(fonts, ch).unwrap_or(Metric {
            glyph: Glyph {
                face: None,
                advance: self.size * 0.6,
            },
            ink: None,
        });
        // A missing glyph is a valid outcome for this layout. In particular,
        // do not rescan the font directory for each repeat of a missing glyph.
        if self.by_character.len() < LIMIT && self.text.content.len() > 4 {
            self.by_character.insert(ch, metric);
        }
        metric
    }

    fn resolve(&self, fonts: &mut FontCatalog, ch: char) -> Option<Metric> {
        let text = self.text;
        let id = fonts.find_text(&text.font_family, text.bold, text.italic, ch)?;
        let shear = fonts.text_shear(id, text.italic);
        let face = fonts.font(id)?;
        let scaled = face.as_scaled(self.size);
        let glyph = face.glyph_id(ch);
        let ink = face
            .outline(glyph)
            .and_then(|outline| {
                glyph_path(
                    outline,
                    0.,
                    0.,
                    scaled.h_scale_factor(),
                    scaled.v_scale_factor(),
                    shear,
                )
            })
            .and_then(|path| path.compute_tight_bounds());
        Some(Metric {
            glyph: Glyph {
                face: Some((id, glyph)),
                advance: scaled.h_advance(glyph),
            },
            ink,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Settings, Tool};

    #[test]
    fn missing_characters_keep_their_advance_and_cache_is_local_and_bounded() {
        let mut fonts = FontCatalog::new();
        // Avoid reading system files for the intentionally empty fixture.
        fonts.db = std::sync::Arc::new(fontdb::Database::new());
        let mut text = Settings::for_tool(Tool::Text).text;
        text.content = "Missing".into();
        let mut run = Run::new(&text, 20.);
        for n in 0..(LIMIT + 12) {
            let ch = char::from_u32(n as u32).unwrap();
            let sample = run.get(&mut fonts, ch);
            assert!(sample.ink.is_none() && sample.glyph.face.is_none());
            assert_eq!(sample.glyph.advance, 12.);
        }
        assert_eq!(run.by_character.len(), LIMIT);
        assert_eq!(run.get(&mut fonts, 'A').glyph.advance, 12.);
        let mut bigger = Run::new(&text, 40.);
        assert!(bigger.by_character.is_empty());
        assert_eq!(bigger.get(&mut fonts, 'A').glyph.advance, 24.);
    }
}
