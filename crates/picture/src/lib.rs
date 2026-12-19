//! Bounded image import, non-destructive documents, export and pin policy.
//! Native windows, clipboard handles and dialogs are supplied by the host.
mod codec;
mod document;
mod files;
mod pins;
pub mod recognition;
mod text;
pub use text::{MAX_TEXT_PIN_BYTES, MAX_TEXT_PINS, PinnedText};
mod placement;
mod preview;
pub use document::{Axis, Candidate, Change, Document, Origin, Ready, ResizeDraft, Snapshot};
pub use files::{PreparedSave, SaveTarget};
pub use pins::{
    MAX_IMAGE_PINS, MAX_PIN_BYTES, Pin, PinAction, PinId, PinOutput, PinState, PinTask, Pins,
    Restore, Transition,
};
pub use placement::{
    MAX_VIEW_PIXELS, Placement, SMALL_PIN_EDGE, Screen, Wheel, ZOOM_PRESETS, raster_snapshot,
    raster_view,
};
pub use preview::{PreviewCache, PreviewQueue, Work};
mod format;
mod policy;
mod viewport;
pub use codec::{Info, decode, encode, inspect};
pub use format::{ImageFormat, ImageSaveOptions, screenshot_save_filename};
pub use lexift_annotation::image_color::{Brightness, Color, Contrast};
pub use lexift_annotation::image_resize::{ImageScale, Projection};
pub use lexift_annotation::image_transform::Orientation;
pub use lexift_annotation::{
    Editor, Session, image_color, image_crop, image_resize, image_transform,
};
pub use lexift_capture::{Frame, Frozen, Image, Point, Rect};
pub use policy::{Opacity, Policy};
pub use viewport::{PreciseViewport, Viewport};

pub const MAX_ENCODED_BYTES: usize = 160_000_000;
pub const MAX_PIXELS: u64 = lexift_capture::MAX_PIXELS;
pub const PREVIEW_CACHE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_WORKING_BYTES: usize = 512 * 1024 * 1024;

/// Stable non-sensitive outcomes. A path, image contents or decoder diagnostic
/// must never be carried into logs or user feedback by a conversion error.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    Cancelled,
    Unsupported,
    Corrupt,
    TooLarge,
    OutOfMemory,
    InvalidSize,
    InvalidName,
    Read,
    Write,
    Conflict,
    Busy,
    Locked,
    Stale,
    InvalidSource,
    Render,
    InvalidAction,
    Limit,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Cancelled => "Image operation cancelled",
            Self::Unsupported => "Unsupported image format",
            Self::Corrupt => "Invalid image data",
            Self::TooLarge => "Image exceeds the supported size",
            Self::OutOfMemory => "Image memory budget exceeded",
            Self::InvalidSize => "Invalid image dimensions",
            Self::InvalidName => "Invalid image name or extension",
            Self::Read => "Could not read the image",
            Self::Write => "Could not publish the image",
            Self::Conflict => "The image file changed",
            Self::Busy => "Image operation in progress",
            Self::Locked => "Pin geometry is locked",
            Self::Stale => "Image request expired",
            Self::InvalidSource => "Invalid or unavailable image source",
            Self::Render => "Image rendering failed",
            Self::InvalidAction => "Operation unavailable in the current mode",
            Self::Limit => "Image session limit reached",
        })
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;
fn check(cancel: &std::sync::atomic::AtomicBool) -> Result<()> {
    if cancel.load(std::sync::atomic::Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
