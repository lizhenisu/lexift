//! Pure command metadata and request identity shared by Lexift's entry points.
//! Feature crates register static definitions. The app owns dispatch and side effects.

mod catalog;
mod hotkey;
mod request;
mod search;
mod target;

pub use catalog::{Catalog, Command, RegistrationError};
pub use hotkey::{Feature, Hotkey, HotkeyError};
pub use request::{InFlight, Request};
pub use target::{Target, TargetList};

/// Stable key for a registered operation, independent of label and invocation source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CommandId(&'static str);

impl CommandId {
    /// Shared boundary for built-in registration and persisted recent command keys.
    /// Commands use short ASCII identifiers independent of labels and user input.
    pub fn is_valid_key(key: &str) -> bool {
        (1..=128).contains(&key.len())
            && key.as_bytes()[0].is_ascii_alphanumeric()
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    }

    /// Registration validates the key's syntax and uniqueness.
    pub const fn new(key: &'static str) -> Self {
        Self(key)
    }

    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

pub const OPEN_SETTINGS: CommandId = CommandId::new("app.settings");
pub const TOGGLE_THEME: CommandId = CommandId::new("app.toggle-theme");
pub const OPEN_GUIDE: CommandId = CommandId::new("app.guide");
pub const QUIT: CommandId = CommandId::new("app.quit");

/// Source identity only. The owning feature keeps any captured text or pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    App,
    Selection(u64),
    /// The explicit user request offered when passive selection failed.
    /// Carries an invocation identity, never the text or a window handle.
    SelectionRequest(u64),
    ClipboardText(u32),
    ClipboardImage(u32),
}

/// Requested panel behavior on success. Failure or cancellation does not consume the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    /// Close only after the destination is ready.
    OpenWindow,
    /// Commit the side effect before dismissing the invoking surface.
    CloseOnSuccess,
    KeepPanel,
    Quit,
}
