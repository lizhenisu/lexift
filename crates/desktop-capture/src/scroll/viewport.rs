//! Synchronous one-frame region capture. The long-capture host supplies
//! cancellation, step scheduling and a single bounded source of demand.
use lexift_capture::{Image, Raster, Rect, WindowToken};
use std::{
    io::{self, ErrorKind},
    sync::atomic::{AtomicBool, Ordering},
};

#[cfg(windows)]
mod windows;
#[cfg(all(windows, feature = "native-tests"))]
pub use windows::restrict_viewport_for_test;
#[cfg(all(not(windows), feature = "native-tests"))]
pub fn restrict_viewport_for_test(_: u32, _: &[isize]) -> io::Result<()> {
    crate::denied()
}

// An error for one rejected sample. Keep only the intersection bit. Do not
// expose the covering window, its owner, bounds, class, text or pixels.
#[cfg(all(windows, feature = "native-tests"))]
#[derive(Debug)]
struct Obstruction(bool);

#[cfg(all(windows, feature = "native-tests"))]
impl std::fmt::Display for Obstruction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Synthetic source obscured")
    }
}
#[cfg(all(windows, feature = "native-tests"))]
impl std::error::Error for Obstruction {}

#[cfg(all(windows, feature = "native-tests"))]
fn obstruction(card: Rect, overlay: Rect, viewport: Rect) -> io::Error {
    let Some(blocked) = card.intersection(overlay) else {
        return ErrorKind::PermissionDenied.into();
    };
    io::Error::new(
        ErrorKind::PermissionDenied,
        Obstruction(blocked.intersection(viewport).is_some()),
    )
}

/// An immutable physical rectangle and its display topology. Construct on
/// explicit user intent. Read on a background worker, one frame at a time.
pub struct Viewport {
    bounds: Rect,
    #[cfg(windows)]
    source: windows::Source,
    busy: AtomicBool,
}

impl Viewport {
    /// Only a confirmed, visible obstruction on a registered card has this
    /// classification. False refers to the *first* obstruction encountered.
    /// It does not establish that the selected rectangle was clear.
    #[cfg(all(windows, feature = "native-tests"))]
    pub fn fixture_overlap(error: &io::Error) -> Option<bool> {
        if error.kind() != ErrorKind::PermissionDenied {
            return None;
        }
        error.get_ref()?.downcast_ref::<Obstruction>().map(|v| v.0)
    }

    /// List every overlay, toolbar and preview by top-level window token.
    /// The host must already have enabled capture exclusion on these windows.
    pub fn new(bounds: Rect, excluded: &[WindowToken]) -> io::Result<Self> {
        #[cfg(windows)]
        {
            Ok(Self {
                bounds,
                source: windows::Source::new(bounds, excluded)?,
                busy: AtomicBool::new(false),
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (bounds, excluded);
            Err(ErrorKind::Unsupported.into())
        }
    }
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Return an opaque, straight-alpha physical frame. A changed display,
    /// lost exclusion or cancellation discards the entire sample.
    pub fn read(&self, cancel: &AtomicBool) -> io::Result<Image> {
        struct Release<'a>(&'a AtomicBool);
        impl Drop for Release<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        check(cancel)?;
        self.busy
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map_err(|_| ErrorKind::WouldBlock)?;
        let _active = Release(&self.busy);
        #[cfg(windows)]
        return self.source.read(self.bounds, cancel);
        #[cfg(not(windows))]
        Err(ErrorKind::Unsupported.into())
    }

    /// The capture alpha is always 255, so the same allocation is a valid
    /// premultiplied source for Stitcher::from_capture and Stitcher::sample.
    pub fn read_raster(&self, cancel: &AtomicBool) -> io::Result<Raster> {
        let Image { bounds, pixels } = self.read(cancel)?;
        Ok(Raster { bounds, pixels })
    }
}

fn check(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(ErrorKind::Interrupted.into())
    } else {
        Ok(())
    }
}

