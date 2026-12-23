//! Read exactly one fixed region from the verified client DC. A null source
//! is never valid, even if creating the card or acquiring the DC failed.
use super::{AREA, Card, Check, INSET, PIXELS, require};
use std::{ffi::c_void, ptr::null_mut};
use windows_sys::Win32::{Foundation::HWND, Graphics::Gdi::*};

struct Client(HWND, HDC);
impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: This pair was acquired on the same UI thread.
        unsafe { ReleaseDC(self.0, self.1) };
    }
}
struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    address: *mut c_void,
}
impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: Restore the memory DC's original object and free only the
        // bitmap and memory DC created in this scope, also on early returns.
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

pub(super) fn read(card: &Card) -> Check<Vec<u8>> {
    let owner = card.checked()?;
    let (width, height) = (AREA.width() as i32, AREA.height() as i32);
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
    // SAFETY: owner is the non-null, validated, same-thread parent of the
    // eight test layers. Both DCs stay private and no message pump runs here.
    unsafe {
        let dc = GetDC(owner);
        require(!dc.is_null(), "gdi-client")?;
        let source = Client(owner, dc);
        let memory = CreateCompatibleDC(source.1);
        require(!memory.is_null(), "gdi-memory")?;
        let mut target = Dib {
            dc: memory,
            bitmap: null_mut(),
            previous: null_mut(),
            address: null_mut(),
        };
        target.bitmap = CreateDIBSection(
            source.1,
            &info,
            DIB_RGB_COLORS,
            &mut target.address,
            null_mut(),
            0,
        );
        require(
            !target.bitmap.is_null() && !target.address.is_null(),
            "gdi-dib",
        )?;
        // Clipped rows cannot carry uninitialized bytes into the comparison.
        std::ptr::write_bytes(target.address.cast::<u8>(), 0, PIXELS * 4);
        target.previous = SelectObject(memory, target.bitmap);
        require(
            !target.previous.is_null() && target.previous as isize != -1,
            "gdi-select",
        )?;
        require(card.checked()? == owner, "gdi-owner")?;
        require(
            BitBlt(
                memory, 0, 0, width, height, source.1, INSET.x, INSET.y, SRCCOPY,
            ) != 0
                && GdiFlush() != 0,
            "gdi-read",
        )?;
        require(card.checked()? == owner, "gdi-owner")?;
        // Top-down 32-bit GDI has no defined alpha byte. Mirror the existing
        // opaque-client test; the WGC path retains actual captured alpha.
        let rows = std::slice::from_raw_parts(target.address.cast::<[u8; 4]>(), PIXELS);
        let mut result = Vec::with_capacity(PIXELS * 4);
        for &[b, g, r, _] in rows {
            result.extend_from_slice(&[r, g, b, 255]);
        }
        Ok(result)
    }
}
