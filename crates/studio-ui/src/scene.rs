//! Physical selection overlay. The guide and sampled colors never enter the
//! frozen document, the OCR frame, or the export buffers.
use super::*;
use lexift_capture::{Mask, PixelSample};
use lexift_screen_ui::Surface;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) struct Space {
    pub bounds: Rect,
    pub scale: f32,
}
impl Space {
    pub fn position(self, p: Physical) -> Point<Pixels> {
        point(
            px((p.x - self.bounds.left) as f32 / self.scale),
            px((p.y - self.bounds.top) as f32 / self.scale),
        )
    }
    pub fn physical(self, p: Point<Pixels>) -> Physical {
        Physical {
            x: self
                .bounds
                .left
                .saturating_add((p.x.as_f32() * self.scale).round() as i32),
            y: self
                .bounds
                .top
                .saturating_add((p.y.as_f32() * self.scale).round() as i32),
        }
    }
    pub fn area(self, r: Rect) -> Bounds<Pixels> {
        Bounds::new(
            self.position(Physical {
                x: r.left,
                y: r.top,
            }),
            size(
                px(r.width() as f32 / self.scale),
                px(r.height() as f32 / self.scale),
            ),
        )
    }
}

/// Compute disjoint dark spans without overlaying the selected pixels or
/// repainting a whole background image for every contour segment.
fn gaps(screen: Rect, parts: &[Rect]) -> Vec<Rect> {
    let mut changes = Vec::new();
    for &part in parts {
        if let Some(r) = part.intersection(screen) {
            changes.push((r.top, r.left, r.right, 1i32));
            changes.push((r.bottom, r.left, r.right, -1i32));
        }
    }
    changes.sort_unstable();
    let mut output = Vec::new();
    let mut last = screen.top;
    let mut edges = BTreeMap::new();
    for (y, left, right, op) in changes.into_iter().chain([(screen.bottom, 0, 0, 0)]) {
        if y > last {
            let mut x = screen.left;
            let mut depth = 0;
            for (&at, delta) in &edges {
                if depth == 0 && at > x {
                    output.push(Rect::new(x, last, at, y));
                }
                depth += *delta;
                x = at;
            }
            if x < screen.right {
                output.push(Rect::new(x, last, screen.right, y));
            }
            last = y;
        }
        for (x, v) in [(left, op), (right, -op)] {
            let value = edges.entry(x).or_insert(0i32);
            *value += v;
            if *value == 0 {
                edges.remove(&x);
            }
        }
    }
    output
}

