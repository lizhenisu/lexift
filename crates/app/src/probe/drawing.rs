//! Diagnostic raster marks have specified colors and logical coordinates. The
//! native runner independently samples their physical locations on each display.
use gpui_kit::*;
use serde_json::{Value, json};
use std::{sync::Arc, time::Instant};

/// A decoded 640×360 BGRA frame. The scanner reads its number from the
/// desktop, independently of the text and stroke drawn by GPUI.
pub(super) fn raster(number: u32) -> Arc<RenderImage> {
    let mut bitmap = image::RgbaImage::new(640, 360);
    for (x, y, pixel) in bitmap.enumerate_pixels_mut() {
        if (184..408).contains(&x) && (24..72).contains(&y) && (x - 184) % 28 < 24 {
            let level = if number & (1 << ((x - 184) / 28)) != 0 {
                255
            } else {
                0
            };
            *pixel = image::Rgba([level, level, level, 255]);
        } else if (280..340).contains(&y) && (16..592).contains(&x) {
            // A moving bar on a non-gray field also detects channel swaps.
            *pixel = if x.abs_diff(16 + 2 * number) < 12 {
                image::Rgba([42, 180, 240, 255])
            } else {
                image::Rgba([90, 50, 24, 255])
            };
        }
    }
    Arc::new(RenderImage::new([image::Frame::new(bitmap)]))
}

#[derive(Default)]
pub(super) struct Ink {
    down: u32,
    up: u32,
    wheel: u32,
    drawing: bool,
    points: Vec<Point<Pixels>>,
    epoch: u64,
    number: u32,
    limit: u32,
    start: Option<Instant>,
    times: Vec<u64>,
    frame: Option<Arc<RenderImage>>,
}

impl Ink {
    pub(super) fn begin(&mut self, point: Point<Pixels>) {
        self.down += 1;
        self.points.clear();
        self.drawing = true;
        self.push(point);
    }
    pub(super) fn push(&mut self, point: Point<Pixels>) -> bool {
        if self.drawing && self.points.len() < 4096 && self.points.last() != Some(&point) {
            self.points.push(point);
            true
        } else {
            false
        }
    }
    pub(super) fn finish(&mut self, point: Point<Pixels>) {
        self.push(point);
        self.up += 1;
        self.drawing = false;
    }
    pub(super) fn scroll(&mut self) {
        self.wheel += 1;
    }
    pub(super) fn status(&self) -> Value {
        let coordinates = |p: &Point<Pixels>| [p.x.as_f32(), p.y.as_f32()];
        json!({
            "down":self.down,"up":self.up,"wheel":self.wheel,
            "points":self.points.len(),"first":self.points.first().map(coordinates),
            "last":self.points.last().map(coordinates),"number":self.number,"times_us":self.times,
        })
    }
    pub(super) fn number(&self) -> u32 {
        self.number
    }
    pub(super) fn start(&mut self, count: u32) -> u64 {
        self.epoch += 1;
        self.limit = count;
        self.number = 0;
        self.times.clear();
        self.start = Some(Instant::now());
        self.epoch
    }
    pub(super) fn show_frame(&mut self, frame: Arc<RenderImage>, window: &mut Window) -> bool {
        if let Some(previous) = self.frame.replace(frame)
            && window.drop_image(previous).is_err()
        {
            return false;
        }
        true
    }
    pub(super) fn ended(&self) -> bool {
        self.number >= self.limit
    }
    pub(super) fn advance(&mut self, epoch: u64) -> bool {
        if self.epoch != epoch || self.ended() {
            return false;
        }
        self.number += 1;
        self.times
            .push(self.start.expect("started").elapsed().as_micros() as u64);
        true
    }
    pub(super) fn canvas(&self) -> impl IntoElement + use<> {
        let points = self.points.clone();
        let number = self.number;
        let frame = self.frame.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let pixel = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
                let mut patch = |x, y, w, h, color: Hsla| {
                    window.paint_quad(fill(Bounds::new(pixel(x, y), size(px(w), px(h))), color));
                };
                patch(16., 16., 64., 64., rgb(0x9a33dd).into());
                patch(96., 16., 64., 64., rgba(0xee662280).into());
                if let Some(frame) = frame {
                    let rect = Bounds::new(bounds.origin, size(px(640.), px(360.)));
                    if window
                        .paint_image(rect, rect, Corners::default(), frame, 0, false)
                        .is_err()
                    {
                        return;
                    }
                } else {
                    for bit in 0..8 {
                        patch(184. + bit as f32 * 28., 24., 24., 48., rgb(0x000000).into());
                    }
                }
                if number > 0 {
                    let mut stroke = PathBuilder::stroke(px(5.));
                    stroke.move_to(pixel(32., 120.));
                    for x in 1..=number {
                        stroke.line_to(pixel(
                            32. + x as f32 * 2.,
                            120. + (x as f32 * 0.15).sin() * 20.,
                        ));
                    }
                    if let Ok(path) = stroke.build() {
                        window.paint_path(path, rgb(0x16bc8c));
                    }
                }
                if let Some((head, tail)) = points.split_first()
                    && !tail.is_empty()
                {
                    let mut stroke = PathBuilder::stroke(px(6.));
                    stroke.move_to(*head);
                    for point in tail {
                        stroke.line_to(*point);
                    }
                    if let Ok(path) = stroke.build() {
                        window.paint_path(path, rgb(0xd91f44));
                    }
                }
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::Ink;
    #[test]
    fn replaced_frame_callbacks_do_not_advance_the_new_sequence() {
        let mut ink = Ink::default();
        let old = ink.start(4);
        let current = ink.start(1);
        assert!(!ink.advance(old));
        assert_eq!(ink.number(), 0);
        assert!(ink.advance(current));
        assert!(ink.ended());
        assert!(!ink.advance(current));
        assert_eq!(ink.number(), 1);
    }
}
