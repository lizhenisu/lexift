//! One-shot physical RGBA frames, independent of window rendering and OCR.
//! Capture only on explicit user intent before presenting a selection overlay.
use crate::Rect;
use std::{
    io::{Error, ErrorKind, Result},
    sync::Arc,
};

#[cfg(windows)]
mod windows;
#[cfg(all(windows, feature = "native-tests"))]
pub use windows::{restrict_desktop_for_test, with_refresh_windows};

const MAX_FRAME: u64 = 40_000_000;
const MAX_TOTAL: u64 = 120_000_000;
const MAX_DISPLAYS: usize = 64;

fn invalid() -> Error {
    ErrorKind::InvalidInput.into()
}
fn extent(r: Rect) -> Result<(i32, i32)> {
    if r.width() <= 0 || r.height() <= 0 {
        return Err(invalid());
    }
    Ok((
        r.x().checked_add(r.width()).ok_or_else(invalid)?,
        r.y().checked_add(r.height()).ok_or_else(invalid)?,
    ))
}
fn size(r: Rect) -> Result<usize> {
    extent(r)?;
    let pixels = (r.width() as u64) * (r.height() as u64);
    if pixels > MAX_FRAME {
        return Err(invalid());
    }
    Ok(pixels as usize * 4)
}

fn checked_vec(bytes: usize, fill: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    out.try_reserve_exact(bytes)
        .map_err(|_| ErrorKind::OutOfMemory)?;
    out.resize(bytes, fill);
    Ok(out)
}

/// A frozen surface. Clones share the captured storage. Do not implement
/// Debug or Serialize: frame content must not leak into diagnostics.
#[derive(Clone)]
pub struct Frame {
    bounds: Rect,
    dpi: u32,
    rgba: Arc<Vec<u8>>,
}
impl Frame {
    pub fn new(bounds: Rect, rgba: Vec<u8>) -> Result<Self> {
        Self::with_dpi(bounds, 96, rgba)
    }
    pub fn with_dpi(bounds: Rect, dpi: u32, rgba: Vec<u8>) -> Result<Self> {
        if size(bounds)? != rgba.len() || dpi == 0 {
            return Err(invalid());
        }
        Ok(Self {
            bounds,
            dpi,
            rgba: Arc::new(rgba),
        })
    }
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
    pub fn dpi(&self) -> u32 {
        self.dpi
    }
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
    pub fn shared_rgba(&self) -> Arc<Vec<u8>> {
        self.rgba.clone()
    }
}

#[derive(Clone)]
pub struct Desktop {
    bounds: Rect,
    frames: Arc<[Frame]>,
}

impl Desktop {
    pub fn from_frames(frames: Vec<Frame>) -> Result<Self> {
        if frames.is_empty() || frames.len() > MAX_DISPLAYS {
            return Err(invalid());
        }
        let mut min = (i32::MAX, i32::MAX);
        let mut max = (i32::MIN, i32::MIN);
        let mut bytes = 0u64;
        for frame in &frames {
            let r = frame.bounds;
            bytes += size(r)? as u64;
            let (x2, y2) = extent(r)?;
            min = (min.0.min(r.x()), min.1.min(r.y()));
            max = (max.0.max(x2), max.1.max(y2));
        }
        if bytes > MAX_TOTAL * 4 {
            return Err(invalid());
        }
        let bounds = Rect::new(
            min.0,
            min.1,
            max.0.checked_sub(min.0).ok_or_else(invalid)?,
            max.1.checked_sub(min.1).ok_or_else(invalid)?,
        );
        Ok(Self {
            bounds,
            frames: frames.into(),
        })
    }
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    /// Copy intersecting physical rows only. Gaps in irregular layouts are
    /// opaque white. Reject a stale selection extending off this snapshot.
    pub fn crop(&self, selection: Rect) -> Result<Vec<u8>> {
        let bytes = size(selection)?;
        let (right, bottom) = extent(selection)?;
        let (x2, y2) = extent(self.bounds)?;
        if selection.x() < self.bounds.x()
            || selection.y() < self.bounds.y()
            || right > x2
            || bottom > y2
        {
            return Err(invalid());
        }
        let mut rgba = checked_vec(bytes, 255)?;
        for frame in self.frames() {
            let r = frame.bounds;
            let (x2, y2) = extent(r)?;
            let x = selection.x().max(r.x());
            let y = selection.y().max(r.y());
            let end_x = right.min(x2);
            let end_y = bottom.min(y2);
            if end_x <= x || end_y <= y {
                continue;
            }
            let n = (end_x - x) as usize * 4;
            for row in y..end_y {
                let src = ((row - r.y()) as usize * r.width() as usize + (x - r.x()) as usize) * 4;
                let dst = ((row - selection.y()) as usize * selection.width() as usize
                    + (x - selection.x()) as usize)
                    * 4;
                rgba[dst..dst + n].copy_from_slice(&frame.rgba[src..src + n]);
            }
        }
        Ok(rgba)
    }
}

/// Run off the UI thread. A partial or changed display configuration fails
/// the entire request and drops all temporary buffers.
pub fn desktop() -> Result<Desktop> {
    #[cfg(windows)]
    return windows::capture();
    #[cfg(not(windows))]
    Err(ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_pixels_are_contiguous_across_mixed_dpi_and_white_across_gaps() {
        let a = Frame::with_dpi(Rect::new(-3, -1, 3, 2), 96, [25, 50, 75, 255].repeat(6)).unwrap();
        let b = Frame::with_dpi(Rect::new(0, 0, 3, 3), 120, [90, 100, 200, 255].repeat(9)).unwrap();
        let desktop = Desktop::from_frames(vec![a, b]).unwrap();
        assert_eq!(desktop.bounds(), Rect::new(-3, -1, 6, 4));
        let bytes = desktop.crop(Rect::new(-1, -1, 2, 3)).unwrap();
        assert_eq!(
            bytes,
            [
                25, 50, 75, 255, 255, 255, 255, 255, 25, 50, 75, 255, 90, 100, 200, 255, 255, 255,
                255, 255, 90, 100, 200, 255
            ]
        );
        assert!(desktop.crop(Rect::new(-4, 0, 1, 1)).is_err());
        assert!(desktop.crop(Rect::new(3, 0, 1, 1)).is_err());
        assert_eq!(desktop.crop(Rect::new(-1, 2, 1, 1)).unwrap(), [255; 4]);
    }
    #[test]
    fn frame_order_and_arithmetic_are_checked_before_allocating() {
        assert!(Desktop::from_frames(vec![]).is_err());
        assert!(Frame::new(Rect::new(0, 0, 1, 1), vec![0; 3]).is_err());
        assert_eq!(size(Rect::new(0, 0, 8000, 5000)).unwrap(), 160_000_000);
        assert!(size(Rect::new(0, 0, 8000, 5001)).is_err());
        assert!(size(Rect::new(i32::MAX, 0, 1, 1)).is_err());
        assert!(size(Rect::new(0, 0, -1, 1)).is_err());
        let a = Frame::new(Rect::new(i32::MIN, 0, 1, 1), vec![0; 4]).unwrap();
        let b = Frame::new(Rect::new(i32::MAX - 1, 0, 1, 1), vec![0; 4]).unwrap();
        assert!(Desktop::from_frames(vec![a, b]).is_err());
    }
}
