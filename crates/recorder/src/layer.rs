//! Only the recording worker is allowed to see a protected frame. Pixels are
//! borrowed for one call and must never be reported through a UI event.
use crate::{Identity, Result};
use lexift_capture::Rect;
use std::sync::atomic::AtomicBool;

/// The capture timestamp is in 100 ns QPC units. An unchanged source may
/// legitimately repeat at several frame deadlines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub owner: Identity,
    pub region: Rect,
    pub window_epoch: u64,
    pub source_100ns: i64,
    pub changed: bool,
    pub finishing: bool,
    /// A paused edit may use the retained crop, never a new desktop sample.
    pub preview_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    /// A newer document replaced this one while its effects were being drawn.
    Superseded,
    /// Retain the previous converted frame. Never valid on the first frame.
    Unchanged,
    /// No overlays or pointer. Convert the unmodified authorized sample.
    Source,
    /// The entire output slice has been initialized with composited BGRA.
    Composed,
}

/// One instance per recording. Implementations receive only the permitted
/// physical crop, never a whole monitor. They must compose the pointer last.
/// A failed render must stop acceptance, never fall back to the clean source.
pub trait FrameLayer: Send {
    fn compose(
        &mut self,
        sample: Sample,
        source: &[u8],
        output: &mut [u8],
        cancelled: &AtomicBool,
    ) -> Result<Output>;
}

// The backend owns this object. Cancelling the host request signals an
// in-flight renderer even if the ordinary control queue is temporarily full.
#[cfg(any(windows, test))]
mod active {
    use super::*;
    use crate::Error;
    use std::sync::{Arc, atomic::Ordering};

    pub(crate) struct Active {
        pub cancelled: Arc<AtomicBool>,
        worker: Box<dyn FrameLayer>,
        converted: bool,
    }

    impl Active {
        pub fn new(worker: Box<dyn FrameLayer>) -> Self {
            Self {
                worker,
                cancelled: Arc::new(AtomicBool::new(false)),
                converted: false,
            }
        }

        pub fn render(
            &mut self,
            sample: Sample,
            clean: &[u8],
            scratch: &mut [u8],
        ) -> Result<Output> {
            let expected = sample
                .region
                .pixel_bytes()
                .map_err(|_| Error::Unavailable)?;
            if clean.len() != expected || scratch.len() != expected || sample.source_100ns <= 0 {
                return Err(Error::SourceLost);
            }
            if self.cancelled.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let output = self
                .worker
                .compose(sample, clean, scratch, &self.cancelled)?;
            if self.cancelled.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            if output == Output::Unchanged && (!self.converted || sample.changed) {
                return Err(Error::SourceLost);
            }
            if !sample.preview_only && output != Output::Superseded {
                self.converted = true;
            }
            Ok(output)
        }
    }
}
#[cfg(any(windows, test))]
pub(crate) use active::Active;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use std::sync::atomic::Ordering;

    struct Probe;
    impl FrameLayer for Probe {
        fn compose(
            &mut self,
            _: Sample,
            src: &[u8],
            scratch: &mut [u8],
            cancel: &AtomicBool,
        ) -> Result<Output> {
            match src[0] {
                0 => Ok(Output::Unchanged),
                1 => {
                    scratch.fill(19);
                    Ok(Output::Composed)
                }
                2 => Ok(Output::Superseded),
                3 => {
                    cancel.store(true, Ordering::Release);
                    Ok(Output::Source)
                }
                _ => Err(Error::Unavailable),
            }
        }
    }

    fn sample() -> Sample {
        Sample {
            owner: Identity {
                session: 1,
                operation: 3,
                request: 5,
            },
            region: Rect::new(-2, 4, 2, 6),
            window_epoch: 2,
            source_100ns: 20,
            changed: false,
            finishing: false,
            preview_only: false,
        }
    }

    #[test]
    fn a_paused_preview_cannot_authorize_a_raw_or_uninitialized_frame() {
        let mut layer = Active::new(Box::new(Probe));
        let s = sample();
        let mut scratch = [0u8; 32];
        let render =
            |layer: &mut Active, s: Sample, byte, buf: &mut [u8]| layer.render(s, &[byte; 32], buf);
        assert_eq!(
            render(&mut layer, s, 2, &mut scratch),
            Ok(Output::Superseded)
        );
        assert_eq!(
            render(&mut layer, s, 0, &mut scratch),
            Err(Error::SourceLost)
        );
        let paused = Sample {
            preview_only: true,
            ..s
        };
        assert_eq!(
            render(&mut layer, paused, 1, &mut scratch),
            Ok(Output::Composed)
        );
        assert_eq!(
            render(&mut layer, s, 0, &mut scratch),
            Err(Error::SourceLost)
        );
        let source = [1u8; 32];
        assert_eq!(layer.render(s, &source, &mut scratch), Ok(Output::Composed));
        assert_eq!(source, [1; 32]);
        assert_eq!(scratch, [19; 32]);
        assert_eq!(
            render(&mut layer, s, 0, &mut scratch),
            Ok(Output::Unchanged)
        );
        let changed = Sample { changed: true, ..s };
        assert_eq!(
            render(&mut layer, changed, 0, &mut scratch),
            Err(Error::SourceLost)
        );
    }

    #[test]
    fn reject_wrong_size_cancelled_or_failed_composition_before_conversion() {
        let mut layer = Active::new(Box::new(Probe));
        let mut scratch = [42; 32];
        let s = sample();
        for bytes in [0, 1, 31] {
            assert!(layer.render(s, &[1; 32][..bytes], &mut scratch).is_err());
            assert!(layer.render(s, &[1; 32], &mut scratch[..bytes]).is_err());
        }
        assert_eq!(
            layer.render(s, &[9; 32], &mut scratch),
            Err(Error::Unavailable)
        );
        assert_eq!(
            layer.render(s, &[3; 32], &mut scratch),
            Err(Error::Cancelled)
        );
        assert_eq!(
            layer.render(s, &[1; 32], &mut scratch),
            Err(Error::Cancelled)
        );
        assert_eq!(scratch, [42; 32]);
    }
}
