//! Pure command metadata and request identity shared by Lexift's entry points.
//! Feature crates register static definitions. The app owns dispatch and side effects.

mod catalog;
mod request;
mod search;

pub use catalog::{Catalog, Command, RegistrationError};
pub use request::{InFlight, Request};

/// Stable key for a registered operation, independent of label and invocation source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CommandId(&'static str);

impl CommandId {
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
pub const QUIT: CommandId = CommandId::new("app.quit");

/// Source identity only. The owning feature keeps any captured text or pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    App,
    Selection(u64),
    ClipboardText(u32),
    ClipboardImage(u32),
}

/// Requested panel behavior on success. Failure or cancellation does not consume the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    /// Close only after the destination is ready.
    OpenWindow,
    KeepPanel,
    Quit,
}
