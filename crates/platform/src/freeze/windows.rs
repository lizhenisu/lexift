use super::{Desktop, Frame, MAX_DISPLAYS, MAX_TOTAL, checked_vec, invalid, size};
use crate::Monitor;
use std::{
    io::{Error, ErrorKind, Result},
    ptr::null_mut,
};
use windows_sys::Win32::{Foundation::HWND, Graphics::Gdi::*};

#[cfg(feature = "native-tests")]
mod guarded;
#[cfg(feature = "native-tests")]
pub use guarded::{restrict_desktop_for_test, with_refresh_windows};

pub(super) fn capture() -> Result<Desktop> {
    crate::enable_per_monitor_dpi()?;
    let displays = Monitor::all()?;
    if displays.is_empty() || displays.len() > MAX_DISPLAYS {
        return Err(invalid());
    }
    let bytes = displays
        .iter()
        .try_fold(0u64, |total, m| size(m.bounds()).map(|n| total + n as u64))?;
    if bytes > MAX_TOTAL * 4 {
        return Err(invalid());
    }
    #[cfg(feature = "native-tests")]
    let sources = guarded::covering(&displays)?;
    let mut frames = Vec::with_capacity(displays.len());
    for m in &displays {
        let bounds = m.bounds();
        #[cfg(feature = "native-tests")]
        let (hwnd, x, y, op) = {
            if guarded::covering(&displays)? != sources {
                return Err(ErrorKind::PermissionDenied.into());
            }
            (sources[frames.len()], 0, 0, SRCCOPY)
        };
        #[cfg(not(feature = "native-tests"))]
        let (hwnd, x, y, op) = (null_mut(), bounds.x(), bounds.y(), SRCCOPY | CAPTUREBLT);
        let pixels = read(hwnd, x, y, bounds.width(), bounds.height(), op)?;
        frames.push(Frame::with_dpi(bounds, m.dpi(), pixels)?);
    }
    #[cfg(feature = "native-tests")]
    if guarded::covering(&displays)? != sources {
        return Err(ErrorKind::PermissionDenied.into());
    }
    if Monitor::all()? != displays {
        return Err(ErrorKind::Interrupted.into());
    }
    Desktop::from_frames(frames)
}

struct Source(HWND, HDC);
impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: Acquired once with the paired HWND on this same thread.
        unsafe { ReleaseDC(self.0, self.1) };
    }
}
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
}
impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: Restore the DC before releasing the selected bitmap.
        unsafe {
            if !self.previous.is_null() && self.previous as isize != -1 {
                SelectObject(self.dc, self.previous);
            }
            DeleteDC(self.dc);
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
    }
}

fn read(hwnd: HWND, x: i32, y: i32, width: i32, height: i32, op: ROP_CODE) -> Result<Vec<u8>> {
    let bytes = size(crate::Rect::new(0, 0, width, height))?;
    #[cfg(feature = "native-tests")]
    if hwnd.is_null() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    // SAFETY: All dimensions are checked before GDI allocation. A 32-bit DIB
    // uses four bytes per pixel with no padding. Pixel access starts only
    // after GdiFlush and ends before the bitmap and source DC are released.
    unsafe {
        let dc = GetDC(hwnd);
        if dc.is_null() {
            return Err(Error::last_os_error());
        }
        let source = Source(hwnd, dc);
        let memory = CreateCompatibleDC(source.1);
        if memory.is_null() {
            return Err(Error::last_os_error());
        }
        let mut dst = Surface {
            dc: memory,
            bitmap: null_mut(),
            previous: null_mut(),
        };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut ptr = null_mut();
        dst.bitmap = CreateDIBSection(source.1, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        if dst.bitmap.is_null() || ptr.is_null() {
            return Err(Error::last_os_error());
        }
        dst.previous = SelectObject(memory, dst.bitmap);
        if dst.previous.is_null() || dst.previous as isize == -1 {
            return Err(Error::last_os_error());
        }
        if BitBlt(memory, 0, 0, width, height, source.1, x, y, op) == 0 || GdiFlush() == 0 {
            return Err(Error::last_os_error());
        }
        let source = std::slice::from_raw_parts(ptr.cast::<[u8; 4]>(), bytes / 4);
        let mut output = checked_vec(bytes, 0)?;
        for (dest, &[b, g, r, _]) in output
            .as_mut_slice()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(source)
        {
            *dest = [r, g, b, 255];
        }
        Ok(output)
    }
}
