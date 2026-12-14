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
    if data != 0 && (!(1..=2).contains(&(data / 10000)) || data % 10000 > 4096) {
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
            let (n, across, extent) = if mode / 10000 == 1 {
                (y, x, HEIGHT)
            } else {
                (x, y, WIDTH)
            };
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
    }
}
