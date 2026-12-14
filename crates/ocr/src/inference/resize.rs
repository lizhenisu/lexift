//! image::resize builds a horizontal-width by destination-height RGBA32F
//! intermediate. A valid 40M-pixel thin strip could require tens of GiB.
//! Reverse the separable filter axes for such inputs without copying the source.
use image::{
    GenericImageView, Rgb, RgbImage,
    imageops::{FilterType, resize},
};

const MAX_INTERMEDIATE: u64 = 8 * 1024 * 1024; // 128 MiB at four f32 per pixel
struct Swapped<'a>(&'a RgbImage);
impl GenericImageView for Swapped<'_> {
    type Pixel = Rgb<u8>;
    fn dimensions(&self) -> (u32, u32) {
        (self.0.height(), self.0.width())
    }
    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        *self.0.get_pixel(y, x)
    }
}
pub(super) fn bounded(image: &RgbImage, width: u32, height: u32) -> RgbImage {
    if u64::from(image.width()) * u64::from(height) <= MAX_INTERMEDIATE {
        return resize(image, width, height, FilterType::Triangle);
    }
    // Both intermediates cannot exceed the bound: the product of their
    // sizes equals input (<=40M) times output (<=960x960) pixels.
    debug_assert!(u64::from(image.height()) * u64::from(width) <= MAX_INTERMEDIATE);
    let small = resize(&Swapped(image), height, width, FilterType::Triangle);
    RgbImage::from_fn(width, height, |x, y| *small.get_pixel(y, x))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wide_single_scanline_keeps_orientation_and_colors() {
        let original = RgbImage::from_fn(180_000, 1, |x, _| {
            if x < 90_000 {
                Rgb([20, 40, 80])
            } else {
                Rgb([200, 60, 10])
            }
        });
        let output = bounded(&original, 3_200, 48);
        assert_eq!(*output.get_pixel(2, 47), Rgb([20, 40, 80]));
        assert_eq!(*output.get_pixel(3100, 0), Rgb([200, 60, 10]));
    }
}
