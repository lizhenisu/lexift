//! Cached procedural texture; never consumes captured desktop pixels.
use crate::{
    annotation::{Extra, Object, StickerTexture},
    geometry::Rect,
};
use std::{cell::RefCell, collections::HashMap};
use tiny_skia::{FilterQuality, Paint, Pattern, Pixmap, SpreadMode, Transform};

thread_local! {
    static TEXTURES: RefCell<HashMap<(StickerTexture, u32), Pixmap>> = RefCell::new(HashMap::new());
}

fn texture(kind: StickerTexture, seed: u32) -> Pixmap {
    let mut tile = Pixmap::new(64, 64).unwrap();
    for y in 0..64u32 {
        for x in 0..64u32 {
            let (u, v) = if kind == StickerTexture::Glass {
                (x / 8, y / 8)
            } else {
                (x, y)
            };
            let mut hash = seed ^ u.wrapping_mul(0x9e37_79b9) ^ v.wrapping_mul(0x85eb_ca6b);
            hash ^= hash >> 16;
            hash = hash.wrapping_mul(0x7feb_352d);
            hash ^= hash >> 15;
            let gray = match kind {
                StickerTexture::Glass => 145 + (hash % 85) as u8,
                StickerTexture::Frost => 202 + (hash % 38) as u8,
            };
            let i = (y as usize * 64 + x as usize) * 4;
            tile.data_mut()[i..i + 4].copy_from_slice(&[gray, gray, gray, 255]);
        }
    }
    tile
}

pub(crate) fn draw(target: &mut Pixmap, object: &Object, monitor: Rect) {
    let Extra::Sticker(sticker) = &object.extra else {
        return;
    };
    if sticker.opacity == 0 {
        return;
    }
    TEXTURES.with(|cache| {
        let mut cache = cache.borrow_mut();
        let key = (sticker.texture, sticker.seed);
        if !cache.contains_key(&key) {
            if cache.len() >= 8 {
                cache.clear();
            }
            cache.insert(key, texture(key.0, key.1));
        }
        let tile = &cache[&key];
        let unit = sticker.texture_size / 8.;
        let [a, b, c, d] = object.image_basis.matrix();
        let paint = Paint {
            shader: Pattern::new(
                tile.as_ref(),
                SpreadMode::Repeat,
                if sticker.texture == StickerTexture::Glass {
                    FilterQuality::Nearest
                } else {
                    FilterQuality::Bilinear
                },
                sticker.opacity as f32 / 100.,
                Transform::from_row(
                    a as f32 * unit * sticker.stretch.0,
                    c as f32 * unit * sticker.stretch.0,
                    b as f32 * unit * sticker.stretch.1,
                    d as f32 * unit * sticker.stretch.1,
                    sticker.origin.0 - monitor.left as f32,
                    sticker.origin.1 - monitor.top as f32,
                ),
            ),
            ..Paint::default()
        };
        crate::annotation_render::mosaic::paint_mask(target, object, monitor, &paint);
    });
}

pub fn clear_cache() {
    TEXTURES.with(|cache| cache.borrow_mut().clear());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{Bounds, Kind, Session, StickerAnnotation, Style};
    fn sticker(kind: Kind, scale: f32, mode: i32) -> Object {
        let mut values = StickerAnnotation::new((-80., -60.), scale);
        values.texture = if mode == 1 {
            StickerTexture::Frost
        } else {
            StickerTexture::Glass
        };
        values.opacity = 75;
        values.diameter = 30. * values.creation_scale;
        values.texture_size = 12. * values.creation_scale;
        let mut object = Object {
            image_basis: Default::default(),
            id: Default::default(),
            erased: vec![],
            kind,
            bounds: Bounds::from_corners((-80., -60.), (60., 50.)),
            style: Style::default(),
            points: if kind == Kind::StickerBrush {
                vec![(-60., -40.), (40., 30.)]
            } else {
                vec![]
            },
            extra: Extra::Sticker(values),
        };
        if kind == Kind::StickerBrush {
            object.refresh_bounds();
        }
        object
    }

    #[test]
    fn image_orientation_does_not_rotate_sticker_brush_coverage_or_area_bounds() {
        let view = Rect {
            left: -120,
            top: -120,
            right: 120,
            bottom: 120,
        };
        for kind in [Kind::StickerArea, Kind::StickerBrush] {
            let mut object = sticker(kind, 1., 0);
            let mut original = Pixmap::new(240, 240).unwrap();
            draw(&mut original, &object, view);
            for basis in crate::image_transform::Orientation::ALL {
                object.image_basis = basis;
                let mut actual = Pixmap::new(240, 240).unwrap();
                crate::annotation_render::draw_content_object(&mut actual, &object, view, 1., None);
                assert_eq!(
                    actual
                        .data()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| p[3])
                        .collect::<Vec<_>>(),
                    original
                        .data()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| p[3])
                        .collect::<Vec<_>>()
                );
            }
        }
    }
    #[test]
    fn zero_opacity_and_texture_parameters_do_not_capture_or_leak_old_pixels() {
        let mut object = sticker(Kind::StickerArea, 1.25, 0);
        let view = Rect {
            left: -100,
            top: -80,
            right: 100,
            bottom: 80,
        };
        let mut first = Pixmap::new(200, 160).unwrap();
        draw(&mut first, &object, view);
        assert!(first.data().as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        let Extra::Sticker(s) = &mut object.extra else {
            panic!()
        };
        s.opacity = 0;
        let mut clear = Pixmap::new(200, 160).unwrap();
        draw(&mut clear, &object, view);
        assert!(clear.data().iter().all(|p| *p == 0));
        let Extra::Sticker(s) = &mut object.extra else {
            panic!()
        };
        s.opacity = 100;
        s.texture = StickerTexture::Frost;
        let mut other = Pixmap::new(200, 160).unwrap();
        draw(&mut other, &object, view);
        assert_ne!(first.data(), other.data());
    }

    #[test]
    fn magnifier_include_annotations_samples_sticker_in_document_order() {
        use crate::annotation::MagnifierConnector;
        let mut session = Session::new();
        session.add(sticker(Kind::StickerArea, 1., 0));
        let mut lens = Object {
            image_basis: Default::default(),
            id: Default::default(),
            erased: vec![],
            kind: Kind::Magnifier,
            bounds: Bounds::from_corners((-40., -30.), (40., 30.)),
            points: vec![],
            style: Style {
                outline: false,
                ..Style::default()
            },
            extra: Extra::Magnifier {
                output: Bounds::from_corners((100., 100.), (200., 200.)),
                zoom: 2.,
                ellipse: false,
                connector: MagnifierConnector::Plain,
                erase_annotations: false,
                antialias: true,
                shadow: false,
            },
        };
        session.add(lens.clone());
        session.selected = None;
        let view = Rect {
            left: -100,
            top: -100,
            right: 300,
            bottom: 300,
        };
        let include = crate::annotation_render::render(&session, view, 1., None, None).unwrap();
        assert!(include.pixel(250, 250).unwrap().alpha() > 180);
        if let Extra::Magnifier {
            erase_annotations, ..
        } = &mut lens.extra
        {
            *erase_annotations = true;
        }
        session.objects[1] = lens;
        let exclude = crate::annotation_render::render(&session, view, 1., None, None).unwrap();
        assert_eq!(exclude.pixel(250, 250).unwrap().alpha(), 0);
    }
}
