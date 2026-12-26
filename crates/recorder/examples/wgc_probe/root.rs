use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, E_FAIL},
        System::WinRT::*,
        UI::HiDpi::*,
    },
    core::{Error, Result},
};

#[path = "../../src/windows/activation.rs"]
mod activation;
#[path = "../../src/windows/arrival.rs"]
mod arrival;
#[path = "../../src/windows/capture.rs"]
mod capture;
mod card;
mod data;
#[path = "../../src/windows/runtime.rs"]
mod runtime;
mod watch;

fn deny() -> Error {
    Error::from_hresult(E_ACCESSDENIED)
}
fn fail() -> Error {
    Error::from_hresult(E_FAIL)
}

struct Apartment;
impl Apartment {
    fn new() -> Result<Self> {
        // SAFETY: Single-purpose child process, prior to using WGC.
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Paired on this same thread after its interfaces retire.
        unsafe {
            RoUninitialize();
        }
    }
}

mod guarded {
    use super::*;
    use std::sync::OnceLock;
    use windows::Win32::Foundation::{HWND, RECT};
    static ONLY: OnceLock<isize> = OnceLock::new();
    pub(super) fn init(pid: u32, handle: isize) -> Result<()> {
        lexift_recorder::restrict_recording_for_test(pid, &[handle]).map_err(|_| deny())?;
        ONLY.set(handle).map_err(|_| deny())
    }
    pub(super) fn window(r: RECT) -> Result<HWND> {
        // The recorder checks lifetime, PID, TID, root window, class, size,
        // passive style, z order and foreground. There is only one candidate.
        if !lexift_recorder::recording_fixture_for_test(lexift_capture::Rect::new(
            r.left, r.top, r.right, r.bottom,
        )) {
            return Err(deny());
        }
        Ok(HWND(*ONLY.get().ok_or_else(deny)? as _))
    }
}
pub(super) fn run() -> Result<()> {
    if std::env::var("LEXIFT_RECORDING_FIXTURE").as_deref() != Ok("controlled") {
        return Err(deny());
    }
    // SAFETY: The dedicated process exits after the one test run.
    if unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
        .0
        .is_null()
    {
        return Err(deny());
    }
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [command] if command == "--cards" => card::run(),
        [stamp, mode, pid, _, hwnd]
            if stamp.len() == 24
                && mode == "Raw"
                && stamp
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'T' | b'.' | b'Z')) =>
        {
            watch::run(
                pid.parse().map_err(|_| deny())?,
                hwnd.parse().map_err(|_| deny())?,
            )
        }
        _ => Err(deny()),
    }
}
