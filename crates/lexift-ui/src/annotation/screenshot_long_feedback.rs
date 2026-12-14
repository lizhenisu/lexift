//! Native layered feedback rasterization; no desktop reads or independent render tasks.
use lexift_core::domain::{geometry::Rect, long_capture::Preview};
use tiny_skia::{Paint, Pixmap, Rect as PixelRect, Transform};
fn fill(p: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, c: slint::Color) {
    if let Some(rect) = PixelRect::from_xywh(x, y, w, h) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(c.red(), c.green(), c.blue(), c.alpha());
        paint.anti_alias = false;
        p.fill_rect(rect, &paint, Transform::identity(), None);
    }
}
fn border(p: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, t: f32, c: slint::Color) {
    fill(p, x, y, w, t, c);
    fill(p, x, y + h - t, w, t, c);
    fill(p, x, y, t, h, c);
    fill(p, x + w - t, y, t, h, c);
}
pub(in crate::annotation::screenshot) fn range(
    screen: Rect,
    source: Rect,
    dpi: f32,
    primary: slint::Color,
    mask: slint::Color,
) -> Option<Pixmap> {
    let width = (screen.right - screen.left) as u32;
    let height = (screen.bottom - screen.top) as u32;
    let mut p = Pixmap::new(width, height)?;
    repaint_range(&mut p, screen, source, dpi, primary, mask);
    Some(p)
}

pub(super) fn repaint_range(
    p: &mut Pixmap,
    screen: Rect,
    source: Rect,
    dpi: f32,
    primary: slint::Color,
    mask: slint::Color,
) {
    let (width, height) = (p.width() as f32, p.height() as f32);
    p.fill(tiny_skia::Color::TRANSPARENT);
    let x = (source.left - screen.left) as f32;
    let y = (source.top - screen.top) as f32;
    let w = (source.right - source.left) as f32;
    let h = (source.bottom - source.top) as f32;
    fill(p, 0., 0., width, y, mask);
    fill(p, 0., y + h, width, height - y - h, mask);
    fill(p, 0., y, x, h, mask);
    fill(p, x + w, y, width - x - w, h, mask);
    border(p, x, y, w, h, (2. * dpi).round().max(1.), primary);
}
/// Clipped frame marker in normalized preview coordinates.
pub(super) fn marker(preview: &Preview) -> (f32, f32, f32, f32) {
    let visible = preview.visible;
    let current = preview.current;
    let width = (visible.right - visible.left).max(1) as f32;
    let height = (visible.bottom - visible.top).max(1) as f32;
    let left = current.left.max(visible.left);
    let top = current.top.max(visible.top);
    (
        (left - visible.left) as f32 / width,
        (top - visible.top) as f32 / height,
        (current.right.min(visible.right) - left).max(0) as f32 / width,
        (current.bottom.min(visible.bottom) - top).max(0) as f32 / height,
    )
}

pub(super) fn preview(
    preview: &Preview,
    dpi: f32,
    primary: slint::Color,
    current: slint::Color,
) -> Option<Pixmap> {
    let t = (2. * dpi).round().max(1.) as usize;
    let w = preview.image.bounds.right as usize;
    let h = preview.image.bounds.bottom as usize;
    let stride = w + 2 * t;
    let mut p = Pixmap::new(stride as u32, (h + 2 * t) as u32)?;
    for y in 0..h {
        let dst = ((y + t) * stride + t) * 4;
        p.data_mut()[dst..dst + w * 4]
            .copy_from_slice(&preview.image.pixels[y * w * 4..(y + 1) * w * 4]);
    }
    border(
        &mut p,
        0.,
        0.,
        stride as f32,
        (h + 2 * t) as f32,
        t as f32,
        primary,
    );
    let (left, top, width, height) = marker(preview);
    if width > 0. && height > 0. {
        border(
            &mut p,
            t as f32 + left * w as f32,
            t as f32 + top * h as f32,
            (width * w as f32).max(t as f32),
            (height * h as f32).max(t as f32),
            t as f32,
            current,
        );
    }
    let size = (8. * dpi) as i32;
    let inset = t as f32;
    let cx = stride as f32 / 2.;
    let cy = h as f32 / 2. + inset;
    for i in 0..size {
        let distance = inset + i as f32;
        let offset = i as f32;
        for y in [
            (preview.visible.top > 0).then_some(inset + distance),
            (preview.visible.bottom < preview.extent.bottom).then_some(h as f32 - distance),
        ]
        .into_iter()
        .flatten()
        {
            fill(&mut p, cx - offset, y, inset, inset, primary);
            fill(&mut p, cx + offset, y, inset, inset, primary);
        }
        for x in [
            (preview.visible.left > 0).then_some(inset + distance),
            (preview.visible.right < preview.extent.right).then_some(w as f32 - distance),
        ]
        .into_iter()
        .flatten()
        {
            fill(&mut p, x, cy - offset, inset, inset, primary);
            fill(&mut p, x, cy + offset, inset, inset, primary);
        }
    }
    Some(p)
}

