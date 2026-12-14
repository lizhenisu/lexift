//! Window capabilities shared by Lexift Next desktop features.
//!
//! The presentation backend owns window creation, drawing and destruction.
//! A platform borrow exists only while its owner is available on the UI thread.

pub mod clipboard;
mod credentials;
pub mod export;
mod geometry;
mod links;
#[cfg(not(windows))]
#[path = "unsupported.rs"]
mod native;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod native;
pub mod selection;
mod shell;

pub use credentials::{CredentialError, CredentialStore, Secret, ServiceKey};
pub use geometry::{Monitor, Rect};
pub use links::ProjectLink;
pub use native::{
    Foreground, Instance, NativeShell, NativeWindow, PendingHotkey, Shortcut, Startup,
    data_directory, enable_per_monitor_dpi, release_idle_pages, retire_accessibility,
};
#[cfg(windows)]
pub use native::{ProviderBatch, provider_retirements};
pub use shell::{Invocation, ShellEvent, ShellStatus, TrayIcon, TrayLabels};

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
}
