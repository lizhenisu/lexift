//! Non-destructive uniform scale and bounded resampling of premultiplied RGBA.
use super::{geometry::Rect, image_transform::Orientation};
use crate::{Error, Raster, Result};
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_PIXELS: u64 = 40_000_000;

/// Exact source-boundary mapping to the rounded, oriented output raster.
#[derive(Clone, Copy, Debug)]
pub struct Projection {
    pub source: Rect,
    pub visible: Rect,
    pub orientation: Orientation,
    pub size: [u32; 2],
    origin: [f64; 2],
    ratio: [f64; 2],
}
impl Projection {
    pub fn new(
        source: Rect,
        visible: Rect,
        orientation: Orientation,
        scale: ImageScale,
    ) -> Result<Self> {
        let b = orientation.rect(visible, source)?;
        let size = scale.bounds_size(visible, orientation)?;
        Ok(Self {
            source,
            visible,
            orientation,
            size,
            origin: [f64::from(b.left), f64::from(b.top)],
            ratio: [
                f64::from(size[0]) / (f64::from(b.right) - f64::from(b.left)),
                f64::from(size[1]) / (f64::from(b.bottom) - f64::from(b.top)),
            ],
        })
    }
    pub fn forward(self, p: [f64; 2]) -> [f64; 2] {
        let p = self.orientation.point(p, self.source);
        std::array::from_fn(|i| (p[i] - self.origin[i]) * self.ratio[i])
    }
    pub fn inverse(self, p: [f64; 2]) -> [f64; 2] {
        let p = std::array::from_fn(|i| p[i] / self.ratio[i] + self.origin[i]);
        self.orientation.inverse().point(
            p,
            self.orientation
                .rect(self.source, self.source)
                .unwrap_or(self.source),
        )
    }
}

