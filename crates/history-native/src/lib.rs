//! User-authorized background clipboard history with platform-encrypted storage.
mod gate;
mod service;
mod store;
#[cfg(all(test, windows))]
mod tests;
mod transfer;
mod watch;
pub use gate::TempScope;
pub use service::{Service, Update};
pub use store::archive_layout;
pub use transfer::{Action, Transfer};
#[cfg(all(windows, feature = "native-tests"))]
pub use transfer::{EditorProbe, ProbeResult};
/// Stable failures. Never include user paths, clipboard text or native details.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Unavailable,
    Busy,
    Invalid,
    Corrupt,
    Changed,
    Storage,
    ClearFailed,
    DeleteFailed,
    Monitoring,
    ReadFailed(lexift_history::EventOrder),
    TooLarge,
    UnsupportedTarget,
    Cancelled,
    Clipboard,
    Paste,
}
pub type Result<T> = std::result::Result<T, Error>;
