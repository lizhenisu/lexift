use crate::{Error, PixelSample, Point, Rect, Result, Rgb};
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Immutable, straight-alpha RGBA. No row padding or DPI scaling.
#[derive(Clone)]
pub struct Frame {
    bounds: Rect,
    dpi: u32,
    pixels: Arc<Vec<u8>>,
}

impl Frame {
    pub fn new(bounds: Rect, dpi: u32, pixels: Arc<Vec<u8>>) -> Result<Self> {
        if !(24..=1536).contains(&dpi) || bounds.pixel_bytes()? != pixels.len() {
            return Err(Error::new("Invalid monitor frame"));
        }
        Ok(Self {
            bounds,
            dpi,
            pixels,
        })
    }
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
    pub fn dpi(&self) -> u32 {
        self.dpi
    }
    pub fn scale(&self) -> f32 {
        self.dpi as f32 / 96.
    }
    pub fn rgba(&self) -> &[u8] {
        &self.pixels
    }
    pub fn shared_rgba(&self) -> Arc<Vec<u8>> {
        self.pixels.clone()
    }
    pub fn pixel(&self, point: Point) -> Option<[u8; 4]> {
        if !self.bounds.contains(point) {
            return None;
        }
        let offset = self.index(point.x, point.y);
        self.pixels[offset..offset + 4].try_into().ok()
    }
    fn index(&self, x: i32, y: i32) -> usize {
        ((y - self.bounds.top) as usize * self.bounds.width() as usize
            + (x - self.bounds.left) as usize)
            * 4
    }
}

#[derive(Clone)]
pub struct Frozen {
    frames: Arc<[Frame]>,
    bounds: Rect,
}

impl Frozen {
    pub fn new(frames: Vec<Frame>) -> Result<Self> {
        if frames.is_empty() || frames.len() > 64 {
            return Err(Error::new("Invalid monitor count"));
        }
        let mut bounds = frames[0].bounds;
        let mut bytes = 0usize;
        for frame in &frames {
            bytes = bytes
                .checked_add(frame.pixels.len())
                .ok_or(Error::new("Frame size overflow"))?;
            if bytes > 512 * 1024 * 1024 {
                return Err(Error::new("Desktop capture exceeds the memory budget"));
            }
            bounds.left = bounds.left.min(frame.bounds.left);
            bounds.top = bounds.top.min(frame.bounds.top);
            bounds.right = bounds.right.max(frame.bounds.right);
            bounds.bottom = bounds.bottom.max(frame.bounds.bottom);
        }
        if bounds.right.checked_sub(bounds.left).is_none()
            || bounds.bottom.checked_sub(bounds.top).is_none()
        {
            return Err(Error::new("Desktop coordinates exceed the supported range"));
        }
        Ok(Self {
            frames: frames.into(),
            bounds,
        })
    }
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
    pub fn layout(&self) -> Vec<Rect> {
        self.frames.iter().map(Frame::bounds).collect()
    }
    pub fn monitors(&self) -> Vec<(Rect, f32)> {
        self.frames.iter().map(|f| (f.bounds, f.scale())).collect()
    }
    pub fn same_layout(&self, other: &Self) -> bool {
        self.monitors() == other.monitors()
    }
    pub fn pixel(&self, point: Point) -> Option<[u8; 4]> {
        self.frames
            .iter()
            .rev()
            .find_map(|frame| frame.pixel(point))
    }
    pub fn sample(&self, point: Point) -> Option<PixelSample> {
        let sample = |p| match self.pixel(p)? {
            [_, _, _, 0] => None,
            [r, g, b, _] => Some(Rgb(r, g, b)),
        };
        let color = sample(point)?;
        let grid = std::array::from_fn(|i| {
            sample(Point {
                x: point.x.checked_add((i % 15) as i32 - 7)?,
                y: point.y.checked_add((i / 15) as i32 - 4)?,
            })
        });
        Some(PixelSample { point, color, grid })
    }
    pub fn crop(&self, bounds: Rect) -> Result<Image> {
        self.crop_cancellable(bounds, &AtomicBool::new(false))
    }
    pub fn crop_cancellable(&self, bounds: Rect, cancel: &AtomicBool) -> Result<Image> {
        if !self.bounds.contains_rect(bounds) || cancel.load(Ordering::Acquire) {
            return Err(Error::new("Invalid or cancelled crop"));
        }
        let mut pixels = vec![255; bounds.pixel_bytes()?];
        let mut copied = false;
        for frame in self.frames.iter() {
            let Some(region) = frame.bounds.intersection(bounds) else {
                continue;
            };
            copied = true;
            let bytes = region.width() as usize * 4;
            for y in region.top..region.bottom {
                if cancel.load(Ordering::Acquire) {
                    return Err(Error::new("Crop cancelled"));
                }
                let from = frame.index(region.left, y);
                let at = ((y - bounds.top) as usize * bounds.width() as usize
                    + (region.left - bounds.left) as usize)
                    * 4;
                pixels[at..at + bytes].copy_from_slice(&frame.pixels[from..from + bytes]);
            }
        }
        if !copied {
            return Err(Error::new("Selection contains no screen pixels"));
        }
        Ok(Image { bounds, pixels })
    }
}

