//! A per-request native save dialog. Only the owner, localization flags and
//! selected path and approved file identity cross the private channel.
//! All encoding stays with the host.
use crate::{Destination, Error, Result};
use lexift_capture::WindowToken;
use std::sync::atomic::AtomicBool;

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub use native::SaveDialog;
#[cfg(all(windows, feature = "native-tests"))]
pub use native::restrict_dialog_for_test;

pub fn serve_dialog() -> std::io::Result<()> {
    #[cfg(windows)]
    return native::serve();
    #[cfg(not(windows))]
    Err(std::io::ErrorKind::Unsupported.into())
}
#[cfg(not(windows))]
pub struct SaveDialog(std::convert::Infallible);
#[cfg(not(windows))]
impl SaveDialog {
    pub fn new(_: WindowToken, _: bool, _: bool) -> Result<Self> {
        Err(Error::Unsupported)
    }
    pub fn choose(self, _: &AtomicBool) -> Result<Option<Destination>> {
        match self.0 {}
    }
}
#[cfg(all(not(windows), feature = "native-tests"))]
pub fn restrict_dialog_for_test(_: &str) -> Result<()> {
    Err(Error::Unsupported)
}
