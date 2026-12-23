//! The native observer exists only for an explicitly enabled production
//! profile. Test binaries and isolated services have no USER32 read path.
#[cfg(all(windows, any(test, not(feature = "native-tests"))))]
mod read;
#[cfg(all(windows, not(any(test, feature = "native-tests"))))]
mod windows;
#[cfg(all(windows, not(any(test, feature = "native-tests"))))]
pub(super) use windows::{Watch, current_owner};
#[cfg(any(not(windows), test, feature = "native-tests"))]
pub(super) fn current_owner() -> Option<(u32, Option<u32>)> {
    None
}

#[cfg(any(not(windows), test, feature = "native-tests"))]
pub(super) struct Watch;
#[cfg(any(not(windows), test, feature = "native-tests"))]
impl Watch {
    pub fn start(_: std::sync::Arc<crate::gate::Gate>) -> crate::Result<Self> {
        Err(crate::Error::Unavailable)
    }
    pub fn retry(&self, _: lexift_history::EventOrder) -> crate::Result<()> {
        Err(crate::Error::Unavailable)
    }
}