/// Output for clipboard, OCR, files and pins. Contains straight RGBA.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub bounds: Rect,
    pub pixels: Vec<u8>,
}
/// Premultiplied RGBA for sampling and composition only.
#[derive(Clone, PartialEq, Eq)]
pub struct Raster {
    pub bounds: Rect,
    pub pixels: Vec<u8>,
}

macro_rules! format_summary {
    ($type:ty) => {
        impl std::fmt::Debug for $type {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($type))
                    .field("bounds", &self.bounds)
                    .finish_non_exhaustive()
            }
        }
    };
}
format_summary!(Image);
format_summary!(Raster);

impl Image {
    pub fn new(bounds: Rect, pixels: Vec<u8>) -> Result<Self> {
        let image = Self { bounds, pixels };
        image.validate()?;
        Ok(image)
    }
    pub fn validate(&self) -> Result<()> {
        if self.bounds.pixel_bytes()? != self.pixels.len() {
            return Err(Error::new("Invalid RGBA length"));
        }
        Ok(())
    }
    pub fn width(&self) -> u32 {
        self.bounds.width()
    }
    pub fn height(&self) -> u32 {
        self.bounds.height()
    }
    pub fn into_raster(mut self) -> Result<Raster> {
        self.validate()?;
        for p in self.pixels.as_chunks_mut::<4>().0 {
            let a = u16::from(p[3]);
            if a != 255 {
                for ch in &mut p[..3] {
                    *ch = ((u16::from(*ch) * a + 127) / 255) as u8;
                }
            }
        }
        Ok(Raster {
            bounds: self.bounds,
            pixels: self.pixels,
        })
    }
    pub fn png(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes)
            .write_image(
                &self.pixels,
                self.width(),
                self.height(),
                ExtendedColorType::Rgba8,
            )
            .map_err(|_| Error::new("PNG encoding failed"))?;
        Ok(bytes)
    }
    pub fn jpeg(&self, quality: u8) -> Result<Vec<u8>> {
        self.validate()?;
        if !(1..=100).contains(&quality) || self.width() > 65535 || self.height() > 65535 {
            return Err(Error::new("Unsupported JPEG settings"));
        }
        let mut opaque = Vec::with_capacity(self.pixels.len() / 4 * 3);
        for p in self.pixels.as_chunks::<4>().0 {
            let alpha = u16::from(p[3]);
            for &ch in &p[..3] {
                opaque.push((((u16::from(ch) * alpha + 127) / 255) + (255 - alpha)) as u8);
            }
        }
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, quality)
            .write_image(
                &opaque,
                self.width(),
                self.height(),
                ExtendedColorType::Rgb8,
            )
            .map_err(|_| Error::new("JPEG encoding failed"))?;
        Ok(bytes)
    }
}

impl Raster {
    pub fn into_image(mut self) -> Result<Image> {
        if self.bounds.pixel_bytes()? != self.pixels.len() {
            return Err(Error::new("Invalid raster length"));
        }
        for p in self.pixels.as_chunks_mut::<4>().0 {
            let a = u32::from(p[3]);
            if a == 0 {
                p.fill(0);
            } else if a != 255 {
                for ch in &mut p[..3] {
                    *ch = ((u32::from(*ch) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        Ok(Image {
            bounds: self.bounds,
            pixels: self.pixels,
        })
    }
}

#[derive(Clone, Debug)]
pub struct CaptureFrame {
    pub revision: u64,
    pub serial: u64,
    pub regions: Vec<Raster>,
}