/// Reduced positive ratio. Coordinates and retained source pixels never change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageScale {
    numerator: u32,
    denominator: u32,
}
impl Default for ImageScale {
    fn default() -> Self {
        Self {
            numerator: 1,
            denominator: 1,
        }
    }
}
impl ImageScale {
    pub fn new(numerator: u32, denominator: u32) -> Result<Self> {
        if numerator == 0
            || denominator == 0
            || u64::from(numerator) > MAX_PIXELS
            || u64::from(denominator) > MAX_PIXELS
        {
            return Err(Error::new("Invalid image scale"));
        }
        let (mut a, mut b) = (numerator, denominator);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Ok(Self {
            numerator: numerator / a,
            denominator: denominator / a,
        })
    }
    pub fn factor(self) -> f64 {
        f64::from(self.numerator) / f64::from(self.denominator)
    }
    /// Rounded proposal for linked draft fields, not authorization to allocate pixels.
    pub fn draft_dimensions(self, width: u32, height: u32) -> Result<[u32; 2]> {
        let side = |n: u32| -> Result<u32> {
            if n == 0 {
                return Err(Error::new("Invalid image dimensions"));
            }
            let n = u64::from(n)
                .checked_mul(u64::from(self.numerator))
                .and_then(|n| n.checked_add(u64::from(self.denominator) / 2))
                .ok_or_else(|| Error::new("Image size overflow"))?
                / u64::from(self.denominator);
            u32::try_from(n.max(1)).map_err(|_| Error::new("Image size overflow"))
        };
        Ok([side(width)?, side(height)?])
    }
    pub fn dimensions(self, width: u32, height: u32) -> Result<[u32; 2]> {
        let size = self.draft_dimensions(width, height)?;
        if u64::from(size[0]) * u64::from(size[1]) > MAX_PIXELS {
            return Err(Error::new("Image is too large"));
        }
        Ok(size)
    }
    pub fn bounds_size(self, bounds: Rect, orientation: Orientation) -> Result<[u32; 2]> {
        let w = u32::try_from(i64::from(bounds.right) - i64::from(bounds.left))
            .map_err(|_| Error::new("Invalid image dimensions"))?;
        let h = u32::try_from(i64::from(bounds.bottom) - i64::from(bounds.top))
            .map_err(|_| Error::new("Invalid image dimensions"))?;
        let [w, h] = self.dimensions(w, h)?;
        Ok(if orientation.swaps_axes() {
            [h, w]
        } else {
            [w, h]
        })
    }
    /// Reserve source composition plus old, pending and installed RGBA content/feedback pairs.
    /// The transition retains the old view until the new pixel buffers have been installed.
    pub fn validate(
        self,
        source: Rect,
        visible: Rect,
        orientation: Orientation,
    ) -> Result<[u32; 2]> {
        if visible.left < source.left
            || visible.top < source.top
            || visible.right > source.right
            || visible.bottom > source.bottom
        {
            return Err(Error::new("Image range is outside source"));
        }
        let size = self.bounds_size(visible, orientation)?;
        let sw = u64::try_from(i64::from(source.right) - i64::from(source.left))
            .map_err(|_| Error::new("Invalid image dimensions"))?;
        let sh = u64::try_from(i64::from(source.bottom) - i64::from(source.top))
            .map_err(|_| Error::new("Invalid image dimensions"))?;
        let reserve = sw
            .checked_mul(sh)
            .and_then(|n| n.checked_mul(12))
            .and_then(|n| {
                n.checked_add(if self == Self::default() {
                    0
                } else {
                    u64::from(size[0]) * u64::from(size[1]) * 24
                })
            })
            .ok_or_else(|| Error::new("Image size overflow"))?;
        if reserve > super::long_capture::MAX_BUFFER_BYTES as u64 {
            return Err(Error::new("Image allocation budget exceeded"));
        }
        Ok(size)
    }
    /// Downsampling integrates pixel coverage; upsampling uses pixel-center bilinear weights.
    /// Only the output and four channel accumulators are allocated, never a scaled full source.
    pub fn pixels(self, image: Raster, cancel: &AtomicBool) -> Result<Raster> {
        let w = u32::try_from(i64::from(image.bounds.right) - i64::from(image.bounds.left))
            .map_err(|_| Error::new("Invalid image dimensions"))?;
        let h = u32::try_from(i64::from(image.bounds.bottom) - i64::from(image.bounds.top))
            .map_err(|_| Error::new("Invalid image dimensions"))?;
        let [ow, oh] = self.dimensions(w, h)?;
        let source_pixels = u64::from(w) * u64::from(h);
        if source_pixels > MAX_PIXELS || source_pixels * 4 != image.pixels.len() as u64 {
            return Err(Error::new("Invalid image buffer"));
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::new("Image resize cancelled"));
        }
        if [w, h] == [ow, oh] {
            return Ok(image);
        }
        if w == 2 * ow && h == 2 * oh {
            return half_size(&image, [ow, oh], cancel);
        }
        let len = usize::try_from(u64::from(ow) * u64::from(oh) * 4)
            .map_err(|_| Error::new("Image size overflow"))?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(len)
            .map_err(|_| Error::new("Image allocation failed"))?;
        pixels.resize(len, 0);
        let down = self.factor() < 1.;

