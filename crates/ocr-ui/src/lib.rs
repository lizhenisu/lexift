//! OCR result controls. The host owns recognition, clipboard and translation.
use gpui_kit::*;
use lexift_ui::Appearance;
mod document;
#[cfg(test)]
mod tests;
mod view;
mod words;
pub use document::OcrResult;
use document::Phase;
use lexift_ocr::Error;
pub use view::OcrProgress;
use words::Label;

pub const WIDTH: i32 = 572;
pub const HEIGHT: i32 = 268;
pub const MIN_WIDTH: u32 = 362;
pub const MIN_HEIGHT: u32 = 238;
pub const PROGRESS_WIDTH: i32 = 244;
pub const PROGRESS_HEIGHT: i32 = 58;

/// The body stays with the document and is never formatted in diagnostics.
pub enum View {
    Working,
    Ready(String),
    Failed(Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyTicket {
    entity: EntityId,
    revision: u64,
    serial: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyFeedback {
    Copied,
    ClipboardChanged,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Copy(CopyTicket),
    Translate,
    Retry,
    Settings,
    Drag,
    Resize(i32),
    Close,
}
