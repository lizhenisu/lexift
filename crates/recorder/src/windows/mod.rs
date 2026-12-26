//! A request-scoped recording backend. No native object or path crosses
//! back to the UI before successful finalization.
mod activation;
#[cfg(feature = "adapter-profile")]
mod adapter;
mod arrival;
mod audio;
#[cfg(not(feature = "native-tests"))]
mod audio_capture;
#[cfg(any(test, not(feature = "native-tests")))]
mod audio_convert;
mod audio_failure;
#[cfg(not(feature = "native-tests"))]
mod audio_source;
#[cfg(feature = "native-tests")]
#[path = "synthetic.rs"]
mod audio_source;
mod bridge;
#[cfg(feature = "native-tests")]
pub(crate) use bridge::device_probe;
mod capture;
mod diagnostics;
#[cfg(feature = "native-tests")]
pub(crate) mod guarded;
mod job;
#[cfg(feature = "prepare-profile")]
pub(crate) mod preparation;

// Three missed 500 ms endpoint health windows. Also bounds stop acknowledgement.
const AUDIO_RESPONSE_LIMIT: std::time::Duration = std::time::Duration::from_millis(1_500);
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

/// Changes to layered-window styles can reset the capture affinity. An
/// in-flight check may therefore observe a transient failure. A persistent
/// failure is fatal. Neither path admits an uncertain frame, even if the
/// UI completes the entire change during a single native read.
fn protected_sample<T>(
    ticket: impl Fn() -> Result<Option<u64>>,
    verify: impl FnOnce() -> Result<()>,
    read: impl FnOnce(u64) -> windows::core::Result<Option<T>>,
) -> windows::core::Result<Option<T>> {
    let denied = |_| windows::core::Error::from_hresult(windows::Win32::Foundation::E_ACCESSDENIED);
    let Some(epoch) = ticket().map_err(denied)? else {
        return Ok(None);
    };
    let valid = verify();
    if ticket().map_err(denied)? != Some(epoch) {
        return Ok(None);
    }
    valid.map_err(denied)?;
    let sample = read(epoch)?;
    if ticket().map_err(denied)? != Some(epoch) {
        return Ok(None);
    }
    Ok(sample)
}

fn err(e: windows::core::Error) -> Error {
    if e.code() == windows::Win32::Foundation::E_ACCESSDENIED {
        Error::PermissionDenied
    } else {
        Error::SourceLost
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn validation_cannot_accept_frames_from_either_side_of_a_style_race() {
        let ticket = Cell::new(None);
        let read = || Ok(ticket.get());
        let rejected = || Err(Error::PermissionDenied);
        let unreachable =
            |_| -> windows::core::Result<Option<u32>> { panic!("unexpected frame read") };
        assert_eq!(
            protected_sample(read, || panic!("no WDA query during change"), unreachable).unwrap(),
            None
        );

        ticket.set(Some(1));
        assert!(protected_sample(read, rejected, unreachable).is_err());
        assert_eq!(
            protected_sample(
                read,
                || {
                    ticket.set(None);
                    rejected()
                },
                unreachable
            )
            .unwrap(),
            None
        );

        ticket.set(Some(2));
        let held = protected_sample(
            read,
            || Ok(()),
            |_| {
                ticket.set(Some(3));
                Ok(Some(127))
            },
        )
        .unwrap();
        assert_eq!(
            held, None,
            "a previously cached frame crossed a completed transition"
        );
        let accepted = protected_sample(
            read,
            || Ok(()),
            |epoch| {
                assert_eq!(epoch, 3);
                Ok(Some(128))
            },
        )
        .unwrap();
        assert_eq!(accepted, Some(128));
    }

    #[test]
    fn failed_revalidation_or_lost_generation_discards_an_inflight_frame() {
        let state = Cell::new(0);
        let ticket = || match state.get() {
            0 => Ok(Some(6)),
            1 => Err(Error::PermissionDenied),
            _ => Ok(None),
        };
        let result = protected_sample(
            ticket,
            || Ok(()),
            |_| {
                state.set(1);
                Ok(Some(44))
            },
        );
        assert!(result.is_err());
        state.set(0);
        let result = protected_sample(
            ticket,
            || Ok(()),
            |_| {
                state.set(2);
                Ok(Some(45))
            },
        )
        .unwrap();
        assert_eq!(result, None);
    }
}
