//! Detached, preallocated clipboard media. Never pass a GDI handle to
//! GlobalLock or leave clipboard-owned memory borrowed after CloseClipboard.
use super::{Error, Kind};
use std::{num::NonZeroIsize, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HANDLE},
    Graphics::Gdi::*,
    System::Memory::{
        GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
    },
    UI::WindowsAndMessaging::{CopyImage, IMAGE_BITMAP, LR_CREATEDIBSECTION},
};
use zeroize::Zeroize;

/// Read at most limit UTF-16 code units and a terminator from CF_UNICODETEXT.
/// GlobalSize is the allocation capacity and can greatly exceed the payload.
#[cfg(any(not(feature = "native-tests"), test))]
pub(super) fn unicode_prefix(
    handle: HANDLE,
    limit: usize,
) -> Result<zeroize::Zeroizing<Vec<u8>>, Error> {
    if !(1..=super::MAX_TEXT_UNITS).contains(&limit) {
        return Err(Error::TooLarge);
    }
    // SAFETY: The caller holds the clipboard open for a Unicode HGLOBAL or
    // supplies a private moveable test allocation. Bound by its actual size.
    unsafe {
        let len = GlobalSize(handle).min((limit + 1) * 2);
        if len < 2 {
            return Err(Error::Invalid);
        }
        let source = GlobalLock(handle);
        if source.is_null() {
            return Err(Error::Unavailable);
        }
        let bytes = std::slice::from_raw_parts(source.cast::<u8>(), len);
        let data = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .position(|word| *word == [0, 0])
            .ok_or(if len / 2 > limit {
                Error::TooLarge
            } else {
                Error::Invalid
            })
            .and_then(|end| {
                let mut result = zeroize::Zeroizing::new(Vec::new());
                let size = (end + 1) * 2;
                result
                    .try_reserve_exact(size)
                    .map_err(|_| Error::TooLarge)?;
                result.extend_from_slice(&bytes[..size]);
                Ok(result)
            });
        GlobalUnlock(handle);
        data
    }
}

pub(super) fn global_bytes(handle: HANDLE, max: usize) -> Result<Vec<u8>, Error> {
    // SAFETY: Only known HGLOBAL clipboard formats reach this function. Never
    // return a borrowed pointer. A successful lock is balanced before return.
    unsafe {
        let size = GlobalSize(handle);
        if size == 0 {
            return Err(Error::Invalid);
        }
        if size > max {
            return Err(Error::TooLarge);
        }
        let mut output = Vec::new();
        output
            .try_reserve_exact(size)
            .map_err(|_| Error::TooLarge)?;
        let source = GlobalLock(handle);
        if source.is_null() {
            return Err(Error::Unavailable);
        }
        output.extend_from_slice(std::slice::from_raw_parts(source.cast::<u8>(), size));
        GlobalUnlock(handle);
        Ok(output)
    }
}

/// Each process-owned handle is detached, unlocked and not selected into any
/// DC. It can move between workers but is transferred at most once.
pub(in crate::clipboard) struct Prepared {
    pub(super) id: u32,
    pub(super) size: usize,
    handle: Option<NonZeroIsize>,
    gdi: bool,
}

impl Prepared {
    pub(super) fn capture(id: u32, kind: Kind, raw: HANDLE, max: usize) -> Result<Self, Error> {
        match kind {
            Kind::Bitmap => Self::bitmap(id, raw, max),
            Kind::Palette => Self::palette(id, raw, max),
            Kind::Unknown | Kind::Excluded => Err(Error::Unsupported),
            _ => {
                let bytes = zeroize::Zeroizing::new(global_bytes(raw, max)?);
                Self::global(id, &bytes)
            }
        }
    }

    fn owned(id: u32, size: usize, handle: HANDLE, gdi: bool) -> Result<Self, Error> {
        let handle = NonZeroIsize::new(handle as isize).ok_or(Error::Unavailable)?;
        Ok(Self {
            id,
            size,
            handle: Some(handle),
            gdi,
        })
    }

