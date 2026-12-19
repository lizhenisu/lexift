//! GPUI Kit views of the text and image histories. No window performs I/O.
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        h_flex,
        scroll::ScrollableElement,
        spinner::Spinner,
        v_flex,
    },
    *,
};
use lexift_history::{
    clipboard::{self, EntryId, Preferences},
    images::{self, Ticket},
};
use lexift_ui::{Appearance, Confirmation, Language};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

mod controls;
mod image_view;
mod labels;
mod preferences;
#[cfg(test)]
mod tests;
mod text;
pub use image_view::ImageHistory;
use labels::Label;
pub use preferences::{HistoryPreferences, confirm_history_exit};
pub use text::ClipboardHistory;

pub const CLIPBOARD_WIDTH: i32 = 420;
pub const CLIPBOARD_HEIGHT: i32 = 420;
pub const CLIPBOARD_MIN_WIDTH: u32 = 340;
pub const CLIPBOARD_MIN_HEIGHT: u32 = 300;
pub const IMAGE_WIDTH: i32 = 800;
pub const IMAGE_HEIGHT: i32 = 600;
pub const IMAGE_MIN_WIDTH: u32 = 448;
pub const IMAGE_MIN_HEIGHT: u32 = 332;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Storage,
    ClearFailed,
    DeleteFailed,
    EnableRecording,
    PauseRecording,
    RetentionLimit,
    Corrupt,
    Changed,
    Monitoring,
    ReadFailed(lexift_history::EventOrder),
    UnsupportedTarget,
    Clipboard,
    Paste,
    TooLarge,
    Busy,
    Unavailable,
    Image,
    ImageHistoryFull,
    ImageHistoryUpdate,
}

#[derive(Clone, Default)]
pub struct ClipboardStatus {
    pub snapshot: clipboard::Snapshot,
    pub preferences: Preferences,
    pub recording: bool,
    pub busy: bool,
    pub error: Option<Failure>,
}
impl Global for ClipboardStatus {}

#[derive(Clone, Default)]
pub struct ImageStatus {
    pub snapshot: images::Snapshot,
    pub busy: bool,
    pub editing: bool,
    pub error: Option<Failure>,
}
impl Global for ImageStatus {}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum PreferenceEvent {
    Save(Preferences),
    Clear {
        page: u64,
        review: clipboard::ConfirmedClear,
    },
    Retry,
    RetryRead(lexift_history::EventOrder),
}

#[derive(Clone)]
pub struct Request {
    id: EntryId,
    paste: bool,
    cancel: Arc<AtomicBool>,
}
impl Request {
    pub fn id(&self) -> EntryId {
        self.id
    }
    pub fn paste(&self) -> bool {
        self.paste
    }
    pub fn cancel(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }
}

#[derive(Clone)]
pub enum ClipboardEvent {
    Enable,
    Settings,
    Pin(bool),
    Drag,
    Close,
    Delete(EntryId),
    Transfer(Request),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageEvent {
    Edit(Ticket),
    Copy(Ticket),
    Save(Ticket),
    Pin(Ticket),
    Delete(Ticket),
    Clear(images::ConfirmedClear),
    Drag,
    Close,
}
