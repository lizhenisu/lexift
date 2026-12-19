use super::*;

fn dimensions(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let (w, h, x, y) = (
        u64::from(w),
        u64::from(h),
        u64::from(max_w),
        u64::from(max_h),
    );
    if w <= x && h <= y {
        (w as u32, h as u32)
    } else if x * h <= y * w {
        (x as u32, (h * x / w).max(1) as u32)
    } else {
        ((w * y / h).max(1) as u32, y as u32)
    }
}
/// Downsample in premultiplied space to prevent fully transparent RGB from
/// tinting an adjacent opaque edge. Storage remains straight BGRA for GPUI.
fn preview(
    image: &Image,
    max_w: u32,
    max_h: u32,
    cancel: &AtomicBool,
) -> Result<(RgbaImage, bool)> {
    let (w, h) = dimensions(image.width(), image.height(), max_w, max_h);
    let (width, height) = (image.width() as usize, image.height() as usize);
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(w as usize * h as usize * 4)
        .map_err(|_| Error::TooLarge)?;
    let (w, h) = (w as usize, h as usize);
    let mut has_transparency = false;
    for y in 0..h {
        check(cancel)?;
        let y1 = y * height / h;
        let y2 = (y + 1) * height / h;
        for x in 0..w {
            let x1 = x * width / w;
            let x2 = (x + 1) * width / w;
            let mut sum = [0_u64; 4];
            for j in y1..y2 {
                let row = &image.pixels[(j * width + x1) * 4..(j * width + x2) * 4];
                for pixel in row.as_chunks::<4>().0 {
                    let a = u64::from(pixel[3]);
                    for i in 0..3 {
                        sum[i] += u64::from(pixel[i]) * a;
                    }
                    sum[3] += a;
                }
            }
            let count = ((y2 - y1) * (x2 - x1)) as u64;
            let alpha = sum[3];
            let channel = |i: usize| ((sum[i] + alpha / 2) / alpha.max(1)) as u8;
            let opacity = ((alpha + count / 2) / count) as u8;
            has_transparency |= opacity < 255;
            bytes.extend_from_slice(&[channel(2), channel(1), channel(0), opacity]);
        }
    }
    let bitmap = RgbaImage::from_raw(w as u32, h as u32, bytes).ok_or(Error::Invalid)?;
    Ok((bitmap, has_transparency))
}
pub(super) fn prepare(image: &Image, cancel: &AtomicBool) -> Result<Preview> {
    let (thumb, _) = preview(image, 128, 96, cancel)?;
    let (large, has_transparency) = preview(image, 960, 720, cancel)?;
    Ok(Preview {
        thumb,
        large,
        has_transparency,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lexift_capture::Rect;

    #[test]
    fn transparent_colours_never_tint_adjacent_edges_or_change_the_original_rgba() {
        let rgba = [
            250, 0, 0, 0, 14, 72, 120, 255, 14, 0, 0, 51, 255, 0, 0, 204, 1, 2, 3, 0, 90, 80, 70, 0,
        ];
        let raw = Image::new(Rect::new(-7, -6, -1, -5), rgba.to_vec()).unwrap();
        let (small, transparent) = preview(&raw, 3, 1, &AtomicBool::new(false)).unwrap();
        assert!(transparent);
        assert_eq!(
            small.as_raw().as_slice(),
            [120, 72, 14, 128, 0, 0, 207, 128, 0, 0, 0, 0]
        );
        assert_eq!(raw.pixels.as_ref(), rgba);
    }
}