        // Express coverage in destination-grid units, and linear weights in
        // half-pixel units. Integer accumulation avoids half-value rounding drift.
        let linear = |i: u32, from: u32, to: u32| {
            let denominator = 2 * u64::from(to);
            let n = ((2 * i64::from(i) + 1) * i64::from(from) - i64::from(to))
                .clamp(0, i64::from(from - 1) * denominator as i64) as u64;
            let a = n / denominator;
            let remainder = n % denominator;
            [
                (a as u32, denominator - remainder),
                ((a + 1).min(u64::from(from - 1)) as u32, remainder),
            ]
        };
        let total = if down {
            source_pixels
        } else {
            4 * u64::from(ow) * u64::from(oh)
        };
        for y in 0..oh {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::new("Image resize cancelled"));
            }
            for x in 0..ow {
                if x % 4096 == 0 && cancel.load(Ordering::Acquire) {
                    return Err(Error::new("Image resize cancelled"));
                }
                let mut sum = [0_u64; 4];
                let mut add = |xx: u32, yy: u32, weight: u64| {
                    let index = (u64::from(yy) * u64::from(w) + u64::from(xx)) as usize * 4;
                    for (channel, value) in sum.iter_mut().enumerate() {
                        *value += u64::from(image.pixels[index + channel]) * weight;
                    }
                };
                if down {
                    let xl = u64::from(x) * u64::from(w);
                    let xh = u64::from(x + 1) * u64::from(w);
                    let yl = u64::from(y) * u64::from(h);
                    let yh = u64::from(y + 1) * u64::from(h);
                    for yy in yl / u64::from(oh)..yh.div_ceil(u64::from(oh)) {
                        if yy % 64 == 0 && cancel.load(Ordering::Acquire) {
                            return Err(Error::new("Image resize cancelled"));
                        }
                        let wy = ((yy + 1) * u64::from(oh)).min(yh) - (yy * u64::from(oh)).max(yl);
                        for xx in xl / u64::from(ow)..xh.div_ceil(u64::from(ow)) {
                            if xx % 4096 == 0 && cancel.load(Ordering::Acquire) {
                                return Err(Error::new("Image resize cancelled"));
                            }
                            let wx =
                                ((xx + 1) * u64::from(ow)).min(xh) - (xx * u64::from(ow)).max(xl);
                            add(xx as u32, yy as u32, wx * wy);
                        }
                    }
                } else {
                    for (yy, wy) in linear(y, h, oh) {
                        for (xx, wx) in linear(x, w, ow) {
                            add(xx, yy, wx * wy);
                        }
                    }
                }
                let p = &mut pixels
                    [(u64::from(y) * u64::from(ow) * 4 + u64::from(x) * 4) as usize..][..4];
                for (c, value) in p.iter_mut().enumerate() {
                    *value = ((sum[c] + total / 2) / total).min(255) as u8;
                }
                let alpha = p[3];
                for value in &mut p[..3] {
                    *value = (*value).min(alpha);
                }
                if alpha == 0 {
                    p.fill(0);
                }
            }
        }
        let right = image
            .bounds
            .left
            .checked_add(ow as i32)
            .ok_or_else(|| Error::new("Image bounds overflow"))?;
        let bottom = image
            .bounds
            .top
            .checked_add(oh as i32)
            .ok_or_else(|| Error::new("Image bounds overflow"))?;
        Ok(Raster {
            bounds: Rect {
                right,
                bottom,
                ..image.bounds
            },
            pixels,
        })
    }
}

/// Exact 2 × 2 coverage for even source dimensions. Every sample has the
/// same weight. Add the rounding bias once, after summing all four values.
/// Premultiplied RGBA is filtered together, including the zero-alpha case.
/// Keep the inner loop straight-line for the compiler's portable vectorizer.
fn half_size(image: &Raster, [width, height]: [u32; 2], cancel: &AtomicBool) -> Result<Raster> {
    let row_bytes = width as usize * 4;
    let count = row_bytes * height as usize;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(count)
        .map_err(|_| Error::new("Image allocation failed"))?;
    pixels.resize(count, 0);
    for (rows, target) in image
        .pixels
        .chunks_exact(row_bytes * 4)
        .zip(pixels.chunks_exact_mut(row_bytes))
    {
        let (upper, lower) = rows.split_at(row_bytes * 2);
        // Poll once per row, or more often for unusually wide single rows.
        // This keeps cancellation out of the hot loop.
        for ((up, down), out) in upper
            .chunks(4096 * 8)
            .zip(lower.chunks(4096 * 8))
            .zip(target.chunks_mut(4096 * 4))
        {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::new("Image resize cancelled"));
            }
            let pairs = up.as_chunks::<8>().0.iter().zip(down.as_chunks::<8>().0);
            for ((a, b), px) in pairs.zip(out.as_chunks_mut::<4>().0) {
                let avg = |i: usize| {
                    let sum = u16::from(a[i])
                        + u16::from(a[4 + i])
                        + u16::from(b[i])
                        + u16::from(b[4 + i]);
                    ((sum + 2) >> 2) as u8
                };
                let alpha = avg(3);
                *px = [
                    avg(0).min(alpha),
                    avg(1).min(alpha),
                    avg(2).min(alpha),
                    alpha,
                ];
            }
        }
    }
    // Both positive spans are strictly smaller than the original validated
    // rectangle, so the right and bottom coordinates cannot overflow.
    Ok(Raster {
        bounds: Rect {
            right: image.bounds.left + width as i32,
            bottom: image.bounds.top + height as i32,
            ..image.bounds
        },
        pixels,
    })
}

fn raster_size(bounds: Rect) -> Result<[u32; 2]> {
    let dimension = |end: i32, start: i32| {
        u32::try_from(i64::from(end) - i64::from(start))
            .ok()
            .filter(|value| *value != 0)
            .ok_or_else(|| Error::new("Invalid image dimensions"))
    };
    Ok([
        dimension(bounds.right, bounds.left)?,
        dimension(bounds.bottom, bounds.top)?,
    ])
}

