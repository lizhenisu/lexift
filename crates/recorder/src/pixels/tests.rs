use super::{nv12, scalar};

/// Limited-range BT.709, averaging chroma over each 2x2 block before rounding.
/// Input is the opaque physical desktop in BGRA order, with no alpha unpremultiply.
fn reference_nv12(bgra: &[u8], w: usize, h: usize, out: &mut [u8]) {
    assert!(w.is_multiple_of(2) && h.is_multiple_of(2));
    assert_eq!(bgra.len(), w * h * 4);
    assert_eq!(out.len(), w * h * 3 / 2);
    let (y, uv) = out.split_at_mut(w * h);
    for row in 0..h {
        for x in 0..w {
            let p = &bgra[(row * w + x) * 4..];
            y[row * w + x] = (16
                + ((47 * i32::from(p[2]) + 157 * i32::from(p[1]) + 16 * i32::from(p[0]) + 128)
                    >> 8))
                .clamp(16, 235) as u8;
        }
    }
    for row in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let mut r = 0;
            let mut g = 0;
            let mut b = 0;
            for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let p = &bgra[((row + dy) * w + x + dx) * 4..];
                r += i32::from(p[2]);
                g += i32::from(p[1]);
                b += i32::from(p[0]);
            }
            let offset = row / 2 * w + x;
            uv[offset] = (128 + ((-26 * r - 86 * g + 112 * b + 512) >> 10)).clamp(16, 240) as u8;
            uv[offset + 1] =
                (128 + ((112 * r - 102 * g - 10 * b + 512) >> 10)).clamp(16, 240) as u8;
        }
    }
}

#[test]
fn chunked_conversion_matches_independent_indexed_reference() {
    for (w, h) in [(2, 2), (14, 10), (1920, 1080)] {
        let mut seed = 0x81a7_12e9u32;
        let input: Vec<u8> = (0..w * h * 4)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as u8
            })
            .collect();
        let mut expected = vec![0; w * h * 3 / 2];
        let mut actual = expected.clone();
        reference_nv12(&input, w, h, &mut expected);
        nv12(&input, w, h, &mut actual);
        assert_eq!(actual, expected);
    }
}
#[test]
fn nv12_known_bt709_blocks_and_dimensions() {
    for (bgr, expected) in [
        ([0, 0, 0], [16, 128, 128]),
        ([255, 255, 255], [235, 128, 128]),
        ([0, 0, 255], [63, 102, 240]),
        ([255, 0, 0], [32, 240, 118]),
    ] {
        let src: Vec<_> = (0..4).flat_map(|_| [bgr[0], bgr[1], bgr[2], 255]).collect();
        let mut out = [0; 6];
        nv12(&src, 2, 2, &mut out);
        assert_eq!(&out[..4], &[expected[0]; 4]);
        assert_eq!(&out[4..], &expected[1..]);
    }
}

#[test]
fn tails_and_unaligned_regions_match_both_conversion_paths() {
    for w in (2..=130).step_by(2).chain([638, 1280, 1918, 1922, 2560]) {
        for h in [2, 6, 18] {
            let start = w / 2 % 31 + 1;
            let end = start + w * h * 3 / 2;
            let mut seed = ((w << 16) | h) as u32;
            let raw: Vec<_> = (0..w * h * 4 + start)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    (seed >> 24) as u8
                })
                .collect();
            let data = &raw[start..];
            let mut expected = vec![0xA5; end + 32];
            let mut portable = expected.clone();
            let mut actual = expected.clone();
            reference_nv12(data, w, h, &mut expected[start..end]);
            let (y, uv) = portable[start..end].split_at_mut(w * h);
            scalar(data, w, y, uv);
            nv12(data, w, h, &mut actual[start..end]);
            assert!(portable == expected, "portable {w}x{h}");
            assert!(actual == expected, "dispatched {w}x{h}");
        }
    }
}

#[test]
fn extremes_and_mixed_cells_keep_the_single_rounding_rule() {
    // Sweep every combination of black, white and primary/secondary colors
    // at the four positions of a cell. Vary alpha independently of color.
    let w = 2 * 8_usize.pow(4);
    let mut data = vec![0; w * 2 * 4];
    for cell in 0..w / 2 {
        for i in 0..4 {
            let color = cell >> (i * 3);
            let offset = (i / 2 * w + 2 * cell + i % 2) * 4;
            for channel in 0..3 {
                data[offset + channel] = if color & (1 << channel) == 0 { 0 } else { 255 };
            }
            data[offset + 3] = (cell * 4 + i) as u8;
        }
    }
    let mut expected = vec![0; w * 3];
    let mut actual = expected.clone();
    reference_nv12(&data, w, 2, &mut expected);
    nv12(&data, w, 2, &mut actual);
    assert!(actual == expected);
}

#[test]
#[ignore = "opt-in isolated release conversion comparison"]
fn nv12_release_cost() {
    use std::{hint::black_box, time::Instant};
    assert!(
        !black_box(cfg!(debug_assertions)),
        "Release measurements only"
    );
    #[cfg(target_arch = "x86_64")]
    eprintln!("avx2={}", std::is_x86_feature_detected!("avx2"));
    for (w, h) in [(640, 360), (1920, 1080), (1922, 1080), (2560, 1440)] {
        let mut seed = 271355u32;
        let data: Vec<u8> = (0..w * h * 4)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as u8
            })
            .collect();
        let mut a = vec![0; w * h * 3 / 2];
        let mut b = a.clone();
        let mut samples = [Vec::with_capacity(80), Vec::with_capacity(80)];
        for round in 0..84 {
            for index in [round % 2, 1 - round % 2] {
                let start = Instant::now();
                if index == 0 {
                    let (y, uv) = black_box(&mut a[..]).split_at_mut(w * h);
                    scalar(black_box(&data), w, y, uv);
                    black_box(&a);
                } else {
                    nv12(black_box(&data), w, h, black_box(&mut b));
                    black_box(&b);
                }
                let elapsed = start.elapsed().as_secs_f64() * 1e3;
                if round >= 4 {
                    samples[index].push(elapsed);
                }
            }
            assert!(a == b);
        }
        for (mut times, route) in samples.into_iter().zip(["scalar", "dispatch"]) {
            times.sort_unstable_by(f64::total_cmp);
            eprintln!(
                "{route} {w}x{h} samples={} median_ms={:.4} p95_ms={:.4}",
                times.len(),
                (times[39] + times[40]) / 2.,
                times[75]
            );
        }
    }
}
