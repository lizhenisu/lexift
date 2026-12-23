//! Editable annotation documents, image transformations and CPU composition.
//! All geometry uses physical pixels in the frozen image's coordinate system.

mod annotation;
mod annotation_path;
mod annotation_render;
mod annotation_scene;
mod annotation_sequence;
mod annotation_sticker;
mod composition;
mod drawing;
mod editor;
mod eraser;
mod font_service;
mod preview;
mod properties;
pub mod recording;
pub use preview::{DesktopInk, PreviewLayer, damage};
mod tools;
pub use editor::{Editor, Key, PointerRole, TextRequest};
pub use tools::{Settings, Tool};
pub const MAX_TEXT_BYTES: usize = 64 * 1024;
pub const MAX_POINTS: usize = 128 * 1024;
pub use composition::{render, render_with_cursor, samples};
pub const MAX_OBJECTS: usize = 4096;
pub const MAX_DOCUMENT_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_HISTORY_STEPS: usize = 128;
pub const MAX_HISTORY_BYTES: u64 = 96 * 1024 * 1024;
pub use annotation_render::draw_interaction;
pub use eraser::has_coverage;
/// Release per-worker byte caches when its last editor closes.
pub fn clear_render_cache() {
    annotation_sticker::clear_cache();
    annotation_text::clear_cache();
}
pub mod annotation_text;
pub use annotation_text::{resolve_watermark_template, text_bounds};
pub use font_service::{default_font_family, font_families};
pub mod annotation_erase;
pub mod image_color;
pub mod image_crop;
pub mod image_resize;
pub mod image_transform;
pub use annotation::*;
pub use lexift_capture::{
    CaptureFrame, Error, Frozen, Image, Point, Raster, Rect, Result, cursor, decoration, geometry,
    long_capture, mask, rounding, snapshot,
};
