//! Immutable cursor pixels associated with a single physical desktop frame.
use super::geometry::Rect;
use crate::Raster;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pixels {
    /// Premultiplied RGBA.
    Alpha(Vec<u8>),
    /// One AND byte per pixel and three packed RGB XOR bytes per pixel.
    Raster { and: Vec<u8>, xor: Vec<u8> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub bounds: Rect,
    /// Absolute hotspot in physical desktop coordinates captured with the cursor.
    pub hotspot: super::geometry::Point,
    pub pixels: Pixels,
}

impl Cursor {
    /// One native icon may contain two stacked mask planes, each at most
    /// this large. Never use unvalidated dimensions as pixel offsets.
    pub const MAX_SIDE: i32 = 512;

    fn source_width(&self) -> Option<usize> {
        let w = self.bounds.right.checked_sub(self.bounds.left)?;
        let h = self.bounds.bottom.checked_sub(self.bounds.top)?;
        if !(1..=Self::MAX_SIDE).contains(&w) || !(1..=Self::MAX_SIDE).contains(&h) {
            return None;
        }
        let n = (w * h) as usize;
        let valid = match &self.pixels {
            Pixels::Alpha(colors) => colors.len() == n * 4,
            Pixels::Raster { and, xor } => and.len() == n && xor.len() == n * 3,
        };
        valid.then_some(w as usize)
    }

    pub fn intersects(&self, bounds: Rect) -> bool {
        let (Some(overlap), Some(width)) = (self.clip_to(bounds), self.source_width()) else {
            return false;
        };
        (overlap.top..overlap.bottom).any(|y| {
            (overlap.left..overlap.right).any(|x| {
                let i = (y - self.bounds.top) as usize * width + (x - self.bounds.left) as usize;
                match &self.pixels {
                    Pixels::Alpha(pixels) => pixels.get(i * 4 + 3).is_some_and(|&alpha| alpha != 0),
                    Pixels::Raster { and, xor } => {
                        and.get(i).is_some_and(|&mask| mask != 255)
                            || xor.get(i * 3..i * 3 + 3).is_some_and(|p| p != [0, 0, 0])
                    }
                }
            })
        })
    }

    pub fn clip_to(&self, bounds: Rect) -> Option<Rect> {
        self.bounds.intersection(bounds)
    }

    /// Composite only the intersecting rectangle, in physical desktop coordinates.
    pub fn paint(&self, bounds: Rect, rgba: &mut [u8]) {
        self.compose::<false>(bounds, rgba);
    }

    /// Overlay one cursor on a tightly packed, opaque recording frame, after
    /// annotations. Physical coordinates are absolute. The fourth byte of a
    /// desktop BGRA texture is ignored by the video converter and left intact.
    /// A malformed cursor or mismatched destination never produces a partial write.
    pub fn compose_bgra(&self, bounds: Rect, bgra: &mut [u8]) {
        self.compose::<true>(bounds, bgra);
    }

    fn compose<const BGRA: bool>(&self, bounds: Rect, pixels: &mut [u8]) {
        let (Some(overlap), Some(source_width)) = (self.clip_to(bounds), self.source_width())
        else {
            return;
        };
        if bounds.pixel_bytes().ok() != Some(pixels.len()) {
            return;
        }
        let target_width = bounds.width() as usize;
        let order: &[usize] = if BGRA { &[2, 1, 0] } else { &[0, 1, 2, 3] };
        let targets = pixels.as_chunks_mut::<4>().0;
        for y in overlap.top..overlap.bottom {
            for x in overlap.left..overlap.right {
                let src =
                    (y - self.bounds.top) as usize * source_width + (x - self.bounds.left) as usize;
                let dst = (y - bounds.top) as usize * target_width + (x - bounds.left) as usize;
                let pixel = &mut targets[dst];
                match &self.pixels {
                    Pixels::Alpha(colors) => {
                        let source = &colors[src * 4..src * 4 + 4];
                        if source[3] == 0 {
                            continue;
                        }
                        let inv = 255 - u16::from(source[3]);
                        for (dst, &channel) in pixel.iter_mut().zip(order) {
                            *dst = source[channel]
                                .saturating_add(((u16::from(*dst) * inv + 127) / 255) as u8);
                        }
                    }
                    // Only the screenshot pipeline uses alpha to designate holes.
                    Pixels::Raster { and, xor } if BGRA || pixel[3] == 255 => {
                        for (dst, &channel) in pixel.iter_mut().zip(&order[..3]) {
                            *dst = (*dst & and[src]) ^ xor[src * 3 + channel];
                        }
                    }
                    Pixels::Raster { .. } => {}
                }
            }
        }
    }

    /// Produce a bounded preview patch from the clean desktop for XOR cursors too.
    pub fn patches(&self, frames: &[Raster], mask: Option<&[Rect]>) -> Vec<Raster> {
        frames
            .iter()
            .filter_map(|frame| {
                let bounds = self.clip_to(frame.bounds)?;
                let mut image =
                    super::snapshot::crop_frames(std::slice::from_ref(frame), bounds).ok()?;
                self.paint(bounds, &mut image.pixels);
                if let Some(mask) = mask {
                    super::layers::clip_pixels(
                        &mut image.pixels,
                        bounds,
                        mask,
                        &std::sync::atomic::AtomicBool::new(false),
                    )
                    .ok()?;
                }
                Some(image)
            })
            .collect()
    }

    /// Apply cursor patches without writing into projection gaps or a mask's transparent pixels.
    pub fn paint_desktop(&self, image: &mut Raster, frames: &[Raster], mask: Option<&[Rect]>) {
        for patch in self.patches(frames, mask) {
            let Some(bounds) = image.bounds.intersection(patch.bounds) else {
                continue;
            };
            let dst_width = (image.bounds.right - image.bounds.left) as usize;
            let src_width = (patch.bounds.right - patch.bounds.left) as usize;
            for y in bounds.top..bounds.bottom {
                for x in bounds.left..bounds.right {
                    let src = ((y - patch.bounds.top) as usize * src_width
                        + (x - patch.bounds.left) as usize)
                        * 4;
                    let dst = ((y - image.bounds.top) as usize * dst_width
                        + (x - image.bounds.left) as usize)
                        * 4;
                    if patch.pixels[src + 3] != 0 && image.pixels[dst + 3] != 0 {
                        image.pixels[dst..dst + 4].copy_from_slice(&patch.pixels[src..src + 4]);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Point;

    fn rect(left: i32, right: i32) -> Rect {
        Rect {
            left,
            top: -1,
            right,
            bottom: 0,
        }
    }

    #[test]
    fn cursor_patches_respect_negative_coordinates_holes_and_display_coverage() {
        let cursor = Cursor {
            bounds: rect(-3, 2),
            hotspot: Point { x: -2, y: -1 },
            pixels: Pixels::Alpha(vec![
                0, 0, 0, 0, 64, 0, 16, 128, 255, 0, 0, 255, 0, 0, 255, 255, 0, 255, 0, 255,
            ]),
        };
        let frames = [
            Raster {
                bounds: rect(-3, -1),
                pixels: [80, 40, 20, 255].repeat(2),
            },
            Raster {
                bounds: rect(0, 2),
                pixels: [80, 40, 20, 255].repeat(2),
            },
        ];
        assert!(!cursor.intersects(rect(-3, -2)));
        assert!(cursor.intersects(rect(1, 2)));
        let mask = [rect(-3, -1), rect(1, 2)];
        let mut image = crate::layers::compose(&frames, &mask).unwrap();
        cursor.paint_desktop(&mut image, &frames, Some(&mask));
        assert_eq!(
            &image.pixels,
            &[
                80, 40, 20, 255, 104, 20, 26, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 255,
            ]
        );
        assert_eq!(cursor.patches(&frames, Some(&mask)).len(), 2);
    }

    #[test]
    fn legacy_inversion_uses_the_original_desktop_pixel() {
        let cursor = Cursor {
            bounds: rect(3, 5),
            hotspot: Point { x: 4, y: -1 },
            pixels: Pixels::Raster {
                and: vec![255, 0],
                xor: vec![255, 255, 255, 40, 60, 80],
            },
        };
        let mut pixels = [18, 40, 80, 255, 88, 99, 100, 255];
        cursor.paint(rect(3, 5), &mut pixels);
        assert_eq!(pixels, [237, 215, 175, 255, 40, 60, 80, 255]);
    }

    #[test]
    fn recording_blends_premultiplied_channels_at_every_edge_of_a_negative_region() {
        let region = Rect::new(-11, -8, -6, -4);
        let source = [
            [0, 0, 0, 0],
            [17, 33, 91, 255],
            [90, 12, 3, 128],
            [0, 1, 0, 1],
            [255, 0, 0, 255],
            [0, 0, 255, 255],
        ];
        // Independently calculated BGR values over the same opaque background.
        let result = [
            [40, 100, 200],
            [91, 33, 17],
            [23, 62, 190],
            [40, 101, 199],
            [0, 0, 255],
            [255, 0, 0],
        ];
        for left in region.left - 3..=region.right {
            for top in region.top - 2..=region.bottom {
                let cursor = Cursor {
                    bounds: Rect::new(left, top, left + 3, top + 2),
                    hotspot: Point {
                        x: left + 1,
                        y: top + 1,
                    },
                    pixels: Pixels::Alpha(source.concat()),
                };
                let mut actual = [40, 100, 200, 37].repeat(20);
                let mut expected = actual.clone();
                // Forward mapping of the six source locations also covers
                // partial icons whose hotspot is outside the recorded area.
                for (index, bgr) in result.iter().enumerate() {
                    let x = left + (index % 3) as i32;
                    let y = top + (index / 3) as i32;
                    if region.contains(Point { x, y }) {
                        let at = ((y + 8) * 5 + x + 11) as usize * 4;
                        expected[at..at + 3].copy_from_slice(bgr);
                    }
                }
                cursor.compose_bgra(region, &mut actual);
                assert!(actual == expected, "cursor at {left},{top}");
            }
        }
    }

    #[test]
    fn recording_raster_uses_the_current_bgr_even_when_the_reserved_byte_is_zero() {
        let cursor = Cursor {
            bounds: rect(-3, 2),
            hotspot: Point { x: -2, y: -1 },
            pixels: Pixels::Raster {
                and: vec![255, 255, 0, 0, 255],
                xor: vec![0, 0, 0, 255, 255, 255, 1, 2, 3, 0, 0, 0, 255, 58, 12],
            },
        };
        let mut pixels = [32, 85, 220, 0].repeat(5);
        cursor.compose_bgra(rect(-3, 2), &mut pixels);
        assert_eq!(
            pixels,
            [
                32, 85, 220, 0, 223, 170, 35, 0, 3, 2, 1, 0, 0, 0, 0, 0, 44, 111, 35, 0
            ]
        );
        let mut clipped = [11, 12, 13, 255];
        cursor.compose_bgra(rect(-2, -1), &mut clipped);
        assert_eq!(clipped, [244, 243, 242, 255]);
    }

    #[test]
    fn recording_rejects_invalid_lengths_and_coordinate_overflow_before_writing() {
        let one = rect(0, 1);
        let cursor = Cursor {
            bounds: one,
            hotspot: Point { x: 0, y: -1 },
            pixels: Pixels::Alpha(vec![9, 8, 7, 255]),
        };
        for mut bytes in [vec![], vec![66; 3], vec![66; 5], vec![66; 8]] {
            cursor.compose_bgra(one, &mut bytes);
            assert!(bytes.iter().all(|&b| b == 66));
        }
        let mut bytes = [55; 4];
        for bounds in [
            rect(1, 0),
            rect(0, 0),
            rect(i32::MIN, i32::MAX),
            Rect::new(-1, i32::MIN, 1, i32::MAX),
        ] {
            cursor.compose_bgra(bounds, &mut bytes);
            let broken = Cursor {
                bounds,
                ..cursor.clone()
            };
            broken.compose_bgra(one, &mut bytes);
            assert!(!broken.intersects(one));
        }
        for pixels in [
            Pixels::Alpha(vec![255; 3]),
            Pixels::Alpha(vec![255; 5]),
            Pixels::Raster {
                and: vec![],
                xor: vec![255; 3],
            },
            Pixels::Raster {
                and: vec![0],
                xor: vec![255; 4],
            },
        ] {
            let broken = Cursor {
                pixels,
                ..cursor.clone()
            };
            broken.compose_bgra(one, &mut bytes);
            assert!(!broken.intersects(one));
        }
        for side in [513, 512] {
            let wide = Cursor {
                bounds: rect(1 - side, 1),
                pixels: Pixels::Alpha([12, 24, 36, 255].repeat(side as usize)),
                ..cursor.clone()
            };
            wide.compose_bgra(one, &mut bytes);
            assert_eq!(
                bytes,
                if side == 512 {
                    [36, 24, 12, 55]
                } else {
                    [55; 4]
                }
            );
        }
    }
}
