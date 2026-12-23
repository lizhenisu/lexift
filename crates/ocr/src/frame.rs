//! Borrow the validated input for one request. Detection needs a single
//! strip and the reader needs only its current batch, never another full
//! RGB copy of a long RGBA page.
use crate::{Error, Result, cancelled, tiles::Bounds, validate};
use image::RgbImage;
use std::sync::atomic::AtomicBool;

pub(super) struct Frame<'a> {
    width: u32,
    height: u32,
    pixels: &'a [u8],
}

impl<'a> Frame<'a> {
    pub(super) fn new(width: u32, height: u32, pixels: &'a [u8]) -> Result<Self> {
        validate(width, height, pixels)?;
        Ok(Self {
            width,
            height,
            pixels,
        })
    }
    pub(super) fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub(super) fn read(
        &self,
        (left, top, right, bottom): Bounds,
        cancel: &AtomicBool,
    ) -> Result<RgbImage> {
        cancelled(cancel)?;
        if top >= bottom || left >= right || right > self.width || bottom > self.height {
            return Err(Error::InvalidImage);
        }
        // validate() caps the whole frame at 40 million pixels. Every
        // byte range computed below lies within that verified buffer.
        let (w, h) = (right - left, bottom - top);
        let stride = self.width as usize * 4;
        let span = &self.pixels[top as usize * stride..bottom as usize * stride];
        let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
        if w == self.width {
            composite(&mut rgb, span, cancel)?;
        } else {
            for row in span.chunks_exact(stride) {
                composite(
                    &mut rgb,
                    &row[left as usize * 4..right as usize * 4],
                    cancel,
                )?;
            }
        }
        RgbImage::from_raw(w, h, rgb).ok_or(Error::InvalidImage)
    }
}

fn composite(rgb: &mut Vec<u8>, rgba: &[u8], cancel: &AtomicBool) -> Result<()> {
    for part in rgba.chunks(65536) {
        cancelled(cancel)?;
        for &[r, g, b, a] in part.as_chunks::<4>().0 {
            if a == 255 {
                rgb.extend_from_slice(&[r, g, b]);
            } else {
                let blend = |v: u8| 255 - (((255 - u16::from(v)) * u16::from(a) + 127) / 255) as u8;
                rgb.extend_from_slice(&[blend(r), blend(g), blend(b)]);
            }
        }
    }
    Ok(())
}

/// No glyph can be distinguished on an exactly constant background.
/// Do not apply contrast thresholds to faint or translucent text.
pub(super) fn featureless(image: &RgbImage, cancel: &AtomicBool) -> Result<bool> {
    let raw = image.as_raw();
    let first = raw.get(..3).ok_or(Error::InvalidImage)?;
    for block in raw.chunks(3 * 16384) {
        cancelled(cancel)?;
        if block.as_chunks::<3>().0.iter().any(|p| p != first) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NEVER;
    #[test]
    fn clipped_rows_match_original_straight_alpha_compositing() {
        let pixels: Vec<_> = (0..7 * 13 * 4).map(|i| (i * 59) as u8).collect();
        let page = Frame::new(7, 13, &pixels).unwrap();
        let original = page.read((0, 0, 7, 13), &NEVER).unwrap();
        for (x, y, r, b) in [
            (0, 3, 7, 13),
            (2, 4, 7, 5),
            (0, 0, 2, 2),
            (1, 2, 5, 11),
            (6, 12, 7, 13),
        ] {
            let expected = image::imageops::crop_imm(&original, x, y, r - x, b - y).to_image();
            assert!(page.read((x, y, r, b), &NEVER).unwrap() == expected);
        }
        for area in [(0, 0, 8, 1), (1, 1, 1, 1), (1, 1, 2, 14), (1, 3, 2, 2)] {
            assert_eq!(page.read(area, &NEVER).err(), Some(Error::InvalidImage));
        }
        assert!(Frame::new(3, 1, &[0; 11]).is_err());
        assert_eq!(page.dimensions(), (7, 13));
        assert_eq!(
            page.read((0, 0, 7, 13), &AtomicBool::new(true)).err(),
            Some(Error::Cancelled)
        );
    }
    #[test]
    fn no_threshold_for_low_contrast_at_the_bottom_of_a_blank_strip() {
        let mut strip = RgbImage::from_pixel(257, 512, image::Rgb([249, 246, 252]));
        assert!(featureless(&strip, &NEVER).unwrap());
        strip.get_pixel_mut(256, 511).0[1] += 1;
        assert!(!featureless(&strip, &NEVER).unwrap());
        assert_eq!(
            featureless(&strip, &AtomicBool::new(true)),
            Err(Error::Cancelled)
        );
    }
}
