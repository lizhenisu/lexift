use crate::{
    Error, Image, ImageFormat, MAX_ENCODED_BYTES, MAX_PIXELS, MAX_WORKING_BYTES, Rect, Result,
    check,
};
use image::{DynamicImage, ImageDecoder, ImageError, ImageReader, Limits};
use std::{io::Cursor, sync::atomic::AtomicBool};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
    /// EXIF tag from the file. Returned image pixels are already normalized.
    pub orientation: u8,
}

fn classify(error: ImageError) -> Error {
    match error {
        ImageError::Limits(_) => Error::TooLarge,
        ImageError::Unsupported(_) => Error::Unsupported,
        _ => Error::Corrupt,
    }
}
fn validate_dimensions(w: u32, h: u32) -> Result<usize> {
    if w == 0 || h == 0 {
        return Err(Error::Corrupt);
    }
    let count = u64::from(w) * u64::from(h);
    if count > MAX_PIXELS {
        return Err(Error::TooLarge);
    }
    Ok(count as usize * 4)
}
fn open(bytes: &[u8], cancel: &AtomicBool) -> Result<(Info, impl ImageDecoder)> {
    check(cancel)?;
    if bytes.len() > MAX_ENCODED_BYTES {
        return Err(Error::TooLarge);
    }
    if bytes.is_empty() {
        return Err(Error::Corrupt);
    }
    let (kind, format) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        // Reject oversized dimensions before asking the PNG decoder to allocate
        // row filters or parse potentially compressed ancillary metadata.
        let header = bytes.get(8..24).ok_or(Error::Corrupt)?;
        if &header[..8] != b"\0\0\0\rIHDR" {
            return Err(Error::Corrupt);
        }
        let w = u32::from_be_bytes(header[8..12].try_into().map_err(|_| Error::Corrupt)?);
        let h = u32::from_be_bytes(header[12..16].try_into().map_err(|_| Error::Corrupt)?);
        validate_dimensions(w, h)?;
        (ImageFormat::Png, image::ImageFormat::Png)
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        // The decoder accepts truncated JPEG streams, which cannot safely
        // replace an existing document after an interrupted export.
        if !bytes.windows(2).any(|m| m == b"\xff\xd9") {
            return Err(Error::Corrupt);
        }
        (ImageFormat::Jpeg, image::ImageFormat::Jpeg)
    } else {
        return Err(Error::Unsupported);
    };
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_PIXELS as u32);
    limits.max_image_height = Some(MAX_PIXELS as u32);
    limits.max_alloc = Some((MAX_WORKING_BYTES - bytes.len()) as u64);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(classify)?;
    check(cancel)?;
    let (w, h) = decoder.dimensions();
    let output = validate_dimensions(w, h)?;
    let orientation = if kind == ImageFormat::Jpeg {
        decoder.orientation().map_err(classify)?.to_exif()
    } else {
        1
    };
    let native = usize::try_from(decoder.total_bytes()).map_err(|_| Error::TooLarge)?;
    // The JPEG decoder keeps its own compressed buffer until decoding returns.
    let decode = if kind == ImageFormat::Jpeg {
        bytes.len()
    } else {
        0
    };
    let live = native
        .checked_add(decode)
        .ok_or(Error::TooLarge)?
        .max(native.checked_add(output).ok_or(Error::TooLarge)?)
        .max(if orientation != 1 { output * 2 } else { output });
    if live > MAX_WORKING_BYTES - bytes.len() {
        return Err(Error::OutOfMemory);
    }
    let (width, height) = if orientation >= 5 { (h, w) } else { (w, h) };
    Ok((
        Info {
            format: kind,
            width,
            height,
            orientation,
        },
        decoder,
    ))
}
pub fn inspect(bytes: &[u8], cancel: &AtomicBool) -> Result<Info> {
    open(bytes, cancel).map(|(info, _)| info)
}
pub fn decode(bytes: &[u8], cancel: &AtomicBool) -> Result<Image> {
    decode_format(bytes, cancel).map(|(image, _)| image)
}
pub(crate) fn decode_format(bytes: &[u8], cancel: &AtomicBool) -> Result<(Image, ImageFormat)> {
    let (info, decoder) = open(bytes, cancel)?;
    check(cancel)?;
    let native = DynamicImage::from_decoder(decoder).map_err(classify)?;
    check(cancel)?;
    let rgba = native.into_rgba8();
    let (width, height) = rgba.dimensions();
    let original = rgba.into_raw();
    check(cancel)?;
    let data = if info.orientation == 1 {
        original
    } else {
        normalize(&original, width, height, info.orientation, cancel)?
    };
    let image = Image::new(Rect::new(0, 0, info.width as i32, info.height as i32), data)
        .map_err(|_| Error::Corrupt)?;
    Ok((image, info.format))
}

fn normalize(
    data: &[u8],
    width: u32,
    height: u32,
    orientation: u8,
    cancel: &AtomicBool,
) -> Result<Vec<u8>> {
    let count = validate_dimensions(width, height)?;
    let mut out = Vec::new();
    out.try_reserve_exact(count)
        .map_err(|_| Error::OutOfMemory)?;
    out.resize(count, 0);
    let stride = if orientation >= 5 { height } else { width };
    for y in 0..height {
        check(cancel)?;
        for x in 0..width {
            let (u, v) = match orientation {
                2 => (width - 1 - x, y),
                3 => (width - 1 - x, height - 1 - y),
                4 => (x, height - 1 - y),
                5 => (y, x),
                6 => (height - 1 - y, x),
                7 => (height - 1 - y, width - 1 - x),
                8 => (y, width - 1 - x),
                _ => (x, y),
            };
            let src = ((y * width + x) * 4) as usize;
            let dest = ((v * stride + u) * 4) as usize;
            out[dest..dest + 4].copy_from_slice(&data[src..src + 4]);
        }
    }
    Ok(out)
}

pub fn encode(image: &Image, format: ImageFormat, cancel: &AtomicBool) -> Result<Vec<u8>> {
    check(cancel)?;
    image.validate().map_err(|_| Error::InvalidSource)?;
    if format == ImageFormat::Jpeg
        && (image.width() > u16::MAX.into() || image.height() > u16::MAX.into())
    {
        return Err(Error::TooLarge);
    }
    let data = match format {
        ImageFormat::Png => image.png(),
        ImageFormat::Jpeg => image.jpeg(95),
    }
    .map_err(|_| Error::Write)?;
    check(cancel)?;
    if data.len() > MAX_ENCODED_BYTES {
        return Err(Error::TooLarge);
    }
    Ok(data)
}
