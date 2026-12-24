//! Window capabilities shared by Lexift Next desktop features.
//!
//! The presentation backend owns window creation, drawing and destruction.
//! A platform borrow exists only while its owner is available on the UI thread.

#[cfg(feature = "native-tests")]
pub mod allocation;
pub mod clipboard;
mod credentials;
pub mod export;
mod feature_keys;
pub mod freeze;
mod geometry;
mod links;
#[cfg(not(windows))]
#[path = "unsupported.rs"]
mod native;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod native;
pub mod paths;
pub mod selection;
mod shell;
mod speech;

pub use credentials::{CredentialError, CredentialStore, Secret, ServiceKey};
pub use feature_keys::{FeatureHotkeyEvent, FeatureHotkeys, FeatureKey, PendingFeatureHotkey};
pub use geometry::{Monitor, Rect};
pub use links::ProjectLink;
#[cfg(all(windows, feature = "native-tests"))]
pub use native::fixture::{restrict_pointer_for_test, restrict_selection_for_test};
pub use native::{
    DismissWatcher, Foreground, Instance, NativeShell, NativeWindow, PendingHotkey, Shortcut,
    SourceFocus, Startup, data_directory, enable_per_monitor_dpi, release_idle_pages,
    retire_accessibility,
};
#[cfg(windows)]
pub use native::{ProviderBatch, provider_retirements};
#[cfg(all(windows, feature = "native-tests"))]
pub use native::{diagnostic_memory, optimize_diagnostic_heap};
pub use native::{flush_compositor, pictures};
pub use shell::{Invocation, ShellEvent, ShellStatus, TrayIcon, TrayLabels, TrayMenuRequest};
pub use speech::{Speech, SpeechError, SpeechEvent, SpeechSide, SpeechState};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DismissReason {
    PointerOutside,
    ForegroundChanged,
}

/// A window's shell identity is independent of the content it renders.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum WindowRole {
    /// Ordinary app window, visible in the taskbar and task switcher.
    Settings,
    /// Keyboard-driven transient utility, outside the task switcher.
    Panel,
    /// A passive notification that must never take focus.
    Hint,
    /// A frameless drawing surface with switchable hit testing.
    Overlay,
    /// A passive floating result window, activated by a deliberate click.
    Translation,
    /// An interactive toolbar that leaves focus in the original application.
    SelectionToolbar,
    /// Mouse commands stay passive. Text fields and native dragging can
    /// explicitly request keyboard ownership.
    AnnotationToolbar,
    ImageEditor,
    ImagePin,
    PinMenu,
    TrayMenu,
    TextPin,
    PinManager,
    ClipboardHistory,
    RecordingPreview,
    VideoEditor,
}

impl WindowRole {
    /// Primary documents have a taskbar entry and an independent Alt+Tab identity.
    pub const fn taskbar(self) -> bool {
        matches!(
            self,
            Self::Settings | Self::ImageEditor | Self::RecordingPreview | Self::VideoEditor
        )
    }
    pub const fn passive(self) -> bool {
        matches!(
            self,
            Self::Hint
                | Self::SelectionToolbar
                | Self::AnnotationToolbar
                | Self::ImagePin
                | Self::ClipboardHistory
        )
    }
    pub const fn resizable_popup(self) -> bool {
        matches!(
            self,
            Self::Translation | Self::TextPin | Self::ClipboardHistory
        )
    }
}