/// The capture worker may have started on a larger display than the current preview.
pub(super) fn fit_preview(frame: Pixmap, width: u32, height: u32) -> Option<Pixmap> {
    if frame.width() <= width && frame.height() <= height {
        return Some(frame);
    }
    let scale = (width as f32 / frame.width() as f32).min(height as f32 / frame.height() as f32);
    let w = ((frame.width() as f32 * scale).floor() as u32).clamp(1, width.max(1));
    let h = ((frame.height() as f32 * scale).floor() as u32).clamp(1, height.max(1));
    let mut fitted = Pixmap::new(w, h)?;
    fitted.draw_pixmap(
        0,
        0,
        frame.as_ref(),
        &tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        },
        Transform::from_scale(
            w as f32 / frame.width() as f32,
            h as f32 / frame.height() as f32,
        ),
        None,
    );
    Some(fitted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lexift_core::ports::screen_capture::CapturedRegion;
    use std::sync::Arc;

    #[test]
    fn preview_fits_the_current_work_area_and_reuses_unscaled_pixels() {
        let frame = Pixmap::new(60, 120).unwrap();
        let original = frame.data().as_ptr();
        let frame = fit_preview(frame, 60, 121).unwrap();
        assert_eq!(frame.data().as_ptr(), original);
        let fitted = fit_preview(frame, 60, 80).unwrap();
        assert_eq!((fitted.width(), fitted.height()), (40, 80));
    }

    #[test]
    fn seam_has_no_artificial_border_between_the_two_range_layers() {
        let left = Rect {
            left: -100,
            top: 0,
            right: 0,
            bottom: 80,
        };
        let right = Rect {
            left: 0,
            right: 100,
            ..left
        };
        let source = Rect {
            left: -40,
            top: 20,
            right: 40,
            bottom: 60,
        };
        let stroke = slint::Color::from_rgb_u8(20, 80, 240);
        let mask = slint::Color::from_argb_u8(96, 0, 0, 0);
        let l = range(left, source, 1.25, stroke, mask).unwrap();
        let r = range(right, source, 1., stroke, mask).unwrap();
        assert_eq!(l.pixel(99, 40).unwrap().alpha(), 0);
        assert_eq!(r.pixel(0, 40).unwrap().alpha(), 0);
        assert_eq!(l.pixel(60, 40).unwrap().alpha(), 255);
        assert_eq!(r.pixel(39, 40).unwrap().alpha(), 255);
        assert_eq!(l.pixel(99, 10).unwrap().alpha(), 96);
        assert_eq!(r.pixel(0, 10).unwrap().alpha(), 96);
    }

    #[test]
    fn feedback_hole_is_transparent_and_tail_marker_uses_the_same_visible_range() {
        let blue = slint::Color::from_rgb_u8(20, 80, 240);
        let green = slint::Color::from_rgb_u8(30, 200, 50);
        for dpi in [1., 1.25] {
            let screen = Rect {
                left: -400,
                top: 0,
                right: 400,
                bottom: 400,
            };
            let source = Rect {
                left: -300,
                top: 100,
                right: 0,
                bottom: 300,
            };
            let frame = range(
                screen,
                source,
                dpi,
                blue,
                slint::Color::from_argb_u8(96, 0, 0, 0),
            )
            .unwrap();
            let pixels = frame.data().as_chunks::<4>().0;
            assert_eq!(pixels[150 * 800 + 150], [0, 0, 0, 0]);
            assert_eq!(pixels[10 * 800 + 10][3], 96);
            assert_eq!(pixels[100 * 800 + 100], [20, 80, 240, 255]);
            let p = Preview {
                image: Arc::new(CapturedRegion {
                    bounds: Rect {
                        left: 0,
                        top: 0,
                        right: 100,
                        bottom: 200,
                    },
                    pixels: [100, 110, 120, 255].repeat(100 * 200),
                }),
                extent: Rect {
                    left: 0,
                    top: 0,
                    right: 400,
                    bottom: 2000,
                },
                visible: Rect {
                    left: 0,
                    top: 1200,
                    right: 400,
                    bottom: 2000,
                },
                body: None,
                current: Rect {
                    left: 0,
                    top: 1600,
                    right: 400,
                    bottom: 2000,
                },
            };
            let drawn = preview(&p, dpi, blue, green).unwrap();
            let t = (2. * dpi).round() as usize;
            let stride = 100 + 2 * t;
            let pixels = drawn.data().as_chunks::<4>().0;
            assert_eq!(pixels[(t + 50) * stride + t + 50], [100, 110, 120, 255]);
            assert_eq!(pixels[(t + 100) * stride + t + 50], [30, 200, 50, 255]);
            assert!(
                p.image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == [100, 110, 120, 255])
            );
            let mut middle = p;
            middle.visible.bottom = 1800;
            middle.current = Rect::default();
            let drawn = preview(&middle, dpi, blue, green).unwrap();
            let pixels = drawn.data().as_chunks::<4>().0;
            let cx = stride / 2;
            assert_eq!(pixels[2 * t * stride + cx], [20, 80, 240, 255]);
            assert_eq!(pixels[(200 - t) * stride + cx], [20, 80, 240, 255]);
            assert_eq!(pixels[(200 - t) * stride + cx - 5], [100, 110, 120, 255]);
        }
    }
}
