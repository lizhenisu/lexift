use gpui_kit::{component::ActiveTheme, *};

// Align integer steps at both 100% and 125% DPI and bound the draw count
// to one base and at most half of 64 × 64 squares on very large screens.
fn checker_step(width: f32, height: f32) -> f32 {
    ((width.max(height) / 256.).ceil() * 4.).max(12.)
}

fn image_bounds(bounds: Bounds<Pixels>, contain: Option<[u32; 2]>) -> Option<Bounds<Pixels>> {
    if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
        return None;
    }
    match contain {
        Some([0, _] | [_, 0]) => None,
        Some([w, h]) => Some(ObjectFit::Contain.get_bounds(bounds, size(w.into(), h.into()))),
        None => Some(bounds),
    }
}

/// Paint behind a transparent bitmap in a relative parent. Pass its pixel
/// dimensions for ObjectFit::Contain, or None when the image fills the frame.
/// No extra texture is allocated and letterboxing keeps the original surface.
pub fn transparency_grid(contain: Option<[u32; 2]>, cx: &App) -> impl IntoElement + use<> {
    let base = cx.theme().background;
    let tile = cx.theme().border;
    canvas(
        |_, _, _| (),
        move |area, _, window, _| {
            let Some(bounds) = image_bounds(area, contain) else {
                return;
            };
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            let step = checker_step(width, height);
            let rows = (height / step).ceil() as usize;
            let columns = (width / step).ceil() as usize;
            window.paint_quad(fill(bounds, base));
            for row in 0..rows {
                let y = row as f32 * step;
                for column in ((row % 2)..columns).step_by(2) {
                    let x = column as f32 * step;
                    let origin = bounds.origin + point(px(x), px(y));
                    let extent = size(px(step.min(width - x)), px(step.min(height - y)));
                    window.paint_quad(fill(Bounds::new(origin, extent), tile));
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::{checker_step, image_bounds};
    use gpui_kit::{Bounds, point, px, size};

    #[test]
    fn paint_count_is_bounded_and_steps_are_aligned() {
        for (w, h) in [(440., 264.), (1., 10240.), (7680., 4320.), (32768., 32768.)] {
            let step = checker_step(w, h);
            assert_eq!(step % 4., 0.);
            assert!(step >= 12. && (w / step).ceil() * (h / step).ceil() <= 4096.);
        }
    }

    #[test]
    fn grid_follows_the_bitmap_and_skips_empty_frames() {
        let area = Bounds::new(point(px(12.), px(8.)), size(px(400.), px(300.)));
        assert_eq!(image_bounds(area, None), Some(area));
        assert_eq!(image_bounds(area, Some([0, 40])), None);
        assert_eq!(image_bounds(Bounds::default(), Some([400, 300])), None);
        assert_eq!(
            image_bounds(area, Some([200, 100])),
            Some(Bounds::new(
                point(px(12.), px(58.)),
                size(px(400.), px(200.))
            ))
        );
        assert_eq!(
            image_bounds(area, Some([100, 200])),
            Some(Bounds::new(
                point(px(137.), px(8.)),
                size(px(150.), px(300.))
            ))
        );
    }
}
