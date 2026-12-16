//! Explicit image import only. The passive panel remains lazy. Keep at most
//! one detached encoded candidate and one decoded bitmap. Never decode while
//! holding the Windows clipboard or reuse an allocation after a stamp change.
use super::{Access, Error, Image, Kind, Prepared, image};
use crate::clipboard::PinImage;
use std::ptr::null_mut;
use windows_sys::Win32::{
    Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        GetDIBits, GetObjectW,
    },
    System::Ole::{CF_BITMAP, CF_DIB, CF_DIBV5},
};

enum Candidate {
    Encoded(Vec<u8>, bool),
    Bitmap(Prepared),
}
impl Candidate {
    fn read(access: &impl Access, id: u32, kind: Kind) -> Result<Self, Error> {
        if kind == Kind::Bitmap {
            return access.prepare(id, kind, image::MAX_BYTES).map(Self::Bitmap);
        }
        access
            .bytes(id, image::MAX_BYTES)
            .map(|bytes| Self::Encoded(bytes, kind == Kind::Png))
    }
    fn decode(self) -> Result<PinImage, Error> {
        match self {
            Self::Encoded(bytes, png) => {
                let img = Image::parse(bytes, png)?;
                Ok(PinImage {
                    width: img.width,
                    height: img.height,
                    rgba: img.rgba()?,
                })
            }
            Self::Bitmap(snapshot) => decode_bitmap(snapshot),
        }
    }
}

fn decode_bitmap(snapshot: Prepared) -> Result<PinImage, Error> {
    if snapshot.id != u32::from(CF_BITMAP) || snapshot.raw().is_null() {
        return Err(Error::Invalid);
    }
    let mut metadata = BITMAP::default();
    // SAFETY: Prepared::capture detached this HBITMAP without consuming or
    // selecting the system object. Its lifetime includes the GetDIBits call.
    if unsafe {
        GetObjectW(
            snapshot.raw(),
            size_of::<BITMAP>() as i32,
            (&raw mut metadata).cast(),
        )
    } != size_of::<BITMAP>() as i32
        || metadata.bmWidth <= 0
        || metadata.bmHeight <= 0
    {
        return Err(Error::Invalid);
    }
    let (width, height) = (metadata.bmWidth as u32, metadata.bmHeight as u32);
    let size = image::length(width, height)?;
    let mut rgba = Vec::<u8>::new();
    rgba.try_reserve_exact(size).map_err(|_| Error::TooLarge)?;
    rgba.resize(size, 0);
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: metadata.bmWidth,
            biHeight: -metadata.bmHeight,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: A top-down 32-bit BI_RGB row has width*4 bytes with no padding.
    // The DC is memory-only. The bitmap is not selected and no screen pixels
    // or borrowed clipboard handles are accessed.
    let count = unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Err(Error::Unavailable);
        }
        let count = GetDIBits(
            dc,
            snapshot.raw(),
            0,
            height,
            rgba.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        DeleteDC(dc);
        count
    };
    if count != metadata.bmHeight {
        return Err(Error::Invalid);
    }
    // CF_BITMAP is BGRX. The high byte has no transparency semantics.
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    Ok(PinImage {
        width,
        height,
        rgba,
    })
}

fn priority(id: u32, kind: Kind) -> Option<u8> {
    match kind {
        Kind::Png => Some(0),
        Kind::Dib if id == u32::from(CF_DIBV5) => Some(1),
        Kind::Dib if id == u32::from(CF_DIB) => Some(2),
        Kind::Bitmap if id == u32::from(CF_BITMAP) => Some(3),
        _ => None,
    }
}

/// Retry another format only after rechecking the original sequence, the
/// same source and every sensitive-data marker. At most two PNG names, two
/// DIB formats and a bitmap are understood.
pub(super) fn import<A: Access>(
    expected: u32,
    mut open: impl FnMut() -> Result<A, Error>,
    current: impl Fn() -> Option<u32>,
) -> Result<Option<PinImage>, Error> {
    if expected == 0 {
        return Err(Error::Changed);
    }
    let mut previous_owner = None;
    let mut skipped = Vec::with_capacity(5);
    let mut failure = None;
    for _ in 0..5 {
        let candidate = {
            let guard = open()?;
            guard.check(expected)?;
            let owner = guard.source();
            if let Some(previous) = previous_owner
                && previous != owner
            {
                return Err(Error::Changed);
            }
            previous_owner = Some(owner);
            let formats = guard.inspect()?;
            guard.check(expected)?;
            let best = formats
                .into_iter()
                .filter(|(id, _)| !skipped.contains(id))
                .filter_map(|(id, kind)| Some((priority(id, kind)?, id, kind)))
                .min_by_key(|(rank, _, _)| *rank);
            let Some((_, id, kind)) = best else {
                return failure.map_or(Ok(None), Err);
            };
            skipped.push(id);
            let data = Candidate::read(&guard, id, kind);
            guard.check(expected)?;
            if guard.source() != owner {
                return Err(Error::Changed);
            }
            data
        };
        let result = candidate.and_then(Candidate::decode);
        if !crate::clipboard::version_matches(expected, current()) {
            return Err(Error::Changed);
        }
        match result {
            Ok(image) => return Ok(Some(image)),
            Err(
                error
                @ (Error::Unavailable | Error::Invalid | Error::TooLarge | Error::Unsupported),
            ) => {
                failure.get_or_insert(error);
            }
            Err(error) => return Err(error),
        }
    }
    Err(failure.unwrap_or(Error::Unsupported))
}

#[cfg(test)]
mod tests;
