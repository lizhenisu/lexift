//! Synthetic rows/columns are encoded into G+B, with a textured R check
//! channel. The consumer independently decodes each final physical pixel.
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
};

const WIDTH: u32 = 450;
const HEIGHT: u32 = 380;
const AREA: RECT = RECT {
    left: 600,
    top: 340,
    right: 1050,
    bottom: 720,
};
static MODE: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

/// Keep the original four commands unchanged. Pairs 5/6 and 7/8 simulate
/// changed fixed bands and ambiguous repeating content at positive offsets.
/// Larger offsets exercise growth limits without changing the viewport.
pub(super) fn valid_command(data: usize) -> bool {
    data == 0
        || ((1..=4).contains(&(data / 10000)) && data % 10000 <= 4096)
        || ((5..=8).contains(&(data / 10000)) && (1..=4096).contains(&(data % 10000)))
        || ((1..=2).contains(&(data / 100000)) && data % 100000 <= 32768)
}

pub fn set(hwnd: HWND, slot: usize, data: usize) -> bool {
    if !valid_command(data) {
        return false;
    }
    MODE[slot].store(data as u32, Ordering::Release);
    // SAFETY: This callback repaints its own bounded synthetic document.
    unsafe { InvalidateRect(hwnd, &AREA, 0) != 0 && UpdateWindow(hwnd) != 0 }
}

pub fn wheel(hwnd: HWND, slot: usize, horizontal: bool, n: i32) {
    let mode = MODE[slot].load(Ordering::Acquire) as usize;
    if (horizontal && mode / 10000 == 2) || (!horizontal && mode / 10000 == 1) {
        let current = (mode % 10000) as i32;
        let next = (current + if horizontal { n } else { -n }).clamp(0, 4096);
        set(hwnd, slot, mode / 10000 * 10000 + next as usize);
    }
}

