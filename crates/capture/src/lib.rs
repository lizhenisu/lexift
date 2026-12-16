//! Physical screen selection and immutable RGBA capture processing.
//! UI, desktop access and file dialogs live outside this crate.
mod area;
pub mod batch;
pub mod combine;
pub mod cursor;
pub mod decoration;
pub mod element_candidate;
pub mod filename;
mod frame;
pub mod freehand;
pub mod geometry;
pub mod layers;
pub mod long_capture;
pub mod mask;
mod outline;
pub mod paths;
pub mod polygon;
pub mod preferences;
pub mod presets;
pub mod region;
pub mod rounding;
pub mod save;
mod selection;
pub mod snapshot;
pub mod window_candidate;

pub use cursor::Cursor;
pub use decoration::Decoration;
pub use element_candidate::{
    ElementCandidate, ElementQuery, ElementQueryResult, Graph, Navigation,
};
pub use frame::{CaptureFrame, Frame, Frozen, Image, Raster};
pub use geometry::{Bounds, Point, Rect};
pub use layers::Layer;
pub use long_capture::Stitcher;
pub use mask::Mask;
pub use presets::{CustomCapture, CustomPreferences, LastRegion};
pub use region::{
    AspectRatio, RegionAdjustment, RegionDragKeys, RegionEditor, RegionNudge, RegionSelection,
    SelectionContext, SizeAxis,
};
pub use selection::{Mode, Output, Selection};
pub use snapshot::{PixelSample, Rgb};
pub use window_candidate::WindowCandidate;

pub const MAX_PIXELS: u64 = 40_000_000;
/// Identity only. This data never grants native window access.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowToken(pub isize);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error(&'static str);
impl Error {
    pub const fn new(message: &'static str) -> Self {
        Self(message)
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;
