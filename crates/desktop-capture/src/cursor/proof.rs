//! Fixed, private Win32 cursors for the explicitly armed recording probe.
//! The default fixture never inspects or installs a cursor. A separately
//! armed test can show the same shapes only over its own window.
#[cfg(feature = "window-pointer-proof")]
pub(crate) mod window;
use super::{Bitmap, Cursor, Point, Rect, decode, format, recording};
use std::{io, ptr::null_mut};
use windows_sys::Win32::{
    Graphics::Gdi::{CreateBitmap, CreateDIBSection, DIB_RGB_COLORS},
    UI::WindowsAndMessaging::{CreateIconIndirect, DestroyCursor, HCURSOR, ICONINFO},
};

const SIDE: i32 = 64;
const HOT: (i32, i32) = (11, 17);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPose {
    Hidden,
    Near,
    Far,
    Invert,
    Left,
    Right,
    Top,
    Bottom,
    Tail,
}

impl PointerPose {
    fn offset(self) -> Option<(i32, i32)> {
        Some(match self {
            Self::Hidden => return None,
            Self::Near => (120, 248),
            Self::Far | Self::Invert => (264, 248),
            Self::Left => (-32, 248),
            Self::Right => (608, 248),
            Self::Top => (592, -32),
            Self::Bottom => (400, 328),
            Self::Tail => (192, 248),
        })
    }
}

struct Icon(HCURSOR);
impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: A private non-shared cursor, detached before destruction.
        unsafe { DestroyCursor(self.0) };
    }
}

fn private_icon(mono: bool, hot: (i32, i32)) -> Option<Icon> {
    // Four quadrants for transparent, reverse, white and black. The two
    // monochrome planes use eight bytes per scan line, high bit first.
    let mut bits = [0u8; 1024];
    if mono {
        bits[..256].fill(255);
        for row in 0..64 {
            let start = 512 + 8 * row + if row < 32 { 4 } else { 0 };
            bits[start..start + 4].fill(255);
        }
    }
    let h = if mono { SIDE * 2 } else { SIDE };
    // SAFETY: The fixed word-aligned buffer covers all requested rows.
    let mask = Bitmap(unsafe { CreateBitmap(SIDE, h, 1, 1, bits.as_ptr().cast()) });
    if mask.0.is_null() {
        return None;
    }
    let color = if mono {
        Bitmap(null_mut())
    } else {
        let mut raw = null_mut();
        // SAFETY: A top-down private 64 by 64 BGRA DIB, no display DC.
        let image = Bitmap(unsafe {
            CreateDIBSection(
                null_mut(),
                &format(SIDE, SIDE),
                DIB_RGB_COLORS,
                &mut raw,
                null_mut(),
                0,
            )
        });
        if image.0.is_null() || raw.is_null() {
            return None;
        }
        // SAFETY: We own the entire allocation until after the icon is copied.
        let pixels = unsafe { std::slice::from_raw_parts_mut(raw.cast::<[u8; 4]>(), 4096) };
        for (i, p) in pixels.iter_mut().enumerate() {
            *p = match (i % 64 >= 32, i / 64 >= 32) {
                (false, false) => [0; 4],
                (true, false) => [196, 22, 247, 255],
                (false, true) => [0, 0, 255, 128],
                (true, true) => [28, 233, 246, 255],
            };
        }
        image
    };
    // SAFETY: The OS copies both bitmaps. Only a successful return
    // transfers cursor ownership.
    let h = unsafe {
        CreateIconIndirect(&ICONINFO {
            fIcon: 0,
            xHotspot: hot.0 as u32,
            yHotspot: hot.1 as u32,
            hbmMask: mask.0,
            hbmColor: color.0,
        })
    };
    if h.is_null() { None } else { Some(Icon(h)) }
}

/// Source liveness is checked independently from the recorder's WGC grant.
/// Neither the supplied position nor the icon can come from the caller.
pub struct PointerFixture {
    owner: u32,
    area: Rect,
}
impl PointerFixture {
    pub fn new(owner: u32, area: Rect) -> io::Result<Self> {
        if !crate::is_fixture(owner) || (area.width(), area.height()) != (640, 360) {
            return crate::denied();
        }
        Ok(Self { owner, area })
    }

    pub fn sample(&self, area: Rect, pose: PointerPose) -> io::Result<Option<Cursor>> {
        if self.area != area || !crate::is_fixture(self.owner) {
            return crate::denied();
        }
        let Some((x, y)) = pose.offset() else {
            return Ok(None);
        };
        let point = Point {
            x: area
                .left
                .checked_add(x + HOT.0)
                .ok_or(io::ErrorKind::InvalidData)?,
            y: area
                .top
                .checked_add(y + HOT.1)
                .ok_or(io::ErrorKind::InvalidData)?,
        };
        let icon =
            private_icon(pose == PointerPose::Invert, HOT).ok_or(io::ErrorKind::InvalidData)?;
        let cursor = recording::sample(
            area,
            || crate::is_fixture(self.owner).then_some((icon.0, point)),
            |handle, point, rect| decode(handle, point, Some(rect)),
        )
        .ok_or(io::ErrorKind::InvalidData)?;
        Ok(Some(cursor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unregistered_source_cannot_create_a_pointer() {
        assert!(PointerFixture::new(0, Rect::new(-640, 0, 0, 360)).is_err());
        assert!(PointerFixture::new(std::process::id(), Rect::new(-640, 0, 0, 360)).is_err());
    }
}