pub(super) fn image(mode: u32) -> Vec<[u8; 4]> {
    let block = if mode >= 100000 { 100000 } else { 10000 };
    let kind = mode / block;
    let offset = mode % block;
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let (n, across, extent) = if matches!(kind, 1 | 3 | 5 | 7) {
                (y, x, HEIGHT)
            } else {
                (x, y, WIDTH)
            };
            if matches!(kind, 3 | 4) {
                // Registration texture is independent of text. Every row
                // remains unique even between the first and last captions.
                let cross = if kind == 3 { WIDTH } else { HEIGHT };
                let tone = if across < 34 || across + 34 >= cross {
                    let index = n + offset;
                    let seed = index.wrapping_mul(0x9e3779b9).rotate_left(across % 31)
                        ^ across.wrapping_mul(0x85ebca6b);
                    201 + (seed % 54) as u8
                } else {
                    255
                };
                pixels.push([tone, tone, tone, 255]);
                continue;
            }
            let changed = if matches!(kind, 5 | 6) { 0x3800 } else { 0 };
            let id = if n < 24 {
                (0xf000 + n) ^ changed
            } else if n >= extent - 16 {
                (0xa000 + n - (extent - 16)) ^ changed
            } else if matches!(kind, 7 | 8) {
                240 + (offset + n - 24) % 8
            } else {
                offset + n - 24
            };
            let texture = (id * 67) ^ (across * 113);
            pixels.push([(id >> 8) as u8, id as u8, texture as u8, 255]);
        }
    }
    pixels
}
pub fn paint(dc: HDC, slot: usize) {
    let mode = MODE[slot].load(Ordering::Acquire);
    if mode == 0 {
        return;
    }
    let pixels = image(mode);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: WIDTH as i32,
            biHeight: -(HEIGHT as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: A fresh, contiguous, top-down BGRA buffer of WIDTH * HEIGHT.
    unsafe {
        SetDIBitsToDevice(
            dc,
            AREA.left,
            AREA.top,
            WIDTH,
            HEIGHT,
            0,
            0,
            0,
            HEIGHT,
            pixels.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
        );
        if matches!(mode / 10000, 3 | 4) {
            captions(dc, mode / 10000 == 4, (mode % 10000) as i32);
        }
    }
}

fn captions(dc: HDC, horizontal: bool, offset: i32) {
    // SAFETY: This DC belongs to the synthetic WM_PAINT above. Bound all
    // drawing to the document and restore the selection before deletion.
    unsafe {
        let level = SaveDC(dc);
        if level == 0 {
            return;
        }
        IntersectClipRect(dc, AREA.left, AREA.top, AREA.right, AREA.bottom);
        let font = CreateFontW(
            -36,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.into(),
            OUT_DEFAULT_PRECIS.into(),
            CLIP_DEFAULT_PRECIS.into(),
            ANTIALIASED_QUALITY.into(),
            DEFAULT_PITCH.into(),
            windows_sys::core::w!("Microsoft YaHei"),
        );
        if !font.is_null() {
            SelectObject(dc, font);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0);
            for (tail, text) in [(false, "Morning light"), (true, "Evening sky")] {
                let (x, y) = if horizontal {
                    (
                        (if tail { 590 } else { 20 }) - offset,
                        if tail { 226 } else { 74 },
                    )
                } else {
                    (68, (if tail { 664 } else { 18 }) - offset)
                };
                let mut line = RECT {
                    left: AREA.left + x,
                    top: AREA.top + y,
                    right: AREA.left + x + 315,
                    bottom: AREA.top + y + 70,
                };
                let label: Vec<_> = text.encode_utf16().collect();
                DrawTextW(
                    dc,
                    label.as_ptr(),
                    label.len() as i32,
                    &mut line,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }
        RestoreDC(dc, level);
        if !font.is_null() {
            DeleteObject(font);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lexift_capture::{
        Error, Raster, Rect,
        long_capture::{Axis, Feedback, Stitcher},
    };
    use std::sync::{Arc, atomic::AtomicBool};

    #[test]
    fn unstable_document_commands_are_bounded_and_preserve_their_other_region() {
        for pair in [5, 6, 7, 8] {
            assert!(!valid_command(pair * 10000));
            assert!(valid_command(pair * 10000 + 1));
            assert!(valid_command(pair * 10000 + 4096));
            assert!(!valid_command(pair * 10000 + 4097));
        }
        for (regular, fixed, periodic) in [(10000, 50000, 70000), (20000, 60000, 80000)] {
            let plain = image(regular + 319);
            let changed = image(fixed + 319);
            let repeating = image(periodic + 319);
            assert_eq!(repeating, image(periodic + 327));
            assert_ne!(repeating, image(periodic + 322));
            let vertical = regular == 10000;
            let extent = if vertical { HEIGHT } else { WIDTH } as usize;
            for (i, pixel) in plain.iter().enumerate() {
                let n = if vertical {
                    i / WIDTH as usize
                } else {
                    i % WIDTH as usize
                };
                let fixed_band = n < 24 || n >= extent - 16;
                assert_eq!(pixel != &changed[i], fixed_band);
                assert_eq!(pixel == &repeating[i], fixed_band);
            }
        }
    }

    #[test]
    fn unstable_documents_reject_header_changes_and_repeated_rows_on_both_axes() {
        let stop = AtomicBool::new(false);
        for (axis, normal, changed, periodic) in [
            (Axis::Vertical, 10000, 50000, 70000),
            (Axis::Horizontal, 20000, 60000, 80000),
        ] {
            let make = |code| {
                Arc::new(Raster {
                    bounds: Rect::new(0, 0, WIDTH as i32, HEIGHT as i32),
                    pixels: image(code)
                        .into_iter()
                        .flat_map(|[b, g, r, a]| [r, g, b, a])
                        .collect(),
                })
            };
            let mut document = Stitcher::from_capture(make(normal + 240), axis, &stop).unwrap();
            assert_eq!(
                document.push(make(normal + 319), &stop).unwrap(),
                Feedback::Accepted
            );
            let kept = document.flatten(&stop).unwrap();
            assert_eq!(
                document.push(make(changed + 368), &stop).unwrap(),
                Feedback::Uncertain
            );
            assert_eq!(document.flatten(&stop).unwrap().pixels, kept.pixels);
            assert_eq!(
                document.push(make(normal + 319), &stop).unwrap(),
                Feedback::Unchanged
            );
            assert_eq!(
                document.push(make(normal + 368), &stop).unwrap(),
                Feedback::Accepted
            );

            let first = make(periodic + 240);
            let mut repeating = Stitcher::from_capture(first.clone(), axis, &stop).unwrap();
            assert_eq!(
                repeating.push(make(periodic + 243), &stop).unwrap(),
                Feedback::Uncertain
            );
            assert_eq!(repeating.flatten(&stop).unwrap().pixels, first.pixels);
        }
    }

    #[test]
    fn bound_validation_precedes_buffer_budget() {
        for (width, height, message) in [
            (8000usize, 4000usize, "Long capture buffer limit"),
            (57041, 561, "Invalid long capture frame"),
        ] {
            // 32,000,000 and 32,000,001 pixels. A fully populated packet
            // avoids rejection merely due to a short test buffer.
            let source = Raster {
                bounds: Rect::new(0, 0, width as i32, height as i32),
                pixels: vec![0; width * height * 4],
            };
            assert_eq!(
                Stitcher::new(Arc::new(source)).err(),
                Some(Error::new(message))
            );
        }
    }

    #[test]
    fn real_document_encoding_stops_one_pixel_after_the_last_publishable_span() {
        let stop = AtomicBool::new(false);
        for (axis, w, h) in [
            (Axis::Vertical, 200usize, 380usize),
            (Axis::Vertical, 450, 380),
            (Axis::Horizontal, 450, 200),
            (Axis::Horizontal, 450, 380),
        ] {
            let horizontal = axis == Axis::Horizontal;
            let frame = |offset: usize| {
                let base = if horizontal { 200000 } else { 100000 };
                let source = image(base + offset as u32);
                let mut pixels = Vec::with_capacity(w * h * 4);
                for row in source.chunks_exact(WIDTH as usize).take(h) {
                    for &[b, g, r, a] in &row[..w] {
                        pixels.extend([r, g, b, a]);
                    }
                }
                Arc::new(Raster {
                    bounds: Rect::new(-500, 90, w as i32 - 500, h as i32 + 90),
                    pixels,
                })
            };
            let (initial, thickness) = if horizontal { (w, h) } else { (h, w) };
            let limit = 32768.min((512 * 1024 * 1024 - 16 * w * h) / (48 * thickness));
            let mut stitch = Stitcher::from_capture(frame(0), axis, &stop).unwrap();
            let mut span = initial;
            while span < limit {
                span = limit.min(span + 140);
                assert_eq!(
                    stitch.push(frame(span - initial), &stop).unwrap(),
                    Feedback::Accepted,
                    "{horizontal} {span}"
                );
            }
            let dimensions = if horizontal { (span, h) } else { (w, span) };
            assert_eq!(stitch.size(), dimensions);
            assert_eq!(
                stitch.push(frame(span + 1 - initial), &stop).unwrap(),
                Feedback::Limit
            );
            assert_eq!(stitch.size(), dimensions);
            let output = stitch.flatten(&stop).unwrap();
            assert_eq!(output.pixels.len(), span * thickness * 4);
            // Verify both static edges and every line's encoded body ID.
            for pos in 0..span {
                let index = if horizontal { pos } else { pos * w };
                let pair = &output.pixels[index * 4 + 1..index * 4 + 3];
                let id = if pos < 24 {
                    61440 + pos
                } else if pos >= span - 16 {
                    40960 + pos + 16 - span
                } else {
                    pos - 24
                };
                assert_eq!(u16::from_le_bytes([pair[0], pair[1]]) as usize, id);
            }
        }
    }

    #[test]
    fn legacy_document_and_stress_encoding_are_identical_at_equal_offsets() {
        for axis in [1, 2] {
            for offset in [0, 97, 240, 313, 361, 379, 482, 537, 4096] {
                let old = axis * 10000 + offset;
                let extended = axis * 100000 + offset;
                assert!(valid_command(old) && valid_command(extended));
                assert_eq!(image(old as u32), image(extended as u32));
            }
            assert!(valid_command(axis * 100000 + 32768));
            assert!(!valid_command(axis * 100000 + 32769));
        }
        for invalid in [1, 14097, 44097, 50000, 99999, 140000, 300000, usize::MAX] {
            assert!(!valid_command(invalid));
        }
    }
}
