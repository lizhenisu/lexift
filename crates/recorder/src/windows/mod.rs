//! A request-scoped recording backend. No native object or path crosses
//! back to the UI before successful finalization.
mod activation;
mod arrival;
mod audio;
#[cfg(not(feature = "native-tests"))]
mod audio_capture;
#[cfg(any(test, not(feature = "native-tests")))]
mod audio_convert;
#[cfg(not(feature = "native-tests"))]
mod audio_source;
#[cfg(feature = "native-tests")]
#[path = "synthetic.rs"]
mod audio_source;
mod bridge;
mod capture;
mod diagnostics;
#[cfg(feature = "native-tests")]
pub(crate) mod guarded;
mod job;
mod runtime;

use crate::{
    Control, Error, Identity, Interruption, Listener, Metrics, Notice, Prepare, Progress, Result,
    pixels::nv12,
    service::{Gate, Message},
};
use bridge::Capture;
pub(crate) use bridge::serve;
use capture::qpc_100ns;
pub(crate) use job::run;
use lexift_media::{
    clock::Clock,
    codec::{Runtime, Writer},
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, RecvTimeoutError, SyncSender},
    },
    time::{Duration, Instant},
};

struct Apartment;
impl Apartment {
    fn new() -> windows::core::Result<Self> {
        use windows::Win32::System::WinRT::*;
        // SAFETY: All WGC and audio interfaces remain on their owning MTA.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Balance the successful RoInitialize after all clients drop.
        unsafe { windows::Win32::System::WinRT::RoUninitialize() }
    }
}

fn exclusions(request: &Prepare) -> Result<()> {
    use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
    for token in &request.excluded_windows {
        let hwnd = HWND(token.0 as _);
        let mut pid = 0;
        let mut actual = 0;
        // SAFETY: Verify only this process's supplied top-level decorations.
        unsafe {
            if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0
                || pid != std::process::id()
                || GetAncestor(hwnd, GA_ROOT) != hwnd
                || GetWindowDisplayAffinity(hwnd, &mut actual).is_err()
                || actual != WDA_EXCLUDEFROMCAPTURE.0
            {
                return Err(Error::PermissionDenied);
            }
        }
    }
    Ok(())
}

fn err(e: windows::core::Error) -> Error {
    if e.code() == windows::Win32::Foundation::E_ACCESSDENIED {
        Error::PermissionDenied
    } else {
        Error::SourceLost
    }
}
