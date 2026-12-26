//! Physical recording sessions backed by Windows.Graphics.Capture.
mod layer;
pub use layer::{FrameLayer, Output as LayerOutput, Sample as LayerSample};
mod protocol;
pub mod session;
pub use protocol::{Control, Listener, Metrics, Notice, Prepare, Progress};
#[cfg(windows)]
mod pixels;
#[cfg(windows)]
mod service;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use service::{Recorder, StartPresentation};
#[cfg(all(windows, feature = "native-tests"))]
pub use windows::device_probe::DeviceTicket;
#[cfg(all(windows, feature = "native-tests"))]
pub use windows::guarded::{Fault, inject_recording_fault_for_test, restrict_recording_for_test};
#[cfg(all(windows, feature = "prepare-profile"))]
pub use windows::preparation::{PreparationTicket, PreparationTiming, PreparationWait};
#[cfg(not(windows))]
mod unsupported;
pub use lexift_media::{
    ArtifactId, AudioFailure, AudioFault, AudioMode, Devices, Error, FrameRate, Identity,
    Interruption, Quality, Result, Video,
};
pub use session::{
    Action, Command, Event, FinishReason, Phase, State, capture_bytes, recording_bounds as region,
};
#[cfg(not(windows))]
pub use unsupported::*;

/// Dispatch only for the private --recording-source-worker entry point.
/// No authorization is accepted from the command line or environment.
pub fn serve_worker() -> std::io::Result<()> {
    #[cfg(windows)]
    return windows::serve();
    #[cfg(not(windows))]
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Test-only proof that the designated display has a live, passive recorder
/// fixture. No screen pixels, window text or foreign processes are queried.
#[cfg(all(windows, feature = "native-tests"))]
pub fn recording_fixture_for_test(bounds: lexift_capture::Rect) -> bool {
    windows::guarded::approved(bounds)
}
