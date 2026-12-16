//! Pixel geometry for screenshot borders and shadows. The selection stays in desktop coordinates.
use super::{MAX_PIXELS, geometry::Rect, rounding};
use crate::{Error, Raster, Result};
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_STRENGTH: u8 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Border,
    Shadow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preference {
    pub automatic: bool,
    /// The remembered effect can be switched off without clearing the checkbox.
    pub enabled: bool,
    pub kind: Kind,
    #[serde(deserialize_with = "read_strength")]
    pub strength: u8,
    pub shadow_rgb: [u8; 3],
    pub border_rgb: [u8; 3],
}

fn read_strength<'de, D: serde::Deserializer<'de>>(
    decoder: D,
) -> std::result::Result<u8, D::Error> {
    let value = <u8 as serde::Deserialize>::deserialize(decoder)?;
    if value > MAX_STRENGTH {
        return Err(serde::de::Error::custom("Decoration strength out of range"));
    }
    Ok(value)
}

impl Default for Preference {
    fn default() -> Self {
        Self {
            automatic: false,
            enabled: false,
            kind: Kind::Shadow,
            strength: MAX_STRENGTH,
            shadow_rgb: [160; 3],
            border_rgb: [255; 3],
        }
    }
}

impl Preference {
    pub fn valid(self) -> bool {
        self.strength <= MAX_STRENGTH && (!self.enabled || self.automatic)
    }

    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn initial_effect(self) -> Option<Decoration> {
        (self.automatic && self.enabled).then_some(Decoration {
            kind: self.kind,
            strength: self.strength,
            rgb: match self.kind {
                Kind::Border => self.border_rgb,
                Kind::Shadow => self.shadow_rgb,
            },
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decoration {
    pub kind: Kind,
    pub strength: u8,
    /// Straight RGB; the resulting surface uses premultiplied RGBA.
    pub rgb: [u8; 3],
}

impl Decoration {
    fn padding(self) -> i32 {
        i32::from(self.strength.min(MAX_STRENGTH))
    }

    /// Determine the padded rectangle before allocating or admitting an output.
    pub fn bounds(self, content: Rect) -> Result<Rect> {
        let p = self.padding();
        let checked = || {
            if content.left >= content.right || content.top >= content.bottom {
                return None;
            }
            let bounds = Rect {
                left: content.left.checked_sub(p)?,
                top: content.top.checked_sub(p)?,
                right: content.right.checked_add(p)?,
                bottom: content.bottom.checked_add(p)?,
            };
            let width = (i64::from(bounds.right) - i64::from(bounds.left)) as u64;
            let height = (i64::from(bounds.bottom) - i64::from(bounds.top)) as u64;
            (width.checked_mul(height)? <= MAX_PIXELS).then_some(bounds)
        };
        checked().ok_or_else(|| Error::new("Screenshot decoration exceeds the image bounds"))
    }

    /// Apply the decoration to the unrounded selection on a frozen canvas. The
    /// dimmed desktop is supplied separately so antialiased corners match export.
    pub fn preview(
        self,
        pixels: &mut [u8],
        dark: &[u8],
        surface: Rect,
        content: Rect,
        radius: u32,
        cancelled: &AtomicBool,
    ) -> Result<()> {
        if dark.len() != pixels.len() {
            return Err(Error::new("Invalid screenshot decoration backdrop"));
        }
        if self.padding() == 0 {
            return rounding::apply(pixels, surface, content, radius, Some(dark), cancelled);
        }
        self.paint(pixels, Some(dark), surface, content, radius, cancelled)
    }

    /// Paint only the padded area and the four cut corners, even for clipped canvases.
    fn paint(
        self,
        pixels: &mut [u8],
        dark: Option<&[u8]>,
        surface: Rect,
        content: Rect,
        radius: u32,
        cancelled: &AtomicBool,
    ) -> Result<()> {
        let p = self.padding();
        if p == 0 {
            return Ok(());
        }
        let outer = self.bounds(content)?;
        let width = (i64::from(surface.right) - i64::from(surface.left)).max(0) as usize;
        let height = (i64::from(surface.bottom) - i64::from(surface.top)).max(0) as usize;
        if width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(pixels.len()) {
            return Err(Error::new("Invalid screenshot decoration surface"));
        }
        let radius = radius.min(rounding::limit(content)) as i32;
        let outer_radius = if radius == 0 { 0 } else { radius + p };
        let shadow = [
            180_u16, 155, 133, 110, 90, 73, 60, 49, 40, 33, 27, 22, 17, 14, 11, 9, 8, 6, 5, 4, 3,
            2, 2, 2, 0,
        ];
        // Generate one edge profile per effect, then use a separable falloff in the corners.
        let mut falloff = [0; MAX_STRENGTH as usize + 1];
        for distance in 1..=p {
            let position = ((distance - 1) * (shadow.len() as i32 - 1) * 256 / p) as usize;
            let (index, fraction) = (position / 256, position % 256);
            falloff[distance as usize] = (shadow[index] * (256 - fraction as u16)
                + shadow[index + 1] * fraction as u16
                + 128)
                / 256;
        }
        falloff[0] = 180;
        let first = outer.left.max(surface.left);
        let last = outer.right.min(surface.right);
        let (top, bottom) = (outer.top.max(surface.top), outer.bottom.min(surface.bottom));
        if first >= last || top >= bottom {
            return Ok(());
        }
        for y in top..bottom {
            if cancelled.load(Ordering::Relaxed) {
                return Err(Error::new("Screenshot decoration cancelled"));
            }
            let dy = distance(y, content.top, content.bottom);
            let corner = dy == 0 && (y < content.top + radius || y >= content.bottom - radius);
            let ranges = if dy != 0 {
                [first..last, 0..0]
            } else {
                let r = if corner { radius } else { 0 };
                [
                    first..last.min(content.left + r),
                    first.max(content.right - r)..last,
                ]
            };
            for x in ranges.into_iter().flatten() {
                let dx = distance(x, content.left, content.right);
                let inside = dx == 0 && dy == 0;
                let coverage = rounded_coverage(content, radius, x, y);
                let alpha = match self.kind {
                    Kind::Border if coverage != 16 => 255,
                    Kind::Border => 0,
                    Kind::Shadow if inside => ((16 - coverage) * 180 / 16) as u8,
                    Kind::Shadow if dx == 0 || dy == 0 => falloff[(dx + dy) as usize] as u8,
                    Kind::Shadow => {
                        ((falloff[dx as usize] * falloff[dy as usize] + 90) / 180) as u8
                    }
                };
                let alpha = if self.kind == Kind::Border && outer_radius > 0 {
                    ((u16::from(alpha) * rounded_coverage(outer, outer_radius, x, y) + 8) / 16)
                        as u8
                } else {
                    alpha
                };
                let index = ((y - surface.top) as usize * width + (x - surface.left) as usize) * 4;
                let pixel = &mut pixels[index..index + 4];
                let mut decorated = premultiply(self.rgb, alpha);
                if let Some(dark) = dark {
                    if inside {
                        if coverage == 16 {
                            continue;
                        }
                        let source: [u8; 4] = std::array::from_fn(|c| {
                            ((u16::from(pixel[c]) * coverage + 8) / 16) as u8
                        });
                        composite_pixel(&source, &mut decorated);
                    }
                    pixel.copy_from_slice(&dark[index..index + 4]);
                    composite_pixel(&decorated, pixel);
                } else {
                    pixel.copy_from_slice(&decorated);
                }
            }
        }
        Ok(())
    }

    /// Decorate the already composed (and, if requested, already rounded) screenshot.
    pub fn compose(self, image: Raster, radius: u32, cancelled: &AtomicBool) -> Result<Raster> {
        if self.padding() == 0 {
            return Ok(image);
        }
        let bounds = self.bounds(image.bounds)?;
        let stride = (bounds.right - bounds.left) as usize * 4;
        let stride_in = (image.bounds.right - image.bounds.left) as usize * 4;
        let rows = (image.bounds.bottom - image.bounds.top) as usize;
        if stride_in * rows != image.pixels.len() || cancelled.load(Ordering::Relaxed) {
            return Err(Error::new("Invalid or cancelled screenshot decoration"));
        }
        let count = stride * (bounds.bottom - bounds.top) as usize;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(count)
            .map_err(|_| Error::new("Cannot allocate screenshot decoration"))?;
        pixels.resize(count, 0);
        self.paint(&mut pixels, None, bounds, image.bounds, radius, cancelled)?;
        let p = self.padding() as usize;
        let radius = radius.min(rounding::limit(image.bounds)) as usize;
        for (row, source) in image.pixels.chunks_exact(stride_in).enumerate() {
            if cancelled.load(Ordering::Relaxed) {
                return Err(Error::new("Screenshot decoration cancelled"));
            }
            let start = (row + p) * stride + p * 4;
            let target = &mut pixels[start..start + stride_in];
            let corner = if row < radius || row >= rows - radius {
                radius * 4
            } else {
                0
            };
            let middle = corner..stride_in - corner;
            target[middle.clone()].copy_from_slice(&source[middle]);
            for edge in [0..corner, stride_in - corner..stride_in] {
                for (src, dst) in source[edge.clone()]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(target[edge].as_chunks_mut::<4>().0)
                {
                    composite_pixel(src, dst);
                }
            }
        }
        Ok(Raster { bounds, pixels })
    }
}

fn distance(value: i32, lo: i32, hi: i32) -> i32 {
    (lo.saturating_sub(value))
        .max(value.saturating_sub(hi).saturating_add(1))
        .max(0)
}

fn rounded_coverage(bounds: Rect, radius: i32, x: i32, y: i32) -> u16 {
    if x < bounds.left || x >= bounds.right || y < bounds.top || y >= bounds.bottom {
        return 0;
    }
    let dx = (bounds.left + radius - x - 1).max(x - (bounds.right - radius));
    let dy = (bounds.top + radius - y - 1).max(y - (bounds.bottom - radius));
    if dx < 0 || dy < 0 {
        return 16;
    }
    rounding::corner_samples(radius, dx * 8, dy * 8)
}

fn composite_pixel(source: &[u8], target: &mut [u8]) {
    let remaining = u16::from(255 - source[3]);
    for (s, d) in source.iter().zip(target.iter_mut()) {
        *d = s.saturating_add(((u16::from(*d) * remaining + 127) / 255) as u8);
    }
}

fn premultiply(rgb: [u8; 3], alpha: u8) -> [u8; 4] {
    let [r, g, b] = rgb.map(|c| ((u16::from(c) * u16::from(alpha) + 127) / 255) as u8);
    [r, g, b, alpha]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_pixels_keep_negative_desktop_origin_and_exact_interior() {
        let bounds = Rect {
            left: -14,
            top: -5,
            right: 3,
            bottom: 9,
        };
        let image = Raster {
            bounds,
            pixels: [40, 71, 201, 255].repeat(17 * 14),
        };
        let effect = Decoration {
            kind: Kind::Border,
            rgb: [244, 207, 13],
            strength: 4,
        };
        let result = effect
            .compose(image.clone(), 0, &AtomicBool::new(false))
            .unwrap();
        assert_eq!(
            result.bounds,
            Rect {
                left: -18,
                top: -9,
                right: 7,
                bottom: 13
            }
        );
        for (i, p) in result.pixels.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 25, i / 25);
            if (4..21).contains(&x) && (4..18).contains(&y) {
                assert_eq!(p, &[40, 71, 201, 255]);
            } else {
                assert_eq!(p, &[244, 207, 13, 255]);
            }
        }
        assert!(effect.compose(image, 0, &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn rounded_border_fills_the_inner_antialiasing_without_an_alpha_seam() {
        let bounds = Rect {
            left: 0,
            top: 0,
            right: 64,
            bottom: 48,
        };
        let mut image = Raster {
            bounds,
            pixels: [255, 255, 255, 255].repeat(64 * 48),
        };
        let stop = AtomicBool::new(false);
        rounding::apply(&mut image.pixels, bounds, bounds, 12, None, &stop).unwrap();
        let effect = Decoration {
            kind: Kind::Border,
            rgb: [0; 3],
            strength: 4,
        };
        let result = effect.compose(image, 12, &stop).unwrap();
        let at = |x: usize, y: usize| &result.pixels[(y * 72 + x) * 4..(y * 72 + x) * 4 + 4];
        assert_eq!(at(0, 0), &[0; 4]);
        assert_eq!(at(20, 4), &[255; 4]);
        assert_eq!(at(20, 0), &[0, 0, 0, 255]);
        assert!((4..=16).any(|i| at(i, i)[0] > 0 && at(i, i)[0] < 255 && at(i, i)[3] == 255));
    }

    #[test]
    fn clipped_preview_matches_the_export_over_the_dimmed_desktop() {
        let bounds = Rect {
            left: -9,
            top: -12,
            right: 7,
            bottom: 6,
        };
        let canvas = Rect {
            left: -15,
            top: -4,
            right: 10,
            bottom: 14,
        };
        let stop = AtomicBool::new(false);
        let source = [176, 93, 54, 255];
        let desktop = [83, 97, 113, 255];
        for kind in [Kind::Border, Kind::Shadow] {
            let effect = Decoration {
                kind,
                strength: 8,
                rgb: [24, 200, 145],
            };
            let mut preview = desktop.repeat(25 * 18);
            let dark = preview.clone();
            for y in canvas.top..bounds.bottom {
                for x in bounds.left..bounds.right {
                    let i = ((y - canvas.top) * 25 + x - canvas.left) as usize * 4;
                    preview[i..i + 4].copy_from_slice(&source);
                }
            }
            effect
                .preview(&mut preview, &dark, canvas, bounds, 7, &stop)
                .unwrap();
            let mut image = Raster {
                bounds,
                pixels: source.repeat(16 * 18),
            };
            rounding::apply(&mut image.pixels, bounds, bounds, 7, None, &stop).unwrap();
            let output = effect.compose(image, 7, &stop).unwrap();
            for y in canvas.top..canvas.bottom {
                for x in canvas.left..canvas.right {
                    let i = ((y - canvas.top) * 25 + x - canvas.left) as usize * 4;
                    let j = ((y - output.bounds.top) * 32 + x - output.bounds.left) as usize * 4;
                    let mut expected = desktop;
                    composite_pixel(&output.pixels[j..j + 4], &mut expected);
                    assert_eq!(&preview[i..i + 4], &expected, "at ({x}, {y}), {kind:?}");
                }
            }
        }
    }

    #[test]
    fn shadow_has_transparent_corners_and_symmetric_falloff() {
        let bounds = Rect {
            left: 0,
            top: 0,
            right: 50,
            bottom: 55,
        };
        let image = Raster {
            bounds,
            pixels: [20, 30, 40, 255].repeat(50 * 55),
        };
        let effect = Decoration {
            kind: Kind::Shadow,
            rgb: [160, 160, 160],
            strength: 50,
        };
        let result = effect
            .compose(image.clone(), 0, &AtomicBool::new(false))
            .unwrap();
        let at = |x: usize, y: usize| &result.pixels[(y * 150 + x) * 4..(y * 150 + x) * 4 + 4];
        assert_eq!(at(0, 0), &[0; 4]);
        assert_eq!(at(50, 50), &[20, 30, 40, 255]);
        assert!(at(49, 60)[3] > at(20, 60)[3]);
        for x in 0..50 {
            assert_eq!(at(x, 72), at(149 - x, 72));
        }
        let disabled = Decoration {
            strength: 0,
            ..effect
        };
        assert_eq!(
            disabled
                .compose(image.clone(), 0, &AtomicBool::new(false))
                .unwrap(),
            image
        );
        assert!(
            effect
                .bounds(Rect {
                    left: 0,
                    top: 0,
                    right: 8000,
                    bottom: 5000
                })
                .is_err()
        );
        assert!(
            effect
                .bounds(Rect {
                    left: i32::MIN,
                    ..bounds
                })
                .is_err()
        );
    }
}
