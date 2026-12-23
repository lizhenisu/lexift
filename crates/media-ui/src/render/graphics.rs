//! Painted geometry and hit targets share the bounds produced by layout.
//! Pixel literals here describe physical one-pixel guides, not control sizes.
use super::*;

// Keep the middle of a tiny crop visible and movable. A grip may sit just
// outside the image edge, within the regular pointer hit area.
fn grip_centers(
    start: Pixels,
    end: Pixels,
    radius: Pixels,
) -> impl Iterator<Item = (bool, Pixels)> {
    let span = end - start;
    let outward = ((radius * 4. - span) / 2.).max(px(0.));
    let middle = (span >= radius * 6.).then_some((true, (start + end) / 2.));
    [(false, start - outward)]
        .into_iter()
        .chain(middle)
        .chain([(false, end + outward)])
}

fn show_crop(
    w: &mut Window,
    area: Bounds<Pixels>,
    crop: FrameCrop,
    width: u32,
    theme: (Hsla, Hsla),
) {
    let step = area.size.width / width as f32;
    let (x, y) = (area.origin.x, area.origin.y);
    let (left, top, right, bottom) = (
        x + step * crop.left as f32,
        y + step * crop.top as f32,
        x + step * crop.right as f32,
        y + step * crop.bottom as f32,
    );
    let (max_x, max_y) = (x + area.size.width, y + area.size.height);
    for (x, y, x2, y2) in [
        (x, y, left, max_y),
        (right, y, max_x, max_y),
        (left, y, right, top),
        (left, bottom, right, max_y),
    ] {
        if x2 > x && y2 > y {
            w.paint_quad(fill(
                Bounds::new(point(x, y), size(x2 - x, y2 - y)),
                black().opacity(0.58),
            ));
        }
    }
    let selected = Bounds::new(point(left, top), size(right - left, bottom - top));
    w.paint_quad(outline(selected, theme.1, BorderStyle::Solid));
    let radius = ((right - left).min(bottom - top) * 0.2)
        .max(px(1.75 / w.scale_factor()))
        .min(w.rem_size() * 0.26);
    for (middle_x, a) in grip_centers(left, right, radius) {
        for (middle_y, b) in grip_centers(top, bottom, radius) {
            if middle_x && middle_y {
                continue;
            }
            let grip = Bounds::new(
                point(a - radius, b - radius),
                size(radius * 2., radius * 2.),
            );
            w.paint_quad(fill(grip, theme.1).corner_radii(radius));
            w.paint_quad(outline(grip, theme.0, BorderStyle::Solid).corner_radii(radius));
        }
    }
}