fn validate_source(image: &Raster, [w, h]: [u32; 2], cancel: &AtomicBool) -> Result<()> {
    let count = u64::from(w) * u64::from(h);
    if count > MAX_PIXELS || count * 4 != image.pixels.len() as u64 {
        return Err(Error::new("Invalid image buffer"));
    }
    if cancel.load(Ordering::Acquire) {
        return Err(Error::new("Image resize cancelled"));
    }
    Ok(())
}

/// One destination sample expressed in integer coverage or half-pixel weights.
struct SampleAxis {
    first: u64,
    end: u64,
    left: u64,
    right: u64,
    unit: u64,
}

impl SampleAxis {
    fn new(index: u32, source: u32, target: u32) -> Self {
        let (i, from, to) = (u64::from(index), u64::from(source), u64::from(target));
        if from >= to {
            let left = i * from;
            let right = (i + 1) * from;
            Self {
                first: left / to,
                end: right.div_ceil(to),
                left,
                right,
                unit: to,
            }
        } else {
            let unit = 2 * to;
            let n = ((2 * i + 1) * from)
                .saturating_sub(to)
                .min((from - 1) * unit);
            let first = n / unit;
            let remainder = n % unit;
            // This interval overlaps at most two adjacent source samples.
            let left = first * unit + remainder;
            let right = left + unit;
            Self {
                first,
                end: right.div_ceil(unit),
                left,
                right,
                unit,
            }
        }
    }

    fn weight(&self, index: u64) -> u64 {
        ((index + 1) * self.unit).min(self.right) - (index * self.unit).max(self.left)
    }
}

