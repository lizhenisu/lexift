//! Pointer geometry stays in original physical frame space. No scaled
//! rectangle is ever reused as an encoder crop.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Handle {
    Start,
    Position,
    End,
}
impl Handle {
    pub(super) fn at(self, range: Range, pointer: u64) -> (Range, u64) {
        match self {
            Self::Position => (range, pointer.clamp(range.start, range.end - 1)),
            Self::Start => {
                let start = pointer.min(range.end - 1);
                (Range { start, ..range }, start)
            }
            Self::End => {
                let end = pointer.max(range.start + 1);
                (Range { end, ..range }, end - 1)
            }
        }
    }
}
#[derive(Clone, Copy, Debug)]
enum Axis {
    Move,
    Start,
    End,
    Draw,
}
fn pick(p: f32, start: f32, end: f32, grip: f32) -> Axis {
    // The visual handle may be wider than a 16 px crop on a scaled-down
    // preview. Leave its middle half available to move, retaining the full
    // outside hit target for edges and corners.
    let inside = p > start && p < end;
    let reach = if inside {
        grip.min((end - start) / 4.)
    } else {
        grip
    };
    if (p - start).abs().min((p - end).abs()) <= reach {
        if (p - start).abs() <= (p - end).abs() {
            Axis::Start
        } else {
            Axis::End
        }
    } else if inside {
        Axis::Move
    } else {
        Axis::Draw
    }
}
fn adjust(kind: Axis, start: u32, end: u32, origin: f32, point: f32, full: u32) -> (u32, u32) {
    // Inclusive start, exclusive end, aligned to whole 2-by-2 chroma cells.
    let align = |n: f32| ((n / 2.).round().clamp(0., (full / 2) as f32) as u32) * 2;
    match kind {
        Axis::Start => (align(point).min(end - 16), end),
        Axis::End => (start, align(point).max(start + 16)),
        Axis::Move => {
            let size = end - start;
            let new = align(start as f32 + point - origin).min(full - size);
            (new, new + size)
        }
        Axis::Draw => {
            let left = align(origin.min(point)).min(full - 16);
            let right = align(origin.max(point)).max(left + 16);
            if point < origin && right - left == 16 {
                let right = align(origin).max(16);
                (right - 16, right)
            } else {
                (left, right)
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CropDrag {
    original: FrameCrop,
    x: Axis,
    y: Axis,
    origin: (f32, f32),
}
impl CropDrag {
    pub(super) fn new(crop: FrameCrop, relative: (f32, f32), grip: f32) -> Self {
        let (x, y) = relative;
        let ax = pick(x, crop.left as f32, crop.right as f32, grip);
        let ay = pick(y, crop.top as f32, crop.bottom as f32, grip);
        let (x, y) = if matches!(ax, Axis::Draw) || matches!(ay, Axis::Draw) {
            (Axis::Draw, Axis::Draw)
        } else {
            (ax, ay)
        };
        Self {
            original: crop,
            x,
            y,
            origin: relative,
        }
    }
    pub(super) fn at(&self, relative: (f32, f32), size: (u32, u32)) -> FrameCrop {
        let original = self.original;
        if relative == self.origin {
            return original;
        }
        // The entire uncropped picture cannot move. Dragging its interior
        // starts a fresh rectangle. Once cropped the interior moves that crop.
        let drawing = original == FrameCrop::full(size.0, size.1)
            && matches!((self.x, self.y), (Axis::Move, Axis::Move));
        let (left, right) = adjust(
            if drawing { Axis::Draw } else { self.x },
            original.left,
            original.right,
            self.origin.0,
            relative.0,
            size.0,
        );
        let (top, bottom) = adjust(
            if drawing { Axis::Draw } else { self.y },
            original.top,
            original.bottom,
            self.origin.1,
            relative.1,
            size.1,
        );
        let (left, right) = if matches!(self.x, Axis::Move) && !matches!(self.y, Axis::Move) {
            (original.left, original.right)
        } else {
            (left, right)
        };
        let (top, bottom) = if matches!(self.y, Axis::Move) && !matches!(self.x, Axis::Move) {
            (original.top, original.bottom)
        } else {
            (top, bottom)
        };
        FrameCrop {
            left,
            top,
            right,
            bottom,
        }
    }
    pub(super) fn origin(self) -> FrameCrop {
        self.original
    }
}
pub(super) fn fit(area: Bounds<Pixels>, width: u32, height: u32) -> Bounds<Pixels> {
    let factor =
        (area.size.width.as_f32() / width as f32).min(area.size.height.as_f32() / height as f32);
    let size = size(px(width as f32 * factor), px(height as f32 * factor));
    Bounds::new(
        area.origin
            + point(
                (area.size.width - size.width) / 2.,
                (area.size.height - size.height) / 2.,
            ),
        size,
    )
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Drag {
    Trim {
        handle: Handle,
        previous_handle: Handle,
        original: View,
        draft: Range,
        offset: Pixels,
    },
    Crop(CropDrag),
}
pub(super) fn time(frame: u64, fps: u32) -> String {
    let millis = Range::time(frame, fps).as_millis();
    if millis >= 3_600_000 {
        format!(
            "{}:{:02}:{:02}.{:03}",
            millis / 3_600_000,
            millis / 60_000 % 60,
            millis / 1000 % 60,
            millis % 1000
        )
    } else {
        format!(
            "{:02}:{:02}.{:03}",
            millis / 60_000,
            millis / 1000 % 60,
            millis % 1000
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{CropDrag, FrameCrop, Handle, Range, time};
    #[test]
    fn cursor_and_handles_keep_half_open_position() {
        for len in [1, 2, 400, 36003, u64::MAX] {
            let source = Range::full(len);
            for pointer in [0, 1.min(len), len / 2, len - 1, len] {
                for handle in [Handle::Start, Handle::Position, Handle::End] {
                    let (r, index) = handle.at(source, pointer);
                    assert!(r.valid(len));
                    assert!((r.start..r.end).contains(&index));
                }
            }
        }
        let range = Range { start: 17, end: 28 };
        assert_eq!(Handle::End.at(range, 0), (Range { start: 17, end: 18 }, 17));
        assert_eq!(
            Handle::Start.at(range, 440),
            (Range { start: 27, end: 28 }, 27)
        );
        assert_eq!(Handle::Position.at(range, 33), (range, 27));
    }
    #[test]
    fn crop_edges_move_reverse_drag_and_cancel() {
        let full = FrameCrop::full(1920, 1080);
        let gesture = CropDrag::new(full, (420., 380.), 9.);
        assert_eq!(gesture.at((420., 380.), full.size()), full);
        assert_eq!(
            gesture.at((80., 120.), full.size()),
            FrameCrop {
                left: 80,
                top: 120,
                right: 420,
                bottom: 380
            }
        );
        let crop = FrameCrop {
            left: 12,
            top: 24,
            right: 120,
            bottom: 100,
        };
        for x in [0., 12., 56., 120., 140.] {
            for y in [0., 24., 52., 100., 125.] {
                let gesture = CropDrag::new(crop, (x, y), 6.);
                for n in -20..230 {
                    let next = gesture.at((n as f32 * 1.5, 187. - n as f32), (160, 128));
                    assert!(next.valid(160, 128));
                    assert_eq!(gesture.origin(), crop);
                }
            }
        }
        let move_by = CropDrag::new(crop, (50., 60.), 4.);
        let out = move_by.at((300., 290.), (160, 128));
        assert_eq!(out.size(), crop.size());
        assert_eq!((out.right, out.bottom), (160, 128));
        let edge = CropDrag::new(crop, (12., 70.), 4.).at((110., 3.), (160, 128));
        assert_eq!(edge, FrameCrop { left: 104, ..crop });
    }
    #[test]
    fn smallest_crop_still_has_a_move_target_when_the_preview_is_scaled_down() {
        let crop = FrameCrop {
            left: 48,
            top: 32,
            right: 64,
            bottom: 48,
        };
        let drag = CropDrag::new(crop, (56., 40.), 36.);
        assert_eq!(
            drag.at((108., 88.), (3840, 2160)),
            FrameCrop {
                left: 100,
                top: 80,
                right: 116,
                bottom: 96
            }
        );
        let edge = CropDrag::new(crop, (63., 40.), 36.);
        assert_eq!(
            edge.at((111., 500.), (3840, 2160)),
            FrameCrop { right: 112, ..crop }
        );
        let outside = CropDrag::new(crop, (20., 40.), 36.);
        assert_eq!(
            outside.at((9., 500.), (3840, 2160)),
            FrameCrop { left: 10, ..crop }
        );
    }
    #[test]
    fn long_clock_includes_hours() {
        assert_eq!(time(60 * 3601, 60), "1:00:01.000");
        assert_eq!(time(1, 30), "00:00.033");
    }
}