impl Editor {
    pub(super) fn screen(&self, cx: &mut Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        let stage = self.stage.clone();
        let frame = self
            .picture
            .as_ref()
            .map(|f| (f.request, f.ticket, f.image.clone(), f.size));
        let width = self.info.width;
        let crop = self.draft.filter(|_| !self.waiting);
        let paper = (cx.theme().primary, cx.theme().primary_foreground);
        canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                let Some((request, ticket, image, (width_px, height_px))) = frame else {
                    return;
                };
                let area = interaction::fit(bounds, width_px, height_px);
                stage.set(area);
                let ok = w
                    .paint_image(area, area, Corners::default(), image, 0, false)
                    .is_ok();
                if let Some(ticket) = ticket {
                    w.on_next_frame(move |_, cx| {
                        let _ = owner.update(cx, |this, cx| this.painted(request, ticket, ok, cx));
                    })
                }
                if let Some(crop) = crop {
                    show_crop(w, area, crop, width, paper)
                }
            },
        )
        .absolute()
        .size_full()
        .into_any_element()
    }
    pub(super) fn timeline(&self, short: bool, cx: &mut Context<Self>) -> AnyElement {
        let length = self.info.frames;
        let position = self.current.index;
        let range = self.range();
        let active = self.handle;
        let track = self.track.clone();
        let primary = cx.theme().primary;
        let outline_color = cx.theme().primary_foreground;
        let muted = cx.theme().muted;
        let series = self
            .thumbs
            .as_ref()
            .map(|s| s.images.clone())
            .unwrap_or_default();
        let lang = cx.global::<Appearance>().language();
        div()
            .id("video-timeline")
            .test_support()
            .accessibility_id("video-timeline")
            .role(Role::Group)
            .aria_label(lang.text("片段时间轴", "Video timeline"))
            .w_full()
            .relative()
            .flex_none()
            .h(if short { rems(2.6) } else { rems(4.) })
            .when(self.preview_error.is_none(), |track| {
                track
                    .cursor_ew_resize()
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::track_down))
            })
            .when(self.preview_error.is_some(), |track| track.opacity(0.42))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let rem = w.rem_size();
                        let tab = rem * 0.88;
                        let one = px(1. / w.scale_factor());
                        let top = bounds.origin.y + rem * 0.55;
                        let h = bounds.size.height - rem * 0.55;
                        let side = tab + one;
                        let start = bounds.origin.x + side;
                        let width = (bounds.size.width - side * 2.).max(one);
                        let area = Bounds::new(point(start, top), size(width, h));
                        track.set(area);
                        let at = |i: u64| start + width * (i as f64 / length as f64) as f32;
                        let (a, b, x) = (at(range.start), at(range.end), at(position));
                        let column = |x, dx| Bounds::new(point(x, top), size(dx, h));
                        w.paint_quad(fill(area, muted));
                        if !series.is_empty() {
                            let count = (width.as_f32() / (h.as_f32().max(1.) * 1.64))
                                .round()
                                .clamp(2., 24.) as usize;
                            let step = width / count as f32;
                            for i in 0..count {
                                let index =
                                    (i * (series.len() - 1) + (count - 1) / 2) / (count - 1);
                                let image = series[index].clone();
                                let thumb = column(start + step * i as f32, step);
                                let dimensions = image.size(0);
                                let factor = (step.as_f32() / dimensions.width.0 as f32)
                                    .max(h.as_f32() / dimensions.height.0 as f32);
                                let w_px = px(factor * dimensions.width.0 as f32);
                                let h_px = px(factor * dimensions.height.0 as f32);
                                let content = Bounds::new(
                                    thumb.origin + point((step - w_px) / 2., (h - h_px) / 2.),
                                    size(w_px, h_px),
                                );
                                let _ = w.paint_image(
                                    thumb,
                                    content,
                                    Corners::default(),
                                    image,
                                    0,
                                    false,
                                );
                            }
                        }
                        for (x, wid) in [(start, a - start), (b, start + width - b)] {
                            if wid > px(0.) {
                                w.paint_quad(fill(column(x, wid), black().opacity(0.60)));
                            }
                        }
                        w.paint_quad(outline(
                            column(a, (b - a).max(one)),
                            primary,
                            BorderStyle::Solid,
                        ));
                        for (handle, x) in [(Handle::Start, a - tab), (Handle::End, b)] {
                            let grip = column(x, tab);
                            let inset = if active == handle { one } else { one * 2. };
                            w.paint_quad(fill(grip, primary).corner_radii(rem * 0.18));
                            let line = Bounds::new(
                                point(x + tab * 0.5 - inset * 0.5, top + h * 0.33),
                                size(inset, h * 0.34),
                            );
                            w.paint_quad(fill(line, outline_color).corner_radii(one));
                        }
                        let line = Bounds::new(
                            point(x - one, bounds.origin.y),
                            size(one * 2., bounds.size.height),
                        );
                        w.paint_quad(fill(line.dilate(one), black().opacity(0.65)));
                        w.paint_quad(fill(line, white()));
                        let grip = Bounds::new(
                            point(x - rem * 0.31, bounds.origin.y),
                            size(rem * 0.62, rem * 0.52),
                        );
                        w.paint_quad(fill(grip, primary).corner_radii(rem * 0.15));
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{grip_centers, px};

    #[test]
    fn minimum_selection_keeps_grips_separate_and_the_center_open() {
        for span in [1., 2., 4., 8., 12., 16., 32., 160.] {
            let radius = px((span * 0.2_f32).clamp(1.75, 4.16));
            let points = grip_centers(px(-4.), px(span - 4.), radius).collect::<Vec<_>>();
            assert_eq!(points.len(), if span < 32. { 2 } else { 3 });
            assert!(points.windows(2).all(|p| p[1].1 - p[0].1 > radius * 2.));
            assert!(points[0].1 >= px(-11.));
            assert!(points.last().unwrap().1 <= px(span + 3.));
        }
    }
}
