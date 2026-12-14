//! Window capabilities shared by Lexift Next desktop features.
//!
//! The presentation backend owns window creation, drawing and destruction.
//! A platform borrow exists only while its owner is available on the UI thread.

mod geometry;
#[cfg(not(windows))]
#[path = "unsupported.rs"]
mod native;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod native;

pub use geometry::{Monitor, Rect};
pub use native::{Foreground, NativeWindow, enable_per_monitor_dpi};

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
