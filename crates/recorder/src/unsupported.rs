use crate::{Control, Error, Identity, Listener, Prepare, Result};
use std::path::PathBuf;

pub struct Recorder(std::convert::Infallible);
pub struct StartPresentation(std::convert::Infallible);
impl StartPresentation {
    pub fn presented(self) -> Result<()> {
        match self.0 {}
    }
}
impl Recorder {
    pub fn new(_: PathBuf) -> Result<Self> {
        Err(Error::Unsupported)
    }
    pub fn prepare(&self, _: Prepare, _: Listener) -> Result<()> {
        match self.0 {}
    }
    pub fn prepare_with_layer(
        &self,
        _: Prepare,
        _: Listener,
        _: Box<dyn crate::FrameLayer>,
    ) -> Result<()> {
        match self.0 {}
    }
    pub async fn update_exclusions<E: From<Error>>(
        &self,
        _: Identity,
        _: impl Future<Output = std::result::Result<(), E>>,
    ) -> std::result::Result<(), E> {
        match self.0 {}
    }
    pub fn refresh_layer(&self, _: Identity) {}
    pub fn start_pending_presentation(&self, _: Identity) -> Result<StartPresentation> {
        match self.0 {}
    }
    pub fn control(&self, _: Identity, _: Control) -> Result<()> {
        match self.0 {}
    }
    pub fn release(&self, _: Identity) -> Result<()> {
        match self.0 {}
    }
    pub fn shutdown(&self, _: Box<dyn FnOnce() + Send>) -> Result<()> {
        match self.0 {}
    }
}
#[cfg(feature = "native-tests")]
pub fn restrict_recording_for_test(_: u32, _: &[isize]) -> Result<()> {
    Err(Error::Unsupported)
}
