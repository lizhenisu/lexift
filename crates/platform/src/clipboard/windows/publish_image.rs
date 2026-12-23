//! Publish straight-alpha PNG and a top-down packed DIBV5 together. Always
//! prepare both formats before acquiring the clipboard lock.
#![cfg(any(not(feature = "native-tests"), test))]
use super::{Error, image};

fn dib(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, Error> {
    let len = image::length(width, height)?;
    if rgba.len() != len {
        return Err(Error::Invalid);
    }
    const HEADER: usize = 124;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(HEADER + len)
        .map_err(|_| Error::TooLarge)?;
    bytes.resize(HEADER, 0);
    // Emit little-endian fields directly. This avoids copying uninitialized
    // padding or depending on an external header's alignment.
    let mut field = |at, value: u32| {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    };
    field(0, HEADER as u32);
    field(4, width);
    field(8, (-(height as i32)) as u32);
    field(12, 1 | (32 << 16));
    field(16, 3);
    field(20, len as u32);
    field(40, 0x00ff_0000);
    field(44, 0x0000_ff00);
    field(48, 0x0000_00ff);
    field(52, 0xff00_0000);
    field(56, 0x7352_4742);
    bytes.extend_from_slice(rgba);
    for pixel in bytes[HEADER..].as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(bytes)
}

fn check_png(width: u32, height: u32, png: &[u8]) -> Result<(), Error> {
    if png.len() > image::MAX_BYTES {
        return Err(Error::TooLarge);
    }
    if !png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || png.get(16..20) != Some(&width.to_be_bytes())
        || png.get(20..24) != Some(&height.to_be_bytes())
        || !png.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82")
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

#[cfg(not(feature = "native-tests"))]
pub(super) fn write(
    expected: u32,
    width: u32,
    height: u32,
    rgba: &[u8],
    png: &[u8],
    check: impl Fn() -> bool,
) -> Result<u32, Error> {
    use super::{Open, Prepared, restore};
    use windows_sys::{
        Win32::System::{DataExchange::RegisterClipboardFormatW, Ole::CF_DIBV5},
        core::w,
    };
    check_png(width, height, png)?;
    if expected == 0 || !check() {
        return Err(Error::Changed);
    }
    // SAFETY: The string is static, UTF-16 and terminated. Only a format ID
    // is registered, no clipboard content is accessed here.
    let id = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    if id == 0 {
        return Err(Error::Unavailable);
    }
    let mut items = [
        Prepared::global(id, png)?,
        Prepared::global(CF_DIBV5.into(), &dib(width, height, rgba)?)?,
    ];
    let owner = restore::Owner::new()?;
    let mut clipboard = Open::acquire(owner.0)?;
    let result = restore::write_if(&mut clipboard, expected, &mut items, check);
    if result.is_err() {
        super::private::finish(clipboard, owner.0, result, None)
    } else {
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dib_round_trip_matches_orientation_hidden_rgb_and_partial_transparency() {
        let samples = [8, 9, 10, 0, 12, 252, 36, 127, 1, 4, 2, 255, 90, 11, 31, 238];
        let encoded = dib(2, 2, &samples).unwrap();
        assert_eq!(&encoded[124..132], &[10, 9, 8, 0, 36, 252, 12, 127]);
        assert_eq!(&encoded[8..12], &(-2i32).to_le_bytes());
        let actual = image::Image::parse(encoded, false).unwrap();
        assert_eq!(actual.rgba().unwrap(), samples);
        assert_eq!(dib(2, 2, &samples[..15]), Err(Error::Invalid));
        assert_eq!(dib(40_000, 1, &[]), Err(Error::TooLarge));
    }

    #[test]
    fn refuse_truncated_or_mismatched_output_formats() {
        let mut encoded = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut encoded, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[4; 8])
                .unwrap();
        }
        assert!(check_png(2, 1, &encoded).is_ok());
        assert_eq!(check_png(2, 2, &encoded), Err(Error::Invalid));
        assert_eq!(
            check_png(2, 1, &encoded[..encoded.len() - 1]),
            Err(Error::Invalid)
        );
    }
}
