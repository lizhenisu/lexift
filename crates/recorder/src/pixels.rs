//! Opaque BGRA to limited-range BT.709 NV12, with one rounding per 2x2 chroma cell.
#[cfg(target_arch = "x86_64")]
#[path = "pixels/avx2.rs"]
mod avx2;

#[cfg(test)]
#[path = "pixels/tests.rs"]
mod tests;

pub fn nv12(bgra: &[u8], w: usize, h: usize, out: &mut [u8]) {
    assert!(w.is_multiple_of(2) && h.is_multiple_of(2));
    assert_eq!(bgra.len(), w * h * 4);
    assert_eq!(out.len(), w * h * 3 / 2);
    let (y, uv) = out.split_at_mut(w * h);
    #[cfg(target_arch = "x86_64")]
    if w >= 16 && std::is_x86_feature_detected!("avx2") {
        // SAFETY: Runtime detection includes OS support for AVX register state.
        unsafe { avx2::convert(bgra, w, y, uv) };
        return;
    }
    scalar(bgra, w, y, uv);
}

fn scalar(bgra: &[u8], w: usize, y: &mut [u8], uv: &mut [u8]) {
    luma(bgra, y);
    for (rows, dst) in bgra.chunks_exact(w * 8).zip(uv.chunks_exact_mut(w)) {
        let (top, bottom) = rows.split_at(w * 4);
        chroma(top, bottom, dst);
    }
}

fn luma(bgra: &[u8], y: &mut [u8]) {
    for (dst, p) in y.iter_mut().zip(bgra.as_chunks::<4>().0) {
        *dst = (16
            + ((47 * u32::from(p[2]) + 157 * u32::from(p[1]) + 16 * u32::from(p[0]) + 128) >> 8))
            .min(235) as u8;
    }
}

fn chroma(top: &[u8], bottom: &[u8], chroma: &mut [u8]) {
    for ((a, b), dst) in top
        .as_chunks::<8>()
        .0
        .iter()
        .zip(bottom.as_chunks::<8>().0)
        .zip(chroma.as_chunks_mut::<2>().0)
    {
        let r = i32::from(a[2]) + i32::from(a[6]) + i32::from(b[2]) + i32::from(b[6]);
        let g = i32::from(a[1]) + i32::from(a[5]) + i32::from(b[1]) + i32::from(b[5]);
        let blue = i32::from(a[0]) + i32::from(a[4]) + i32::from(b[0]) + i32::from(b[4]);
        dst[0] = (128 + ((-26 * r - 86 * g + 112 * blue + 512) >> 10)).clamp(16, 240) as u8;
        dst[1] = (128 + ((112 * r - 102 * g - 10 * blue + 512) >> 10)).clamp(16, 240) as u8;
    }
}
