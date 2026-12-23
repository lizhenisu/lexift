//! The production source owns the subscription. Tests exercise the actual
//! event loop with private message-only windows and no system clipboard.
#[cfg(all(windows, any(test, not(feature = "native-tests"))))]
mod pump;
#[cfg(all(windows, any(test, not(feature = "native-tests"))))]
mod read;
#[cfg(all(windows, not(any(test, feature = "native-tests"))))]
mod windows;
#[cfg(all(windows, any(test, not(feature = "native-tests"))))]
pub(super) use pump::Watch;
#[cfg(all(windows, not(any(test, feature = "native-tests"))))]
pub(super) use windows::current_owner;
#[cfg(any(not(windows), test, feature = "native-tests"))]
pub(super) fn current_owner() -> Option<(u32, Option<u32>)> {
    None
}
#[cfg(any(not(windows), all(feature = "native-tests", not(test))))]
pub(super) struct Watch;
#[cfg(any(not(windows), all(feature = "native-tests", not(test))))]
impl Watch {
    pub fn start(_: std::sync::Arc<crate::gate::Gate>) -> crate::Result<Self> {
        Err(crate::Error::Unavailable)
    }
    pub fn retry(&self, _: lexift_history::EventOrder) -> crate::Result<()> {
        Err(crate::Error::Unavailable)
    }
    pub fn failed(&self) -> bool {
        true
    }
}
