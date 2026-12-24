//! Convert two rows in blocks of 16 pixels. Integer coefficients, sample
//! positions and the rounding step are shared with the portable conversion.
use std::arch::x86_64::*;

#[target_feature(enable = "avx2")]
pub(super) fn convert(bgra: &[u8], w: usize, y: &mut [u8], uv: &mut [u8]) {
    for ((rows, y_rows), chroma) in bgra
        .chunks_exact(8 * w)
        .zip(y.chunks_exact_mut(2 * w))
        .zip(uv.chunks_exact_mut(w))
    {
        let (top, bottom) = rows.split_at(w * 4);
        let (upper, lower) = y_rows.split_at_mut(w);
        let (a, a_tail) = top.as_chunks::<64>();
        let (b, b_tail) = bottom.as_chunks::<64>();
        let (u, u_tail) = upper.as_chunks_mut::<16>();
        let (l, l_tail) = lower.as_chunks_mut::<16>();
        let (c, c_tail) = chroma.as_chunks_mut::<16>();
        for ((((a, b), u), l), c) in a.iter().zip(b).zip(u).zip(l).zip(c) {
            block(a, b, u, l, c);
        }
        if !a_tail.is_empty() {
            super::luma(a_tail, u_tail);
            super::luma(b_tail, l_tail);
            super::chroma(a_tail, b_tail, c_tail);
        }
    }
}

#[inline]
#[target_feature(enable = "avx2")]
fn block(
    a: &[u8; 64],
    b: &[u8; 64],
    upper: &mut [u8; 16],
    lower: &mut [u8; 16],
    uv: &mut [u8; 16],
) {
    // SAFETY: Each input contains two complete 32-byte loads. Unaligned
    // regions are valid, including a final block at the end of a scanline.
    let (a0, a1, b0, b1) = unsafe {
        (
            _mm256_loadu_si256(a.as_ptr().cast()),
            _mm256_loadu_si256(a.as_ptr().add(32).cast()),
            _mm256_loadu_si256(b.as_ptr().cast()),
            _mm256_loadu_si256(b.as_ptr().add(32).cast()),
        )
    };
    let (y0, uv0) = eight(a0, b0);
    let (y1, uv1) = eight(a1, b1);

    // Each 128-bit lane holds four upper Y, four lower Y. Join by row.
    let y = _mm256_permutevar8x32_epi32(
        _mm256_packus_epi16(y0, y1),
        _mm256_setr_epi32(0, 4, 2, 6, 1, 5, 3, 7),
    );
    // Each lane holds U0 U1 V0 V1 U4 U5 V4 V5 in 16-bit elements.
    let pairs = _mm256_shuffle_epi8(
        _mm256_packs_epi32(uv0, uv1),
        _mm256_broadcastsi128_si256(_mm_setr_epi8(
            0, 4, 2, 6, 8, 12, 10, 14, -1, -1, -1, -1, -1, -1, -1, -1,
        )),
    );
    let packed = _mm256_permutevar8x32_epi32(pairs, _mm256_setr_epi32(0, 4, 1, 5, 0, 0, 0, 0));
    // SAFETY: Each output is a separate 16-byte array. No padding is written.
    unsafe {
        _mm_storeu_si128(upper.as_mut_ptr().cast(), _mm256_castsi256_si128(y));
        _mm_storeu_si128(lower.as_mut_ptr().cast(), _mm256_extracti128_si256::<1>(y));
        _mm_storeu_si128(uv.as_mut_ptr().cast(), _mm256_castsi256_si128(packed));
    }
}

#[inline]
#[target_feature(enable = "avx2")]
fn eight(top: __m256i, bottom: __m256i) -> (__m256i, __m256i) {
    // Duplicate G instead of alpha. Splitting 157 into 80 + 77 keeps
    // both partial sums below i16::MAX for the saturating multiply-add.
    let bgrg = _mm256_broadcastsi128_si256(_mm_setr_epi8(
        0, 1, 2, 1, 4, 5, 6, 5, 8, 9, 10, 9, 12, 13, 14, 13,
    ));
    let weights = _mm256_set1_epi32(i32::from_le_bytes([16, 80, 47, 77]));
    let y0 = _mm256_maddubs_epi16(_mm256_shuffle_epi8(top, bgrg), weights);
    let y1 = _mm256_maddubs_epi16(_mm256_shuffle_epi8(bottom, bgrg), weights);
    // The unsigned sum including bias fits in 16 bits (60,324 at white).
    let y = _mm256_srli_epi16::<8>(_mm256_add_epi16(
        _mm256_hadd_epi16(y0, y1),
        _mm256_set1_epi16(16 * 256 + 128),
    ));

    // Sum each channel over all four pixels before multiplying or rounding.
    let adjacent = _mm256_broadcastsi128_si256(_mm_setr_epi8(
        0, 4, 1, 5, 2, 6, 3, 7, 8, 12, 9, 13, 10, 14, 11, 15,
    ));
    let ones = _mm256_set1_epi8(1);
    let sum = _mm256_add_epi16(
        _mm256_maddubs_epi16(_mm256_shuffle_epi8(top, adjacent), ones),
        _mm256_maddubs_epi16(_mm256_shuffle_epi8(bottom, adjacent), ones),
    );
    let u = _mm256_madd_epi16(
        sum,
        _mm256_setr_epi16(
            112, -86, -26, 0, 112, -86, -26, 0, 112, -86, -26, 0, 112, -86, -26, 0,
        ),
    );
    let v = _mm256_madd_epi16(
        sum,
        _mm256_setr_epi16(
            -10, -102, 112, 0, -10, -102, 112, 0, -10, -102, 112, 0, -10, -102, 112, 0,
        ),
    );
    // Adding the bias before shifting gives a positive result in 16..=240.
    let uv = _mm256_srli_epi32::<10>(_mm256_add_epi32(
        _mm256_hadd_epi32(u, v),
        _mm256_set1_epi32(128 * 1024 + 512),
    ));
    (y, uv)
}
