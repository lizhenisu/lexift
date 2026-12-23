//! Read exactly one fixed region from the verified client DC. A null source
//! is never valid, even if creating the card or acquiring the DC failed.
use super::{AREA, Card, Check, INSET, PIXELS, SIZE, require};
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
    read_client(card, false)
}

pub(super) fn print(card: &Card) -> Check<Vec<u8>> {
    read_client(card, true).map_err(|stage| match stage {
        "gdi-client" => "print-client",
        "gdi-memory" => "print-memory",
        "gdi-dib" => "print-dib",
        "gdi-select" => "print-select",
        _ => stage,
    })
}

fn size(print: bool) -> (i32, i32) {
    if print {
        SIZE
    } else {
        (AREA.width() as i32, AREA.height() as i32)
    }
}

fn read_client(card: &Card, print: bool) -> Check<Vec<u8>> {
    let owner = card.checked()?;
    let (width, height) = size(print);
    let pixels = width as usize * height as usize;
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
        std::ptr::write_bytes(target.address.cast::<u8>(), 0, pixels * 4);
        target.previous = SelectObject(memory, target.bitmap);
        require(
            !target.previous.is_null() && target.previous as isize != -1,
            "gdi-select",
        )?;
        require(card.checked()? == owner, "gdi-owner")?;
        if print {
            card.window.print_client(card.screen, memory)?;
            require(GdiFlush() != 0, "print-flush")?;
        } else {
            require(
                BitBlt(
                    memory, 0, 0, width, height, source.1, INSET.x, INSET.y, SRCCOPY,
                ) != 0
                    && GdiFlush() != 0,
                "gdi-read",
            )?;
        }
        require(card.checked()? == owner, "gdi-owner")?;
        // Top-down 32-bit GDI has no defined alpha byte. Mirror the existing
        // opaque-client test; the WGC path retains actual captured alpha.
        let rows = std::slice::from_raw_parts(target.address.cast::<[u8; 4]>(), pixels);
        rgba(rows, print)
    }
}

fn rgba(data: &[[u8; 4]], print: bool) -> Check<Vec<u8>> {
    let (width, height) = size(print);
    require(
        data.len() == width as usize * height as usize,
        "readback-size",
    )?;
    let (left, top) = if print {
        (INSET.x as usize, INSET.y as usize)
    } else {
        (0, 0)
    };
    let mut result = Vec::with_capacity(PIXELS * 4);
    for row in data
        .chunks_exact(width as usize)
        .skip(top)
        .take(AREA.height() as usize)
    {
        let source = row
            .get(left..left + AREA.width() as usize)
            .ok_or("readback-width")?;
        for &[b, g, r, _] in source {
            result.extend_from_slice(&[r, g, b, 255]);
        }
    }
    require(result.len() == PIXELS * 4, "readback-height")?;
    Ok(result)
}

#[test]
fn client_copy_and_whole_window_print_keep_the_same_physical_region() {
    let mut card = vec![[255; 4]; SIZE.0 as usize * SIZE.1 as usize];
    let mut client = Vec::with_capacity(PIXELS);
    let mut expected = Vec::with_capacity(PIXELS * 4);
    for y in 0usize..240 {
        for x in 0usize..460 {
            let pixel = [x as u8, y as u8, (x + y) as u8, 0];
            card[(220 + y) * SIZE.0 as usize + 200 + x] = pixel;
            client.push(pixel);
            expected.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
        }
    }
    assert!(rgba(&client, false).unwrap() == expected);
    assert!(rgba(&card, true).unwrap() == expected);
    assert!(rgba(&client, true).is_err());
    assert!(rgba(&card, false).is_err());
    assert!(rgba(&card[1..], true).is_err());
}
