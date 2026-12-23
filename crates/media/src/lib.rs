//! Bounded video, audio, preview and export primitives for sealed recordings.
#[cfg(windows)]
mod animate;
#[cfg(windows)]
mod aperture;
mod artifact;
pub mod audio;
pub mod clock;
#[cfg(windows)]
pub mod codec;
#[cfg(any(windows, test))]
mod color;
mod dialog;
#[cfg(windows)]
mod encoder;
mod export;
#[cfg(feature = "native-tests")]
pub use dialog::restrict_dialog_for_test;
pub use dialog::{SaveDialog, serve_dialog};
pub mod gif;
mod preview;
#[cfg(windows)]
mod reader;
#[cfg(all(windows, not(feature = "native-tests")))]
mod sound;
pub mod timeline;
#[cfg(windows)]
mod trim;
mod video;

pub use artifact::{Artifact, ArtifactInfo};
pub use export::{Destination, Export, ExportProgress, ExportStage};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedFrame {
    pub index: u64,
    pub pts_100ns: i64,
    pub image: lexift_capture::Image,
}
#[cfg(any(windows, test))]
fn timeline_indices(frames: u64) -> impl Iterator<Item = u64> {
    let count = frames.min(12);
    (0..count).map(move |slot| {
        let last = u128::from(frames - 1);
        (u128::from(slot) * last / u128::from((count - 1).max(1))) as u64
    })
}

impl Artifact {
    /// Decode up to twelve evenly spaced frames on one worker-owned reader.
    /// The callback receives a single frame at a time and can stop the scan.
    pub fn visit_timeline(
        &self,
        cancel: &std::sync::atomic::AtomicBool,
        consume: impl FnMut(DecodedFrame) -> Result<()>,
    ) -> Result<()> {
        #[cfg(windows)]
        {
            export::check(cancel)?;
            let mut consume = consume;
            let mut reader = reader::Reader::open(self.path()?, self.info)?;
            let crop = FrameCrop::full(self.info.width, self.info.height);
            for index in timeline_indices(self.info.frames) {
                let frame = reader.read(index, crop, cancel)?;
                export::check(cancel)?;
                consume(frame)?;
            }
            export::check(cancel)
        }
        #[cfg(not(windows))]
        {
            let _ = (cancel, consume);
            Err(Error::Unsupported)
        }
    }

    /// Decode one selected frame off the UI thread. No speaker or visual surface.
    pub fn frame(
        &self,
        index: u64,
        crop: Option<FrameCrop>,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<DecodedFrame> {
        #[cfg(windows)]
        {
            export::check(cancel)?;
            reader::Reader::open(self.path()?, self.info)?.read(
                index,
                crop.unwrap_or(FrameCrop::full(self.info.width, self.info.height)),
                cancel,
            )
        }
        #[cfg(not(windows))]
        {
            let _ = (index, crop, cancel);
            Err(Error::Unsupported)
        }
    }
}
pub use audio::{Devices, Mode as AudioMode};
pub use gif::{Format, Plan as GifPlan, Rejection as GifRejection};
pub use preview::{Preview, PreviewListener, PreviewNotice, View};
pub use timeline::{ExportAudio, FrameCrop, Range, Selection as Edit, Speed};
pub use video::{ArtifactId, FrameRate, Identity, Interruption, Quality, Video};

/// A bounded capture error. Source identifies the affected logical input,
/// never an endpoint ID. Mixed denotes a joint output or timing failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioFailure {
    pub source: AudioMode,
    pub kind: AudioFault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFault {
    MissingEndpoint,
    InitializationFailed,
    PermissionDenied,
    DeviceChanged,
    DeviceDisconnected,
    ServiceUnavailable,
    UnsupportedFormat,
    Backlog,
    NoSamples,
    Unresponsive,
    Timing,
}

/// Diagnostic values deliberately exclude filenames, device IDs, media
/// samples and strings supplied by the OS or external providers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid(&'static str),
    Unsupported,
    Cancelled,
    Busy,
    Stale,
    Unavailable,
    MediaUnavailable,
    PermissionDenied,
    SourceLost,
    Decode,
    Encode,
    Audio,
    AudioCapture(AudioFailure),
    Finalize,
    Io(std::io::ErrorKind),
    Exists,
}
impl Error {
    pub const fn new(message: &'static str) -> Self {
        Self::Invalid(message)
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) => f.write_str(message),
            other => write!(f, "{other:?}"),
        }
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind;
        match e.kind() {
            ErrorKind::PermissionDenied => Self::PermissionDenied,
            ErrorKind::AlreadyExists => Self::Exists,
            ErrorKind::Unsupported => Self::Unsupported,
            other => Self::Io(other),
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod timeline_tests {
    use super::timeline_indices;

    #[test]
    fn strip_is_bounded_uniform_and_includes_both_ends() {
        for frames in [0, 1, 2, 11, 12, 13, 59, 120, 36_000, u64::MAX] {
            let ids: Vec<_> = timeline_indices(frames).collect();
            assert_eq!(ids.len() as u64, frames.min(12));
            if frames == 0 {
                continue;
            }
            assert_eq!(ids.first().copied(), Some(0));
            assert_eq!(ids.last().copied(), Some(frames - 1));
            let step = (frames - 1) / (frames.min(12) - 1).max(1);
            for pair in ids.windows(2) {
                assert!(pair[0] < pair[1]);
                assert!((step..=step + 1).contains(&(pair[1] - pair[0])));
            }
        }
    }
}