    pub(super) fn raw(&self) -> HANDLE {
        self.handle.map_or(null_mut(), |h| h.get() as HANDLE)
    }

    pub(super) fn transferred(&mut self) {
        self.handle = None;
    }

    pub(super) fn global(id: u32, bytes: &[u8]) -> Result<Self, Error> {
        if bytes.is_empty() {
            return Err(Error::Invalid);
        }
        // SAFETY: The movable allocation is private until successful transfer.
        // Zero-initialize any rounded-up trailing capacity.
        unsafe {
            let raw = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len());
            let block = Self::owned(id, bytes.len(), raw, false)?;
            let target = GlobalLock(raw);
            if target.is_null() {
                return Err(Error::Unavailable);
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target.cast(), bytes.len());
            GlobalUnlock(raw);
            Ok(block)
        }
    }

    fn bitmap(id: u32, raw: HANDLE, max: usize) -> Result<Self, Error> {
        let mut bitmap = BITMAP::default();
        // SAFETY: CF_BITMAP supplies an HBITMAP. CopyImage creates a private
        // DIB section, without LR_COPYRETURNORG or LR_COPYDELETEORG.
        unsafe {
            if GetObjectW(raw, size_of::<BITMAP>() as i32, (&raw mut bitmap).cast())
                != size_of::<BITMAP>() as i32
                || bitmap.bmWidth <= 0
                || bitmap.bmHeight <= 0
                || bitmap.bmPlanes != 1
                || bitmap.bmBitsPixel > 32
            {
                return Err(Error::Invalid);
            }
            let size = super::image::length(bitmap.bmWidth as u32, bitmap.bmHeight as u32)?;
            if size > max {
                return Err(Error::TooLarge);
            }
            let copy = CopyImage(raw, IMAGE_BITMAP, 0, 0, LR_CREATEDIBSECTION);
            if copy == raw {
                return Err(Error::Unavailable);
            }
            Self::owned(id, size, copy, true)
        }
    }

    fn palette(id: u32, raw: HANDLE, max: usize) -> Result<Self, Error> {
        #[repr(C)]
        struct Entries {
            version: u16,
            count: u16,
            items: [PALETTEENTRY; 256],
        }
        let mut data = Entries {
            version: 0x300,
            count: 0,
            items: [PALETTEENTRY::default(); 256],
        };
        // SAFETY: CF_PALETTE supplies an HPALETTE. LOGPALETTE starts with two
        // WORDs followed by the requested number of PALETTEENTRY structures.
        unsafe {
            let count = GetPaletteEntries(raw, 0, 0, null_mut());
            if count == 0 {
                return Err(Error::Invalid);
            }
            if count > 256 {
                return Err(Error::TooLarge);
            }
            let size = count as usize * size_of::<PALETTEENTRY>() + 4;
            if size > max {
                return Err(Error::TooLarge);
            }
            data.count = count as u16;
            if GetPaletteEntries(raw, 0, count, data.items.as_mut_ptr()) != count {
                return Err(Error::Unavailable);
            }
            let copy = CreatePalette((&raw const data).cast());
            Self::owned(id, size, copy, true)
        }
    }
}

impl Drop for Prepared {
    fn drop(&mut self) {
        let Some(handle) = self.handle.take() else {
            return;
        };
        let raw = handle.get() as HANDLE;
        // SAFETY: Transferred handles were disarmed. Wipe only our unshared
        // memory, never system-owned data. GDI handles need DeleteObject.
        unsafe {
            if self.gdi {
                DeleteObject(raw);
            } else {
                let ptr = GlobalLock(raw);
                if !ptr.is_null() {
                    std::slice::from_raw_parts_mut(ptr.cast::<u8>(), self.size).zeroize();
                    GlobalUnlock(raw);
                }
                GlobalFree(raw);
            }
        }
    }
}
