//! Feature-specific hotkeys use their own bounded event stream. They never
//! replace the launcher's binding or participate in Explorer's menu loop.
use crate::Invocation;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum FeatureKey {
    Translate,
    Ocr,
    Capture,
    CustomCapture,
    Annotate,
    Pin,
    Record,
    RecordPause,
    RecordStop,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FeatureHotkeyEvent {
    pub key: FeatureKey,
    pub invocation: Invocation,
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{FeatureHotkeys, PendingFeatureHotkey};

#[cfg(not(windows))]
mod unavailable {
    use super::{FeatureHotkeyEvent, FeatureKey};
    use crate::Shortcut;
    use std::{convert::Infallible, io};

    #[derive(Clone)]
    pub struct FeatureHotkeys(Infallible);
    pub struct PendingFeatureHotkey(Infallible);

    impl FeatureHotkeys {
        pub fn start() -> io::Result<Self> {
            Err(io::ErrorKind::Unsupported.into())
        }
        pub fn active(&self, _: FeatureKey) -> Option<Shortcut> {
            match self.0 {}
        }
        pub fn events(&self) -> async_channel::Receiver<FeatureHotkeyEvent> {
            match self.0 {}
        }
        pub async fn bind(&self, _: FeatureKey, _: Shortcut) -> io::Result<()> {
            match self.0 {}
        }
        pub async fn unbind(&self, _: FeatureKey) -> io::Result<()> {
            match self.0 {}
        }
        pub async fn begin_rebind(
            &self,
            _: FeatureKey,
            _: Option<Shortcut>,
        ) -> io::Result<PendingFeatureHotkey> {
            match self.0 {}
        }
        pub fn shutdown(&self) {
            match self.0 {}
        }
    }
    impl PendingFeatureHotkey {
        pub async fn commit(self) -> io::Result<()> {
            match self.0 {}
        }
        pub async fn rollback(self) -> io::Result<()> {
            match self.0 {}
        }
    }
}
#[cfg(not(windows))]
pub use unavailable::{FeatureHotkeys, PendingFeatureHotkey};
