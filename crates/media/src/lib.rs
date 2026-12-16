//! Bounded video, audio, preview and export primitives for sealed recordings.
#[cfg(windows)]
mod animate;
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
impl Artifact {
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
            reader::Reader::open(&self.file, self.info)?.read(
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
    PermissionDenied,
    SourceLost,
    Decode,
    Encode,
    Audio,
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