pub(super) struct Paint {
    pub surface: Surface,
    pub pointer: Physical,
    pub guides: bool,
    pub rect: Option<Rect>,
    pub additional: Vec<Rect>,
    pub mask: Option<Arc<Mask>>,
    pub trace: Vec<Physical>,
    pub handles: bool,
    pub edge: Hsla,
    pub scale: f32,
    pub cursor: Option<Arc<RenderImage>>,
    pub cursor_bounds: Option<Rect>,
}
impl Paint {
    pub fn render(self, bounds: Bounds<Pixels>, w: &mut Window) {
        self.surface.paint(bounds, w);
        let s = Space {
            bounds: self.surface.bounds(),
            scale: self.scale,
        };
        if let (Some(image), Some(b)) = (self.cursor, self.cursor_bounds) {
            let area = s.area(b);
            let _ = w.paint_image(area, area, Corners::default(), image, 0, false);
        }
        let shade = |r: Rect, alpha: u8, w: &mut Window| {
            if alpha != 0 {
                w.paint_quad(fill(s.area(r), rgba(0x10102800 | u32::from(alpha))));
            }
        };
        let mut regions = self.additional;
        for r in &regions {
            if r.intersection(s.bounds).is_some() {
                w.paint_quad(outline(
                    s.area(*r).dilate(px(1.)),
                    rgba(0xffffffdc),
                    BorderStyle::Solid,
                ));
            }
        }
        if let Some(r) = self.rect {
            regions.push(r)
        }
        let parts = self
            .mask
            .as_deref()
            .map_or(regions.as_slice(), |mask| mask.as_ref());
        for cut in gaps(s.bounds, parts) {
            shade(cut, 108, w);
        }
        if let Some(mask) = &self.mask {
            for (part, coverage) in mask.partial_coverage() {
                if let Some(r) = s.bounds.intersection(part) {
                    shade(r, ((255 - u32::from(coverage)) * 108 / 255) as u8, w);
                }
            }
            if let Some(edges) = mask.outline_edges() {
                let xy = |(x, y): (f64, f64)| {
                    point(
                        px((x as f32 - s.bounds.left as f32) / s.scale),
                        px((y as f32 - s.bounds.top as f32) / s.scale),
                    )
                };
                let mut path = PathBuilder::stroke(px(1.3));
                for (a, b) in edges {
                    path.move_to(xy(a));
                    path.line_to(xy(b));
                }
                if let Ok(line) = path.build() {
                    w.paint_path(line, self.edge);
                }
            }
        }
        let endpoint = |center: Point<Pixels>, radius: f32, w: &mut Window| {
            let d = px(radius);
            let area = Bounds::new(center - point(d, d), size(d * 2., d * 2.));
            w.paint_quad(fill(area, rgb(0xffffff)).corner_radii(d));
            w.paint_quad(outline(area, self.edge, BorderStyle::Solid).corner_radii(d));
        };
        if let Some(r) = self.rect
            && r.intersection(s.bounds).is_some()
        {
            let area = s.area(r);
            // Keep the selection frame outside its exported physical pixels.
            w.paint_quad(outline(area.dilate(px(1.)), self.edge, BorderStyle::Solid));
            if self.handles {
                for at in [
                    area.origin,
                    area.top_right(),
                    area.bottom_left(),
                    area.bottom_right(),
                ] {
                    endpoint(at, 4., w);
                }
                if area.size.height > px(43.) {
                    for x in [area.left(), area.right()] {
                        endpoint(point(x, area.center().y), 3., w);
                    }
                }
                if area.size.width > px(43.) {
                    for y in [area.top(), area.bottom()] {
                        endpoint(point(area.center().x, y), 3., w);
                    }
                }
            }
        }
        if let Some(first) = self.trace.first() {
            let mut builder = PathBuilder::stroke(px(1.6));
            builder.move_to(s.position(*first));
            for &p in &self.trace[1..] {
                builder.line_to(s.position(p));
            }
            builder.line_to(s.position(self.pointer));
            if let Ok(path) = builder.build() {
                w.paint_path(path, self.edge);
            }
            if self.trace.len() < 256 {
                for &p in &self.trace {
                    endpoint(s.position(p), 3., w);
                }
            }
        }
        if self.guides {
            let p = s.position(self.pointer);
            let full = s.area(s.bounds);
            let one = px(1. / s.scale);
            if self.pointer.x >= s.bounds.left && self.pointer.x < s.bounds.right {
                w.paint_quad(fill(
                    Bounds::new(point(p.x, px(0.)), size(one, full.size.height)),
                    rgba(0xffffff99),
                ));
            }
            if self.pointer.y >= s.bounds.top && self.pointer.y < s.bounds.bottom {
                w.paint_quad(fill(
                    Bounds::new(point(px(0.), p.y), size(full.size.width, one)),
                    rgba(0xffffff99),
                ));
            }
        }
    }
}

pub(super) fn grid(sample: PixelSample, edge: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let unit = area.size.width / 15.;
            for (i, pixel) in sample.grid.into_iter().enumerate() {
                let bounds = Bounds::new(
                    area.origin + point(unit * (i % 15) as f32, unit * (i / 15) as f32),
                    size(unit, unit),
                );
                let color = match pixel {
                    Some(lexift_capture::Rgb(r, g, b)) => rgb(u32::from_be_bytes([0, r, g, b])),
                    None => rgba(0x88888866),
                };
                window.paint_quad(fill(bounds, color));
                if i == 67 {
                    window.paint_quad(outline(bounds, edge, BorderStyle::Solid));
                }
            }
        },
    )
    .w(px(165.))
    .h(px(99.))
}

pub(super) fn pointer_image(board: &Board) -> Option<(Rect, Arc<RenderImage>)> {
    let cursor = board.cursor.as_ref()?;
    let source = board.selection.frozen();
    let bounds = cursor.clip_to(source.bounds())?;
    let mut shot = source.crop(bounds).ok()?;
    cursor.paint(bounds, &mut shot.pixels);
    for px in shot.pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2)
    }
    let rgba = image::RgbaImage::from_raw(shot.width(), shot.height(), shot.pixels)?;
    Some((
        bounds,
        Arc::new(RenderImage::new([image::Frame::new(rgba)])),
    ))
}

#[cfg(test)]
mod tests {
    use super::{Physical, Rect, gaps};
    #[test]
    fn screen_shading_is_disjoint_across_negative_origins_holes_and_overlaps() {
        let screen = Rect::new(-30, -2, 18, 23);
        let parts = [
            Rect::new(-40, -6, -10, 5),
            Rect::new(-11, 4, 11, 18),
            Rect::new(-20, 8, -1, 20),
            Rect::new(-1, 22, 22, 27),
        ];
        let shade = gaps(screen, &parts);
        for y in screen.top..screen.bottom {
            for x in screen.left..screen.right {
                let p = Physical { x, y };
                let covered = parts.iter().any(|r| r.contains(p));
                assert_eq!(
                    shade.iter().filter(|r| r.contains(p)).count(),
                    usize::from(!covered)
                );
            }
        }
    }
}
