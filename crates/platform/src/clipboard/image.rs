use super::Error;
use std::{io::Cursor, sync::Arc};

mod dib;
#[cfg(test)]
pub(super) mod tests;

pub(super) const MAX_BYTES: usize = 160_000_000 + 1024 * 1024;

// Keep a single immutable copy of the original encoded image. Metadata
// inspection does not allocate a decoded frame or premultiply its channels.
#[derive(Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    source: Arc<Source>,
}

enum Source {
    Png(Vec<u8>),
    Dib(Vec<u8>, dib::Layout),
}

pub(super) fn length(width: u32, height: u32) -> Result<usize, Error> {
    if width == 0 || height == 0 {
        return Err(Error::Invalid);
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > 40_000_000 || width > 32_768 || height > 32_768 {
        return Err(Error::TooLarge);
    }
    Ok(pixels as usize * 4)
}

fn allocate(size: usize) -> Result<Vec<u8>, Error> {
    let mut output = Vec::new();
    output
        .try_reserve_exact(size)
        .map_err(|_| Error::TooLarge)?;
    output.resize(size, 0);
    Ok(output)
}

impl Image {
    #[cfg(feature = "native-tests")]
    pub fn from_png_for_test(bytes: Vec<u8>) -> Result<Self, Error> {
        Self::parse(bytes, true)
    }

    #[cfg(feature = "native-tests")]
    pub fn from_dib_for_test(bytes: Vec<u8>) -> Result<Self, Error> {
        Self::parse(bytes, false)
    }

    pub(super) fn parse(bytes: Vec<u8>, png_format: bool) -> Result<Self, Error> {
        if bytes.len() > MAX_BYTES {
            return Err(Error::TooLarge);
        }
        let (width, height, source) = if png_format {
            let mut decoder = decoder(&bytes);
            let header = decoder.read_header_info().map_err(png_error)?;
            length(header.width, header.height)?;
            (header.width, header.height, Source::Png(bytes))
        } else {
            let layout = dib::Layout::parse(&bytes)?;
            (layout.width, layout.height, Source::Dib(bytes, layout))
        };
        Ok(Self {
            width,
            height,
            source: Arc::new(source),
        })
    }

    /// Top-down, tightly packed RGBA8. Keep straight alpha and transparent
    /// pixel RGB. Callers premultiply only when the display backend needs it.
    pub fn rgba(&self) -> Result<Vec<u8>, Error> {
        let size = length(self.width, self.height)?;
        match self.source.as_ref() {
            Source::Png(bytes) => unpack_png(bytes, self.width, self.height, size),
            Source::Dib(bytes, layout) => {
                if (self.width, self.height) != (layout.width, layout.height) {
                    return Err(Error::Invalid);
                }
                layout.unpack(bytes)
            }
        }
    }
}

fn decoder(bytes: &[u8]) -> png::Decoder<Cursor<&[u8]>> {
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: 8 * 1024 * 1024,
        },
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder
}

fn png_error(error: png::DecodingError) -> Error {
    match error {
        png::DecodingError::LimitsExceeded => Error::TooLarge,
        _ => Error::Invalid,
    }
}

fn unpack_png(bytes: &[u8], width: u32, height: u32, size: usize) -> Result<Vec<u8>, Error> {
    use png::ColorType::*;

    let mut reader = decoder(bytes).read_info().map_err(png_error)?;
    if (reader.info().width, reader.info().height) != (width, height) {
        return Err(Error::Invalid);
    }
    if reader.info().animation_control.is_some() {
        return Err(Error::Unsupported);
    }
    if reader.output_buffer_size().is_none_or(|n| n > size) {
        return Err(Error::TooLarge);
    }
    let mut result = allocate(size)?;
    let frame = reader.next_frame(&mut result).map_err(png_error)?;
    if (frame.width, frame.height) != (width, height) || frame.bit_depth != png::BitDepth::Eight {
        return Err(Error::Invalid);
    }
    reader.finish().map_err(png_error)?;
    // Expand from the back so RGB/grayscale conversion needs no second frame.
    if frame.color_type != Rgba {
        let samples = frame.color_type.samples();
        for pixel in (0..size / 4).rev() {
            let src = &result[pixel * samples..][..samples];
            let rgba = match frame.color_type {
                Rgb => [src[0], src[1], src[2], 255],
                GrayscaleAlpha => [src[0], src[0], src[0], src[1]],
                Grayscale => [src[0], src[0], src[0], 255],
                _ => return Err(Error::Unsupported),
            };
            result[pixel * 4..][..4].copy_from_slice(&rgba);
        }
    }
    Ok(result)
}
