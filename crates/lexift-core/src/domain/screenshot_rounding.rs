//! Shared corner coverage for the frozen screenshot preview and composed output.
use super::geometry::Rect;
use crate::{Error, Result};
use std::sync::atomic::{AtomicBool, Ordering};

pub fn limit(crop: Rect) -> u32 {
    (crop
        .right
        .saturating_sub(crop.left)
        .min(crop.bottom.saturating_sub(crop.top))
        .max(0) as u32
        / 2)
    .min(256)
}

/// Transfer fractional coverage at the four corners; interior pixels stay untouched.
/// The preview uses its dimmed desktop as a backdrop, export uses transparent pixels.
pub fn apply(
    pixels: &mut [u8],
    surface: Rect,
    crop: Rect,
    radius: u32,
    backdrop: Option<&[u8]>,
    cancelled: &AtomicBool,
) -> Result<()> {
    let r = radius.min(limit(crop)) as i32;
    if r == 0 {
        return Ok(());
    }
    let width = usize::try_from(i64::from(surface.right) - i64::from(surface.left)).unwrap_or(0);
    let height = usize::try_from(i64::from(surface.bottom) - i64::from(surface.top)).unwrap_or(0);
    if width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(pixels.len())
        || backdrop.is_some_and(|b| b.len() != pixels.len())
    {
        return Err(Error::new("Invalid screenshot rounding surface"));
    }
    for (top, cy, flip_y) in [
        (crop.top, crop.top + r, true),
        (crop.bottom - r, crop.bottom - r, false),
    ] {
        for y in top.max(surface.top)..(top + r).min(surface.bottom) {
            if cancelled.load(Ordering::Relaxed) {
                return Err(Error::new("Screenshot rounding cancelled"));
            }
            let dy = if flip_y { cy - y - 1 } else { y - cy } * 8;
            for (left, cx, flip_x) in [
                (crop.left, crop.left + r, true),
                (crop.right - r, crop.right - r, false),
            ] {
                for x in left.max(surface.left)..(left + r).min(surface.right) {
                    let dx = if flip_x { cx - x - 1 } else { x - cx } * 8;
                    let covered = corner_samples(r, dx, dy);
                    if covered == 16 {
                        continue;
                    }
                    let at = ((y - surface.top) as usize * width + (x - surface.left) as usize) * 4;
                    for channel in at..at + 4 {
                        let under = backdrop.map_or(0, |b| u16::from(b[channel]));
                        pixels[channel] =
                            ((u16::from(pixels[channel]) * covered + under * (16 - covered) + 8)
                                / 16) as u8;
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn corner_samples(radius: i32, dx: i32, dy: i32) -> u16 {
    let rr = (8 * radius).pow(2);
    if (dx + 7).pow(2) + (dy + 7).pow(2) <= rr {
        return 16;
    }
    if (dx + 1).pow(2) + (dy + 1).pow(2) > rr {
        return 0;
    }
    [1, 3, 5, 7]
        .into_iter()
        .map(|sy| {
            [1, 3, 5, 7]
                .into_iter()
                .filter(|&sx| (dx + sx).pow(2) + (dy + sy).pow(2) <= rr)
                .count() as u16
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounded_corners_preserve_interior_and_share_fractional_coverage_with_preview() {
        let crop = Rect {
            left: -41,
            top: -23,
            right: -1,
            bottom: 17,
        };
        let mut pixels = vec![220; 40 * 40 * 4];
        let mut preview = pixels.clone();
        let dark = vec![45; pixels.len()];
        let cancel = AtomicBool::new(false);
        apply(&mut pixels, crop, crop, 15, None, &cancel).unwrap();
        apply(&mut preview, crop, crop, 15, Some(&dark), &cancel).unwrap();
        assert_eq!(&pixels[..4], &[0; 4]);
        assert_eq!(&preview[..4], &[45; 4]);
        assert_eq!(
            &pixels[(20 * 40 + 20) * 4..(20 * 40 + 20) * 4 + 4],
            &[220; 4]
        );
        assert!(pixels.iter().any(|&v| v > 0 && v < 220));
        for y in 0..40 {
            for x in 0..40 {
                assert_eq!(pixels[(y * 40 + x) * 4], pixels[(y * 40 + 39 - x) * 4]);
                assert_eq!(pixels[(y * 40 + x) * 4], pixels[((39 - y) * 40 + x) * 4]);
            }
        }
    }
}
