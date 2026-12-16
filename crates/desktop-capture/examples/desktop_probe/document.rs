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

pub fn set(hwnd: HWND, slot: usize, data: usize) -> bool {
    if data != 0 && (!(1..=4).contains(&(data / 10000)) || data % 10000 > 4096) {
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
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let (n, across, extent) = if matches!(mode / 10000, 1 | 3) {
                (y, x, HEIGHT)
            } else {
                (x, y, WIDTH)
            };
            if mode / 10000 >= 3 {
                // Registration texture is independent of text. Every row
                // remains unique even between the first and last captions.
                let cross = if mode / 10000 == 3 { WIDTH } else { HEIGHT };
                let tone = if across < 34 || across + 34 >= cross {
                    let index = n + mode % 10000;
                    let seed = index.wrapping_mul(0x9e3779b9).rotate_left(across % 31)
                        ^ across.wrapping_mul(0x85ebca6b);
                    201 + (seed % 54) as u8
                } else {
                    255
                };
                pixels.push([tone, tone, tone, 255]);
                continue;
            }
            let id = if n < 24 {
                0xf000 + n
            } else if n >= extent - 16 {
                0xa000 + n - (extent - 16)
            } else {
                mode % 10000 + n - 24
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
        if mode / 10000 >= 3 {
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