/// Resample premultiplied RGBA to an exact output size. Downsampling integrates coverage
/// and upsampling uses pixel-center bilinear weights independently on each axis.
pub fn resize_to(image: &Raster, [ow, oh]: [u32; 2], cancel: &AtomicBool) -> Result<Raster> {
    let [w, h] = raster_size(image.bounds)?;
    validate_source(image, [w, h], cancel)?;
    let count = u64::from(ow) * u64::from(oh);
    if count == 0 || count > MAX_PIXELS {
        return Err(Error::new("Image dimensions exceed the pixel budget"));
    }
    let right = image
        .bounds
        .left
        .checked_add(ow as i32)
        .ok_or_else(|| Error::new("Image bounds overflow"))?;
    let bottom = image
        .bounds
        .top
        .checked_add(oh as i32)
        .ok_or_else(|| Error::new("Image bounds overflow"))?;
    // Reduce the shrinking axis before interpolation on the growing axis. This
    // bounds work and storage even when a very wide image becomes very tall.
    if (ow < w && oh > h) || (ow > w && oh < h) {
        let smaller = resize_to(image, [ow.min(w), oh.min(h)], cancel)?;
        return resize_to(&smaller, [ow, oh], cancel);
    }
    if w == 2 * ow && h == 2 * oh {
        return half_size(image, [ow, oh], cancel);
    }
    let len = (count * 4) as usize;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(len)
        .map_err(|_| Error::new("Image allocation failed"))?;
    pixels.resize(len, 0);

    for (y, row) in pixels.chunks_exact_mut(ow as usize * 4).enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::new("Image resize cancelled"));
        }
        let ys = SampleAxis::new(y as u32, h, oh);
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if x % 4096 == 0 && cancel.load(Ordering::Acquire) {
                return Err(Error::new("Image resize cancelled"));
            }
            let xs = SampleAxis::new(x as u32, w, ow);
            let total = (ys.right - ys.left) * (xs.right - xs.left);
            let mut sum = [0_u64; 4];
            for yy in ys.first..ys.end {
                if yy % 64 == 0 && cancel.load(Ordering::Acquire) {
                    return Err(Error::new("Image resize cancelled"));
                }
                let wy = ys.weight(yy);
                for xx in xs.first..xs.end {
                    if xx % 4096 == 0 && cancel.load(Ordering::Acquire) {
                        return Err(Error::new("Image resize cancelled"));
                    }
                    let weight = wy * xs.weight(xx);
                    let index = (yy * u64::from(w) + xx) as usize * 4;
                    for (offset, value) in sum.iter_mut().enumerate() {
                        *value += u64::from(image.pixels[index + offset]) * weight;
                    }
                }
            }
            let rounded = sum.map(|c| ((c + total / 2) / total) as u8);
            let alpha = rounded[3];
            pixel.copy_from_slice(&rounded.map(|c| c.min(alpha)));
        }
    }
    Ok(Raster {
        bounds: Rect {
            right,
            bottom,
            ..image.bounds
        },
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    // Independent slow area integrator over a deterministic random source.
    // We compare all channels after one rounding, including malformed hidden
    // color, odd prime spans, tile boundaries and nonzero physical origins.
    fn reference(image: &Raster, width: usize, height: usize, ow: usize, oh: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(ow * oh * 4);
        for y in 0..oh {
            for x in 0..ow {
                let mut channels = [0u128; 4];
                let mut total = 0u128;
                for sy in (y * height / oh)..((y + 1) * height).div_ceil(oh) {
                    let dy = ((sy + 1) * oh).min((y + 1) * height) - (sy * oh).max(y * height);
                    for sx in (x * width / ow)..((x + 1) * width).div_ceil(ow) {
                        let dx = ((sx + 1) * ow).min((x + 1) * width) - (sx * ow).max(x * width);
                        let weight = (dy * dx) as u128;
                        total += weight;
                        for (k, c) in channels.iter_mut().enumerate() {
                            *c += weight * u128::from(image.pixels[(sy * width + sx) * 4 + k]);
                        }
                    }
                }
                let rgb = channels.map(|v| ((v + total / 2) / total) as u8);
                out.extend(rgb.map(|v| v.min(rgb[3])));
            }
        }
        out
    }

    #[test]
    fn exact_half_and_odd_fallback_preserve_channels_bounds_and_cancellation() {
        let half = ImageScale::new(1, 2).unwrap();
        let mut seed = 0x1a2b3c4d_u32;
        for (w, h) in [
            (2usize, 2usize),
            (4, 6),
            (12, 15),
            (71, 43),
            (2, 9),
            (17, 18),
            (64, 62),
            (8202, 4),
        ] {
            let [ow, oh] = [w.div_ceil(2), h.div_ceil(2)];
            let bounds = Rect {
                left: -11,
                top: 3,
                right: w as i32 - 11,
                bottom: h as i32 + 3,
            };
            for hide in [false, true] {
                let mut pixels = Vec::new();
                for i in 0..w * h {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let [r, g, b, a] = seed.to_le_bytes();
                    let alpha = match i % 7 {
                        0 => 0,
                        1 => 1,
                        2 => 255,
                        3 => 128,
                        _ => a,
                    };
                    let pm = |v: u8| if hide { v } else { v.min(alpha) };
                    pixels.extend([pm(r), pm(g), pm(b), alpha]);
                }
                let expected_bounds = Rect {
                    right: ow as i32 - 11,
                    bottom: oh as i32 + 3,
                    ..bounds
                };
                let source = Raster { bounds, pixels };
                let expected = reference(&source, w, h, ow, oh);
                let cancellation = AtomicBool::new(false);
                let export = resize_to(&source, [ow as u32, oh as u32], &cancellation).unwrap();
                assert_eq!(export.bounds, expected_bounds);
                assert_eq!(export.pixels, expected);
                let cancelled = AtomicBool::new(true);
                assert!(resize_to(&source, [ow as u32, oh as u32], &cancelled).is_err());
                if w == 2 * ow && h == 2 * oh {
                    assert!(half_size(&source, [ow as u32, oh as u32], &cancelled).is_err());
                }
                let result = half.pixels(source, &cancellation).unwrap();
                assert_eq!(result.bounds, expected_bounds);
                assert_eq!(result.pixels, expected);
            }
        }
    }

    #[test]
    fn export_resize_combines_independent_axis_filters_and_preserves_alpha() {
        let image = Raster {
            bounds: Rect {
                left: -2,
                top: 3,
                right: 0,
                bottom: 5,
            },
            pixels: vec![0, 0, 0, 0, 128, 0, 0, 128, 0, 128, 0, 128, 0, 0, 128, 128],
        };
        let cancel = AtomicBool::new(false);
        let resized = resize_to(&image, [1, 4], &cancel).unwrap();
        assert_eq!(
            resized.bounds,
            Rect {
                left: -2,
                top: 3,
                right: -1,
                bottom: 7
            }
        );
        assert_eq!(
            resized.pixels,
            [
                64, 0, 0, 64, 48, 16, 16, 80, 16, 48, 48, 112, 0, 64, 64, 128
            ]
        );
        assert!(resize_to(&image, [0, 1], &cancel).is_err());
        assert!(resize_to(&image, [100_000, 100_000], &cancel).is_err());
        cancel.store(true, Ordering::Release);
        assert!(resize_to(&image, [1, 4], &cancel).is_err());
    }

    #[test]
    fn ratios_rounding_limits_and_orientation() {
        assert_eq!(
            ImageScale::new(2, 4).unwrap(),
            ImageScale::new(1, 2).unwrap()
        );
        assert!(ImageScale::new(0, 1).is_err());
        let proposal = ImageScale::new(8000, 321).unwrap();
        assert_eq!(proposal.draft_dimensions(321, 160).unwrap(), [8000, 3988]);
        assert_eq!(
            ImageScale::new(10000, 321)
                .unwrap()
                .draft_dimensions(321, 160)
                .unwrap(),
            [10000, 4984]
        );
        assert!(
            ImageScale::new(10000, 321)
                .unwrap()
                .dimensions(321, 160)
                .is_err()
        );
        assert_eq!(
            ImageScale::new(1, 2).unwrap().dimensions(3, 1).unwrap(),
            [2, 1]
        );
        assert!(
            ImageScale::new(2, 1)
                .unwrap()
                .dimensions(4000, 4000)
                .is_err()
        );
        let b = Rect {
            left: -40,
            top: 20,
            right: 60,
            bottom: 220,
        };
        assert_eq!(
            ImageScale::new(1, 2)
                .unwrap()
                .bounds_size(
                    b,
                    Orientation::identity().action(super::super::image_transform::Action::Right)
                )
                .unwrap(),
            [100, 50]
        );
    }
    #[test]
    fn coverage_bilinear_alpha_identity_and_cancellation() {
        let image = Raster {
            bounds: Rect {
                left: -2,
                top: 3,
                right: 0,
                bottom: 5,
            },
            pixels: vec![0, 0, 0, 0, 128, 0, 0, 128, 0, 128, 0, 128, 0, 0, 128, 128],
        };
        let cancel = AtomicBool::new(false);
        let half = ImageScale::new(1, 2)
            .unwrap()
            .pixels(image.clone(), &cancel)
            .unwrap();
        assert_eq!(half.pixels, [32, 32, 32, 96]);
        assert_eq!(
            ImageScale::default()
                .pixels(image.clone(), &cancel)
                .unwrap()
                .pixels,
            image.pixels
        );
        let up = ImageScale::new(2, 1)
            .unwrap()
            .pixels(image.clone(), &cancel)
            .unwrap();
        assert_eq!(&up.pixels[..4], &[0, 0, 0, 0]);
        for p in up.pixels.as_chunks::<4>().0 {
            assert!(p[..3].iter().all(|c| *c <= p[3]));
        }
        cancel.store(true, Ordering::Release);
        assert!(ImageScale::default().pixels(image, &cancel).is_err());
    }
    #[test]
    fn rounded_projection_is_invertible_for_every_direction_and_negative_origin() {
        let source = Rect {
            left: -301,
            top: 77,
            right: 100,
            bottom: 380,
        };
        let visible = Rect {
            left: -250,
            top: 100,
            right: 90,
            bottom: 379,
        };
        for orientation in Orientation::ALL {
            for scale in [
                ImageScale::new(1, 3).unwrap(),
                ImageScale::new(7, 3).unwrap(),
            ] {
                let p = Projection::new(source, visible, orientation, scale).unwrap();
                for point in [[-250., 100.], [90., 379.], [-137.25, 201.75]] {
                    let q = p.inverse(p.forward(point));
                    assert!((q[0] - point[0]).abs() < 1e-9 && (q[1] - point[1]).abs() < 1e-9);
                }
                let corners = [
                    [visible.left as f64, visible.top as f64],
                    [visible.right as f64, visible.bottom as f64],
                ]
                .map(|q| p.forward(q));
                for (i, size) in p.size.into_iter().enumerate() {
                    assert!(((corners[0][i] - corners[1][i]).abs() - (size as f64)).abs() < 1e-9);
                }
            }
        }
    }
    #[test]
    fn independent_noninteger_row_and_column_reference() {
        let cancel = AtomicBool::new(false);
        // Three opaque samples integrated into two equal 1.5-pixel intervals.
        for vertical in [false, true] {
            let input = Raster {
                bounds: Rect {
                    left: 0,
                    top: 0,
                    right: if vertical { 1 } else { 3 },
                    bottom: if vertical { 3 } else { 1 },
                },
                pixels: vec![0, 0, 0, 255, 90, 60, 30, 255, 240, 180, 120, 255],
            };
            let result = ImageScale::new(2, 3)
                .unwrap()
                .pixels(input, &cancel)
                .unwrap();
            assert_eq!(result.pixels, [30, 20, 10, 255, 190, 140, 90, 255]);
        }
        // Pixel-center linear interpolation: x = 0, .25, .75, 1.
        let input = Raster {
            bounds: Rect {
                left: 0,
                top: 0,
                right: 2,
                bottom: 1,
            },
            pixels: vec![0, 0, 0, 0, 120, 80, 40, 160],
        };
        let result = ImageScale::new(2, 1)
            .unwrap()
            .pixels(input, &cancel)
            .unwrap();
        assert_eq!(
            &result.pixels[..16],
            &[
                0, 0, 0, 0, 30, 20, 10, 40, 90, 60, 30, 120, 120, 80, 40, 160
            ]
        );
    }
    #[test]
    fn shared_history_restore_and_crop_keep_exact_ratio() {
        use super::super::{annotation::Session, image_transform::Action};
        let full = Rect {
            left: -30,
            top: 7,
            right: 170,
            bottom: 407,
        };
        let mut session = Session::new();
        session.image_source = Some(full);
        session.image_pixel_parameters = true;
        let scale = ImageScale::new(3, 2).unwrap();
        assert!(session.resize_image(scale).unwrap());
        assert!(session.set_image_crop(
            Rect {
                right: 70,
                bottom: 207,
                ..full
            },
            full
        ));
        assert_eq!(session.image_scale, scale);
        assert!(session.orient_image(Orientation::identity().action(Action::Right)));
        assert_eq!(
            scale
                .bounds_size(session.image_crop.unwrap(), session.image_orientation)
                .unwrap(),
            [300, 150]
        );
        assert!(session.undo());
        assert!(session.undo());
        assert!(session.undo());
        assert!(session.can_redo());
        assert!(!session.resize_image(Default::default()).unwrap());
        assert!(session.can_redo());
        assert!(session.redo());
        let restored = session.restored_image();
        assert_eq!(restored.image_scale, scale);
        assert!(restored.image_pixel_parameters);
        assert!(!restored.can_undo());
        assert!(session.resize_image(Default::default()).unwrap());
        assert!(session.undo());
        assert_eq!(session.image_scale, scale);
        assert!(session.image_pixel_parameters);
        assert!(
            session
                .resize_image(ImageScale::new(40000000, 1).unwrap())
                .is_err()
        );
        assert_eq!(session.image_scale, scale);
    }
    #[test]
    fn exact_half_coverage_rounds_consistently_across_prime_width_intervals() {
        let mut pixels = [1, 1, 1, 255].repeat(321);
        pixels.extend([0, 0, 0, 255].repeat(321));
        let image = Raster {
            bounds: Rect {
                left: 0,
                top: 0,
                right: 321,
                bottom: 2,
            },
            pixels,
        };
        let resized = ImageScale::new(1, 2)
            .unwrap()
            .pixels(image, &AtomicBool::new(false))
            .unwrap();
        assert_eq!(resized.pixels, [1, 1, 1, 255].repeat(161));
        let source = Rect {
            left: 0,
            top: 0,
            right: 2000,
            bottom: 4000,
        };
        assert!(
            ImageScale::new(2, 1)
                .unwrap()
                .dimensions(2000, 4000)
                .is_ok()
        );
        assert!(
            ImageScale::new(2, 1)
                .unwrap()
                .validate(source, source, Orientation::identity())
                .is_err()
        );
        assert!(
            ImageScale::default()
                .validate(source, source, Orientation::identity())
                .is_ok()
        );
    }
}
