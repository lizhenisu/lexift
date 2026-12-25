//! Native icon masks include legacy AND/XOR cursors. Capture the cursor
//! separately and retain the hotspot in absolute physical pixels.
use lexift_capture::{Cursor, Point, Rect, cursor::Pixels};
use std::ptr::null_mut;
use windows_sys::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*};

#[cfg(test)]
mod fixtures;
#[cfg(feature = "pointer-proof")]
pub(super) mod proof;
#[cfg(any(test, feature = "pointer-proof", not(feature = "native-tests")))]
mod recording;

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

// The drawing DC dies before the DIB even when drawing or restoration fails.
// It never holds a bitmap across samples.
struct Selected {
    dc: Memory,
    previous: HGDIOBJ,
}
impl Drop for Selected {
    fn drop(&mut self) {
        // SAFETY: This scope owns the DC and borrowed its previous selection.
        unsafe { SelectObject(self.dc.0, self.previous) };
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
    if !(1..=Cursor::MAX_SIDE).contains(&w) || !(1..=2 * Cursor::MAX_SIDE).contains(&h) {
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

fn render(dc: Memory, icon: HICON, w: i32, h: i32) -> Option<Pixels> {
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
        let selected = Selected { dc, previous };
        let draw = |color: u8| -> Option<()> {
            for p in std::slice::from_raw_parts_mut(ptr.cast::<[u8; 4]>(), bytes / 4) {
                *p = [color, color, color, 255];
            }
            let drawn = DrawIconEx(selected.dc.0, 0, 0, icon, w, h, 0, null_mut(), DI_NORMAL);
            if GdiFlush() == 0 || drawn == 0 {
                return None;
            }
            Some(())
        };
        draw(0)?;
        let black = std::slice::from_raw_parts(ptr.cast::<u8>(), bytes).to_vec();
        draw(255)?;
        alpha(black, std::slice::from_raw_parts(ptr.cast::<u8>(), bytes))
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

fn visible() -> Option<CURSORINFO> {
    let mut info = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Read scalar metadata. Never destroy the shared cursor handle.
    if unsafe { GetCursorInfo(&mut info) } == 0
        || info.flags != CURSOR_SHOWING
        || info.hCursor.is_null()
    {
        return None;
    }
    Some(info)
}

fn position(info: &CURSORINFO) -> Point {
    Point {
        x: info.ptScreenPos.x,
        y: info.ptScreenPos.y,
    }
}

pub fn read() -> Option<Cursor> {
    let info = visible()?;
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
    decode(info.hCursor, position(&info), None)
}

#[cfg(not(any(test, feature = "native-tests")))]
pub(super) fn read_recording(region: Rect) -> Option<Cursor> {
    recording_cursor(region, |_| true)
}

// The explicit window test can narrow this to its own current HCURSOR.
// Reject any other handle before reading the mask or color bitmap.
#[cfg(any(
    feature = "window-pointer-proof",
    not(any(test, feature = "native-tests"))
))]
fn recording_cursor(region: Rect, allowed: impl Fn(&CURSORINFO) -> bool) -> Option<Cursor> {
    recording::sample(
        region,
        || {
            let info = visible()?;
            allowed(&info).then_some((info.hCursor, position(&info)))
        },
        |handle, point, area| decode(handle, point, Some(area)),
    )
}

fn bounds_at(pos: Point, offset: (u32, u32), w: i32, h: i32) -> Option<Rect> {
    if !(1..=Cursor::MAX_SIDE).contains(&w)
        || !(1..=Cursor::MAX_SIDE).contains(&h)
        || offset.0 >= w as u32
        || offset.1 >= h as u32
    {
        return None;
    }
    let left = pos.x.checked_sub(offset.0 as i32)?;
    let top = pos.y.checked_sub(offset.1 as i32)?;
    Some(Rect::new(
        left,
        top,
        left.checked_add(w)?,
        top.checked_add(h)?,
    ))
}

fn decode(handle: HICON, pos: Point, region: Option<Rect>) -> Option<Cursor> {
    let mut shape = ICONINFO::default();
    // SAFETY: Windows transfers the two bitmap copies to this scope.
    if unsafe { GetIconInfo(handle, &mut shape) } == 0 {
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
    let bounds = bounds_at(pos, (shape.xHotspot, shape.yHotspot), w, h)?;
    if region.is_some_and(|area| area.intersection(bounds).is_none()) {
        return None;
    }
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
        // Only the alpha presence mattered. Do not retain a second color
        // allocation alongside the two-background rendering pass.
        drop(rgb);
        render(dc, handle, w, h)?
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
