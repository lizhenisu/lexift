//! Native icon masks include legacy AND/XOR cursors. Capture the cursor
//! separately and retain the hotspot in absolute physical pixels.
use lexift_capture::{Cursor, Point, Rect, cursor::Pixels};
use std::ptr::null_mut;
use windows_sys::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*};

struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Each GetIconInfo bitmap is a private copy owned here.
            unsafe { DeleteObject(self.0) };
        }
    }
}
struct Memory(HDC);
impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: This memory DC was created by this thread.
        unsafe { DeleteDC(self.0) };
    }
}

fn dimensions(bitmap: &Bitmap) -> Option<(i32, i32)> {
    if bitmap.0.is_null() {
        return None;
    }
    let mut info = BITMAP::default();
    let size = size_of::<BITMAP>() as i32;
    // SAFETY: info is writable for precisely sizeof(BITMAP) bytes.
    if unsafe { GetObjectW(bitmap.0, size, (&raw mut info).cast()) } != size {
        return None;
    }
    Some((info.bmWidth, info.bmHeight))
}

fn format(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn read_bitmap(dc: &Memory, bitmap: &Bitmap, w: i32, h: i32) -> Option<Vec<u8>> {
    if !(1..=512).contains(&w) || !(1..=1024).contains(&h) {
        return None;
    }
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let mut header = format(w, h);
    // SAFETY: Validated dimensions match the allocated top-down 32-bit DIB.
    if unsafe {
        GetDIBits(
            dc.0,
            bitmap.0,
            0,
            h as u32,
            rgba.as_mut_ptr().cast(),
            &mut header,
            DIB_RGB_COLORS,
        )
    } != h
    {
        return None;
    }
    for p in rgba.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Some(rgba)
}

fn alpha(mut black: Vec<u8>, white: &[u8]) -> Option<Pixels> {
    if black.len() != white.len() || !black.len().is_multiple_of(4) {
        return None;
    }
    for (b, w) in black
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(white.as_chunks::<4>().0)
    {
        // DrawIconEx blends the source over both known destinations.
        let a = 255 - w[1].saturating_sub(b[1]);
        *b = [b[2].min(a), b[1].min(a), b[0].min(a), a];
    }
    Some(Pixels::Alpha(black))
}

fn render(dc: &Memory, icon: HICON, w: i32, h: i32) -> Option<Pixels> {
    let mut ptr = null_mut();
    let bytes = (w * h * 4) as usize;
    // SAFETY: Draw into a private, bounded 32-bit DIB only. Flush before
    // reading or replacing its pixels and restore the original selection.
    unsafe {
        let bitmap = Bitmap(CreateDIBSection(
            dc.0,
            &format(w, h),
            DIB_RGB_COLORS,
            &mut ptr,
            null_mut(),
            0,
        ));
        if bitmap.0.is_null() || ptr.is_null() {
            return None;
        }
        let previous = SelectObject(dc.0, bitmap.0);
        if previous.is_null() || previous as isize == -1 {
            return None;
        }
        let draw = |color: u8| -> Option<Vec<u8>> {
            for p in std::slice::from_raw_parts_mut(ptr.cast::<[u8; 4]>(), bytes / 4) {
                *p = [color, color, color, 255];
            }
            if DrawIconEx(dc.0, 0, 0, icon, w, h, 0, null_mut(), DI_NORMAL) == 0 || GdiFlush() == 0
            {
                return None;
            }
            Some(std::slice::from_raw_parts(ptr.cast::<u8>(), bytes).to_vec())
        };
        let black = draw(0);
        let white = draw(255);
        SelectObject(dc.0, previous);
        alpha(black?, &white?)
    }
}

fn raster(rgb: Option<&[u8]>, mask: &[u8], n: usize) -> Option<Pixels> {
    let bytes = n.checked_mul(4)?;
    let and = mask
        .get(..bytes)?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| p[0])
        .collect();
    let colors = rgb.unwrap_or(&mask[bytes..]);
    if colors.len() != bytes {
        return None;
    }
    let xor = colors
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    Some(Pixels::Raster { and, xor })
}

