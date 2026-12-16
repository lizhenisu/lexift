//! Convert decoded, packed NV12 at an even pixel boundary into straight RGBA.
use crate::{Error, FrameCrop, Result, export::check};
use lexift_capture::{Image, Rect};
use std::sync::atomic::AtomicBool;

pub fn rgba(
    input: &[u8],
    (stride, rows): (usize, usize),
    crop: FrameCrop,
    cancel: &AtomicBool,
) -> Result<Image> {
    let (w, h) = crop.size();
    if w == 0
        || h == 0
        || crop.right as usize > stride
        || crop.bottom as usize > rows
        || (crop.left | crop.top | w | h) & 1 != 0
        || !stride.is_multiple_of(2)
        || !rows.is_multiple_of(2)
        || stride
            .checked_mul(rows)
            .and_then(|s| s.checked_mul(3))
            .map(|n| n / 2)
            != Some(input.len())
    {
        return Err(Error::Decode);
    }
    let bytes = (w as usize)
        .checked_mul(h as usize)
        .and_then(|s| s.checked_mul(4))
        .filter(|&n| n <= 32 * 1024 * 1024)
        .ok_or(Error::Decode)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(bytes).map_err(|_| Error::Decode)?;
    pixels.resize(bytes, 0);
    let (plane, chroma) = input.split_at(stride * rows);
    for (i, row) in pixels.chunks_exact_mut(w as usize * 4).enumerate() {
        check(cancel)?;
        let offset = (i + crop.top as usize) * stride + crop.left as usize;
        let uv = (i + crop.top as usize) / 2 * stride + crop.left as usize;
        let luma = &plane[offset..offset + w as usize];
        let c = &chroma[uv..uv + w as usize];
        for ((out, ys), pair) in row
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip(luma.as_chunks::<2>().0)
            .zip(c.as_chunks::<2>().0)
        {
            let u = i32::from(pair[0]) - 128;
            let v = i32::from(pair[1]) - 128;
            let rgb = |y: u8| {
                let y = (i32::from(y) - 16) * 298 + 128;
                let clip = |n: i32| (n >> 8).clamp(0, 255) as u8;
                [
                    clip(y + 459 * v),
                    clip(y - 55 * u - 136 * v),
                    clip(y + 541 * u),
                    255,
                ]
            };
            out[..4].copy_from_slice(&rgb(ys[0]));
            out[4..].copy_from_slice(&rgb(ys[1]));
        }
    }
    Ok(Image {
        bounds: Rect::new(0, 0, w as i32, h as i32),
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nv12_crop_keeps_the_last_pair_clear_of_external_chroma() {
        let mut nv12 = vec![32; 8 * 4];
        nv12.extend_from_slice(&[128, 128, 240, 118, 240, 118, 102, 240].repeat(2));
        let crop = FrameCrop {
            left: 2,
            top: 0,
            right: 6,
            bottom: 4,
        };
        let output = rgba(&nv12, (8, 4), crop, &AtomicBool::new(false)).unwrap();
        assert!(
            output
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[0] <= 2 && p[1] <= 2 && p[2] > 250 && p[3] == 255)
        );
        assert!(
            rgba(
                &nv12,
                (8, 4),
                FrameCrop { left: 1, ..crop },
                &AtomicBool::new(false)
            )
            .is_err()
        );
        assert!(rgba(&nv12[..42], (8, 4), crop, &AtomicBool::new(false)).is_err());
    }
}
