//! The only input handles are private, never displayed, and created here.
//! This test neither queries the current pointer nor installs a cursor.
use super::{Bitmap, HCURSOR, Memory, Point, Rect, Selected, decode, format};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Graphics::Gdi::{
        CreateBitmap, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, GdiFlush, SelectObject,
    },
    System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources},
    UI::WindowsAndMessaging::{CreateIconIndirect, DI_NORMAL, DestroyCursor, DrawIconEx, ICONINFO},
};

const POS: Point = Point { x: -23, y: -45 };
const AREA: Rect = Rect::new(-26, -50, -10, -34);
const BASE: [u8; 4] = [40, 100, 200, 77];

struct Owned(HCURSOR);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: This is the non-shared, non-installed result of our own
        // CreateIconIndirect with fIcon = FALSE. It has exactly one owner.
        unsafe { DestroyCursor(self.0) };
    }
}

fn mask(mono: bool) -> Bitmap {
    // One 16-bit word per scan line. The upper monochrome plane is AND.
    // The lower plane inverts every other column. The color mask is empty.
    let mut bits = [0u8; 64];
    if mono {
        bits[..32].fill(255);
        bits[32..].fill(0x55);
    }
    let h = if mono { 32 } else { 16 };
    // SAFETY: The private input covers both word-aligned planes.
    let bitmap = Bitmap(unsafe { CreateBitmap(16, h, 1, 1, bits.as_ptr().cast()) });
    assert!(!bitmap.0.is_null());
    bitmap
}

fn dib() -> (Bitmap, *mut [u8; 4]) {
    let mut ptr = null_mut();
    // SAFETY: This top-down DIB has exactly 16*16 writable BGRA pixels
    // and has never been selected into a DC.
    let bitmap = Bitmap(unsafe {
        CreateDIBSection(
            null_mut(),
            &format(16, 16),
            DIB_RGB_COLORS,
            &mut ptr,
            null_mut(),
            0,
        )
    });
    assert!(!bitmap.0.is_null() && !ptr.is_null());
    (bitmap, ptr.cast())
}

fn fixture(mono: bool) -> Owned {
    let mask = mask(mono);
    let color = if mono {
        Bitmap(null_mut())
    } else {
        let (bitmap, ptr) = dib();
        // SAFETY: The bitmap owns the 16 by 16 buffer until icon creation.
        let pixels = unsafe { std::slice::from_raw_parts_mut(ptr, 16 * 16) };
        for (i, p) in pixels.iter_mut().enumerate() {
            *p = match i % 4 {
                0 => [0; 4],
                // CreateIconIndirect interprets these DIB colors as straight
                // BGRA. Test both full red and half red at the same opacity.
                1 if i % 8 == 1 => [0, 0, 255, 128],
                1 => [0, 0, 128, 128],
                2 => [23, 53, 97, 255],
                _ => [255, 0, 0, 255],
            };
        }
        bitmap
    };
    // SAFETY: The two caller-owned images remain valid until this function
    // returns. The new cursor owns its copies and never enters a user window.
    let handle = unsafe {
        CreateIconIndirect(&ICONINFO {
            fIcon: 0,
            xHotspot: 3,
            yHotspot: 5,
            hbmMask: mask.0,
            hbmColor: color.0,
        })
    };
    assert!(!handle.is_null());
    Owned(handle)
}

fn direct(icon: &Owned) -> Vec<[u8; 4]> {
    let (bitmap, ptr) = dib();
    // SAFETY: Our DIB is never attached to a window. Fill before selecting
    // it, flush before reading it and retire the private DC before the DIB.
    unsafe {
        std::slice::from_raw_parts_mut(ptr, 16 * 16).fill([BASE[0], BASE[1], BASE[2], 255]);
        let dc = Memory(CreateCompatibleDC(null_mut()));
        assert!(!dc.0.is_null());
        let previous = SelectObject(dc.0, bitmap.0);
        assert!(!previous.is_null() && previous as isize != -1);
        let selected = Selected { dc, previous };
        assert_ne!(
            DrawIconEx(
                selected.dc.0,
                0,
                0,
                icon.0,
                16,
                16,
                0,
                null_mut(),
                DI_NORMAL
            ),
            0
        );
        assert_ne!(GdiFlush(), 0);
        std::slice::from_raw_parts(ptr, 16 * 16).to_vec()
    }
}

fn counts() -> (u32, u32) {
    // SAFETY: Flush this test thread and inspect counts for this process only.
    unsafe {
        assert_ne!(GdiFlush(), 0);
        let process = GetCurrentProcess();
        (
            GetGuiResources(process, GR_GDIOBJECTS),
            GetGuiResources(process, GR_USEROBJECTS),
        )
    }
}

fn exercise(mono: bool) {
    let icon = fixture(mono);
    let live = counts();
    let outside = Rect::new(AREA.right, AREA.top, AREA.right + 1, AREA.bottom);
    assert!(decode(icon.0, POS, Some(outside)).is_none());
    assert_eq!(counts(), live);
    // The hotspot is outside this narrow visible sliver.
    let edge = Rect::new(AREA.left, AREA.top, AREA.left + 2, AREA.bottom);
    let shape = decode(icon.0, POS, Some(edge)).unwrap();
    assert_eq!(shape.hotspot, POS);
    assert_eq!(shape.bounds, AREA);
    assert_eq!(counts(), live);
    let mut out = BASE.repeat(16 * 16);
    shape.compose_bgra(AREA, &mut out);
    let reference = direct(&icon);
    assert_eq!(counts(), live);
    for (i, &pixel) in out.as_chunks::<4>().0.iter().enumerate() {
        let expected = match (mono, i % 4) {
            (true, 1 | 3) => [215, 155, 55, 77],
            (false, 1) if i % 8 == 1 => [20, 50, 228, 77],
            (false, 1) => [20, 50, 164, 77],
            (false, 2) => [23, 53, 97, 77],
            (false, 3) => [255, 0, 0, 77],
            _ => BASE,
        };
        assert_eq!(&pixel[..3], &reference[i][..3], "direct Win32 draw at {i}");
        assert_eq!(&reference[i][..3], &expected[..3], "fixture color at {i}");
        assert_eq!(pixel, expected, "monochrome={mono}, index={i}");
    }
}

#[test]
fn private_win32_cursors_preserve_masks_and_release_every_handle() {
    // Warm lazy GDI initialization before the exact process-count comparison.
    exercise(false);
    exercise(true);
    let initial = counts();
    {
        // Positive controls ensure that two zero counters cannot fake a pass.
        let _bitmap = mask(true);
        let _pointer = fixture(false);
        let baseline = counts();
        assert!(baseline.0 > initial.0 && baseline.1 > initial.1);
        for i in 0..128 {
            exercise(i % 2 == 0);
            assert_eq!(counts(), baseline, "iteration {i}");
        }
    }
    let last = counts();
    assert_eq!(initial, last);
    println!(
        "private cursor cycles=128 pixels=32768 GDI={}→{} USER={}→{}",
        initial.0, last.0, initial.1, last.1
    );
}
