use std::io::{Error, Result};

use windows_sys::Win32::{
    Foundation::ERROR_INVALID_DATA,
    UI::{
        HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi},
        WindowsAndMessaging::{
            CreateIconFromResourceEx, DestroyIcon, HICON, LR_DEFAULTCOLOR, SM_CXSMICON,
        },
    },
};

use crate::{TrayIcon, shell::Image};

pub(super) struct Icon(HICON);

impl Icon {
    pub(super) fn create(source: &TrayIcon) -> Result<Self> {
        // SAFETY: System metrics require no caller-owned resources.
        let edge = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) }.clamp(16, 256);
        let (words, length) = match &source.0 {
            Image::Ico(bytes) => {
                let payload = best_icon(bytes, edge as u32).ok_or_else(invalid_icon)?;
                // An ICO directory does not require DWORD alignment. The
                // resource API does, so copy the selected frame only.
                let words = payload
                    .chunks(4)
                    .map(|chunk| {
                        let mut word = [0; 4];
                        word[..chunk.len()].copy_from_slice(chunk);
                        u32::from_le_bytes(word)
                    })
                    .collect::<Vec<_>>();
                (words, payload.len())
            }
            Image::Rgba { size, pixels } => {
                let words = bitmap(*size, pixels).ok_or_else(invalid_icon)?;
                let length = words.len() * 4;
                (words, length)
            }
        };
        // SAFETY: The resource is an aligned, borrowed RT_ICON image from
        // the executable or our own DIB. LR_SHARED is not used.
        let handle = unsafe {
            CreateIconFromResourceEx(
                words.as_ptr().cast(),
                length as u32,
                1,
                0x0003_0000,
                edge,
                edge,
                LR_DEFAULTCOLOR,
            )
        };
        if handle.is_null() {
            return Err(invalid_icon());
        }
        Ok(Self(handle))
    }

    pub(super) fn handle(&self) -> HICON {
        self.0
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: This type owns the non-shared icon returned by User32.
        unsafe { DestroyIcon(self.0) };
    }
}

fn invalid_icon() -> Error {
    Error::from_raw_os_error(ERROR_INVALID_DATA as i32)
}

fn best_icon(bytes: &[u8], edge: u32) -> Option<&[u8]> {
    if bytes.get(..4)? != [0, 0, 1, 0] {
        return None;
    }
    let count = usize::from(u16::from_le_bytes(bytes.get(4..6)?.try_into().ok()?));
    if !(1..=64).contains(&count) {
        return None;
    }
    let image_start = 6 + count * 16;
    let directory = bytes.get(6..image_start)?;
    directory
        .as_chunks::<16>()
        .0
        .iter()
        .filter_map(|entry| {
            if entry[0] != entry[1] {
                return None;
            }
            let size = match entry[0] {
                0 => 256,
                n => u32::from(n),
            };
            let depth = u16::from_le_bytes([entry[6], entry[7]]);
            let length = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
            let offset = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
            if offset < image_start || !(40..=4 * 1024 * 1024).contains(&length) {
                return None;
            }
            let bytes = bytes.get(offset..offset.checked_add(length)?)?;
            Some(((size < edge, size.abs_diff(edge), u16::MAX - depth), bytes))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, bytes)| bytes)
}

// RT_ICON stores a 32-bit bottom-up XOR image followed by a DWORD-aligned
// 1-bit AND mask. The DIB height covers both images.
fn bitmap(size: u32, pixels: &[u8]) -> Option<Vec<u32>> {
    if !(1..=256).contains(&size) {
        return None;
    }
    let width = size as usize;
    if pixels.len() != width * width * 4 {
        return None;
    }
    let stride = width.div_ceil(32);
    let mask = 10 + width * width;
    let mut words = vec![0; mask + width * stride];
    words[..4].copy_from_slice(&[40, size, size * 2, (32 << 16) | 1]);
    for (i, rgba) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let (row, x) = (width - 1 - i / width, i % width);
        words[10 + row * width + x] = u32::from_le_bytes([rgba[2], rgba[1], rgba[0], rgba[3]]);
        if rgba[3] == 0 {
            words[mask + row * stride + x / 32] |= (1_u32 << (31 - x % 32)).to_be();
        }
    }
    Some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_resource_boundaries_and_selects_nearest_larger_icon() {
        let mut ico = vec![0_u8; 6 + 2 * 16 + 2 * 40];
        ico[2] = 1;
        ico[4] = 2;
        for (frame, size, offset) in [(6, 16, 38), (22, 32, 78)] {
            ico[frame..frame + 2].fill(size);
            ico[frame + 8] = 40;
            ico[frame + 12] = offset;
            ico[offset as usize] = size;
        }
        assert_eq!(best_icon(&ico, 16).unwrap()[0], 16);
        assert_eq!(best_icon(&ico, 20).unwrap()[0], 32);
        assert_eq!(best_icon(&ico, 48).unwrap()[0], 32);
        assert!(best_icon(&ico[..37], 16).is_none());
        ico[18..22].fill(255);
        ico[34..38].fill(255);
        assert!(best_icon(&ico, 16).is_none());
    }

    #[test]
    fn bitmap_is_bgra_bottom_up_and_masks_transparent_pixels() {
        let pixels = [1, 2, 3, 255, 0, 0, 0, 0, 4, 5, 6, 255, 7, 8, 9, 255];
        let words = bitmap(2, &pixels).unwrap();
        assert_eq!(words[10], 0xff040506);
        assert_eq!(words[12], 0xff010203);
        assert_eq!(words[15], 0x40);
        assert!(bitmap(257, &[]).is_none());
        assert!(bitmap(16, &pixels).is_none());
    }
}