pub fn read() -> Option<Cursor> {
    let mut info = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Only sample once. Never destroy the shared cursor handle.
    if unsafe { GetCursorInfo(&mut info) } == 0
        || info.flags != CURSOR_SHOWING
        || info.hCursor.is_null()
    {
        return None;
    }
    #[cfg(feature = "native-tests")]
    {
        let owner = crate::fixture::process().ok()?;
        let mut actual = 0;
        // SAFETY: The cursor must be over the explicitly named fixture.
        if unsafe { GetWindowThreadProcessId(WindowFromPoint(info.ptScreenPos), &mut actual) } == 0
            || actual != owner
        {
            return None;
        }
    }
    let mut shape = ICONINFO::default();
    // SAFETY: Windows transfers the two bitmap copies to this scope.
    if unsafe { GetIconInfo(info.hCursor, &mut shape) } == 0 {
        return None;
    }
    let color = Bitmap(shape.hbmColor);
    let mask = Bitmap(shape.hbmMask);
    let colored = !color.0.is_null();
    let (w, h) = if colored {
        dimensions(&color)?
    } else {
        let (w, h) = dimensions(&mask)?;
        if h % 2 != 0 {
            return None;
        }
        (w, h / 2)
    };
    if !(1..=512).contains(&w)
        || !(1..=512).contains(&h)
        || shape.xHotspot >= w as u32
        || shape.yHotspot >= h as u32
    {
        return None;
    }
    let pos = Point {
        x: info.ptScreenPos.x,
        y: info.ptScreenPos.y,
    };
    let left = pos.x.checked_sub(shape.xHotspot as i32)?;
    let top = pos.y.checked_sub(shape.yHotspot as i32)?;
    let bounds = Rect::new(left, top, left.checked_add(w)?, top.checked_add(h)?);
    // SAFETY: Create a memory DC. No desktop or window contents are read.
    let raw = unsafe { CreateCompatibleDC(null_mut()) };
    if raw.is_null() {
        return None;
    }
    let dc = Memory(raw);
    let rgb = if colored {
        Some(read_bitmap(&dc, &color, w, h)?)
    } else {
        None
    };
    let pixels = if rgb
        .as_ref()
        .is_some_and(|c| c.as_chunks::<4>().0.iter().any(|p| p[3] != 0))
    {
        render(&dc, info.hCursor, w, h)?
    } else {
        let mh = if colored { h } else { h * 2 };
        if dimensions(&mask)? != (w, mh) {
            return None;
        }
        let bits = read_bitmap(&dc, &mask, w, mh)?;
        raster(rgb.as_deref(), &bits, (w * h) as usize)?
    };
    Some(Cursor {
        bounds,
        hotspot: pos,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn premultiplied_color_is_recovered_over_two_backgrounds() {
        let data = alpha(
            vec![30, 20, 10, 0, 0, 0, 0, 255],
            &[157, 147, 137, 0, 255, 255, 255, 255],
        )
        .unwrap();
        assert_eq!(data, Pixels::Alpha(vec![10, 20, 30, 128, 0, 0, 0, 0]));
        assert!(alpha(vec![0; 4], &[0; 3]).is_none());
    }
    #[test]
    fn monochrome_invert_and_transparency_keep_both_planes() {
        let data = raster(
            None,
            &[
                255, 255, 255, 0, 255, 255, 255, 0, 255, 255, 255, 0, 0, 0, 0, 0,
            ],
            2,
        )
        .unwrap();
        assert_eq!(
            data,
            Pixels::Raster {
                and: vec![255, 255],
                xor: vec![255, 255, 255, 0, 0, 0]
            }
        );
        assert!(raster(None, &[0; 7], 1).is_none());
    }
}