#[cfg(any(windows, test))]
fn size(bounds: Rect) -> io::Result<usize> {
    use lexift_capture::long_capture::{MAX_BUFFER_BYTES, MAX_HEIGHT, MAX_PIXELS};
    let bytes = bounds.pixel_bytes().map_err(|_| ErrorKind::InvalidInput)?;
    if bounds.width() as usize > MAX_HEIGHT
        || bounds.height() as usize > MAX_HEIGHT
        || bytes / 4 > MAX_PIXELS
        || bytes / 4 > MAX_BUFFER_BYTES / 60
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(bytes)
}

#[cfg(any(windows, test))]
fn tiles(bounds: Rect, displays: &[Rect]) -> io::Result<Vec<(usize, Rect)>> {
    let pixels = size(bounds)? / 4;
    if !(1..=64).contains(&displays.len()) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut covered = 0usize;
    let mut tiles = Vec::<(usize, Rect)>::new();
    for (index, display) in displays.iter().enumerate() {
        let Some(part) = bounds.intersection(*display) else {
            continue;
        };
        if tiles
            .iter()
            .any(|(_, other)| other.intersection(part).is_some())
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        covered += part.width() as usize * part.height() as usize;
        tiles.push((index, part));
    }
    if pixels != covered {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(tiles)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(all(windows, feature = "native-tests"))]
    #[test]
    fn occlusion_diagnostics_cannot_admit_a_frame_or_identify_another_window() {
        let card = Rect::new(-200, -40, 0, 100);
        let viewport = Rect::new(-160, -20, 40, 30);
        for (block, classification) in [
            (Rect::new(-161, -21, -159, -19), Some(true)),
            (Rect::new(-200, -40, -160, -20), Some(false)),
            (Rect::new(-3, 30, 22, 42), Some(false)),
            (Rect::new(0, 1, 50, 9), None),
            (Rect::default(), None),
        ] {
            let failure = obstruction(card, block, viewport);
            assert_eq!(failure.kind(), ErrorKind::PermissionDenied);
            assert_eq!(Viewport::fixture_overlap(&failure), classification);
        }
        for error in [
            ErrorKind::PermissionDenied.into(),
            ErrorKind::Interrupted.into(),
            io::Error::new(ErrorKind::PermissionDenied, "Synthetic source obscured"),
            io::Error::new(ErrorKind::Interrupted, Obstruction(true)),
        ] {
            assert_eq!(Viewport::fixture_overlap(&error), None);
        }
    }

    #[test]
    fn reject_gaps_overlap_and_excessive_stitch_buffers() {
        let screens = [Rect::new(-200, -20, 0, 140), Rect::new(0, 0, 320, 240)];
        let r = Rect::new(-60, 0, 130, 120);
        assert_eq!(
            tiles(r, &screens).unwrap(),
            [
                (0, Rect::new(-60, 0, 0, 120)),
                (1, Rect::new(0, 0, 130, 120))
            ]
        );
        assert!(tiles(Rect::new(-60, -1, 130, 120), &screens).is_err());
        assert!(tiles(Rect::new(-60, 0, 130, 141), &screens).is_err());
        assert!(tiles(r, &[r, r]).is_err());
        assert!(tiles(r, &[]).is_err());
        assert!(size(Rect::new(0, 0, 3840, 2160)).is_ok());
        assert!(size(Rect::new(0, 0, 5120, 2880)).is_err());
        assert!(size(Rect::new(0, 0, 32769, 2)).is_err());
        assert!(size(Rect::new(i32::MIN, -1, i32::MAX, 1)).is_err());
    }
    #[cfg(all(windows, feature = "native-tests"))]
    #[test]
    fn unconfigured_fixture_never_opens_a_source() {
        let rect = Rect::new(0, 0, 200, 200);
        assert!(Viewport::new(rect, &[]).is_err_and(|e| e.kind() == ErrorKind::PermissionDenied));
        assert!(
            crate::scroll::Target::arm(rect, None)
                .is_err_and(|e| e.kind() == ErrorKind::PermissionDenied)
        );
        assert!(
            crate::snapshot(Default::default())
                .is_err_and(|e| e.kind() == ErrorKind::PermissionDenied)
        );
    }
}
