//! Test-only authorization. WGC can target exactly one of the registered
//! full-screen synthetic client windows. CreateForMonitor is compiled out.
use crate::{Error, Result};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
};
use windows::Win32::{
    Foundation::{E_ACCESSDENIED, HANDLE, HWND, RECT, WAIT_TIMEOUT},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    UI::WindowsAndMessaging::*,
};
struct Fixture {
    pid: u32,
    owner: OwnedHandle,
    windows: Vec<(isize, u32)>,
}
static FIXTURE: OnceLock<Fixture> = OnceLock::new();
pub(super) fn owner() -> Option<u32> {
    FIXTURE.get().map(|f| f.pid)
}
pub(crate) fn approved(bounds: lexift_capture::Rect) -> bool {
    window(RECT {
        left: bounds.left,
        top: bounds.top,
        right: bounds.right,
        bottom: bounds.bottom,
    })
    .is_ok()
}

pub fn restrict_recording_for_test(pid: u32, windows: &[isize]) -> Result<()> {
    if pid == 0 || pid == std::process::id() || !(1..=64).contains(&windows.len()) {
        return Err(Error::PermissionDenied);
    }
    // SAFETY: Synchronization only; no target memory or user content.
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }
        .map_err(|_| Error::PermissionDenied)?;
    // SAFETY: OpenProcess returned ownership of this fresh handle.
    let owner = unsafe { OwnedHandle::from_raw_handle(process.0) };
    let mut approved = Vec::with_capacity(windows.len());
    for &raw in windows {
        let mut actual = 0;
        // SAFETY: Validate identity before retaining the controlled token.
        let thread = unsafe { GetWindowThreadProcessId(HWND(raw as _), Some(&mut actual)) };
        if actual != pid || thread == 0 || approved.iter().any(|&(hwnd, _)| hwnd == raw) {
            return Err(Error::PermissionDenied);
        }
        approved.push((raw, thread));
    }
    FIXTURE
        .set(Fixture {
            pid,
            owner,
            windows: approved,
        })
        .map_err(|_| Error::Stale)
}

pub(super) fn window(display: RECT) -> windows::core::Result<HWND> {
    let denied = || windows::core::Error::from_hresult(E_ACCESSDENIED);
    let owner = FIXTURE.get().ok_or_else(denied)?;
    // SAFETY: A live process and exact HWND, PID, TID are checked first.
    // WGC receives only this opaque, fully sized window, never a monitor.
    unsafe {
        if WaitForSingleObject(HANDLE(owner.owner.as_raw_handle()), 0) != WAIT_TIMEOUT {
            return Err(denied());
        }
        for &(raw, tid) in &owner.windows {
            let hwnd = HWND(raw as _);
            let mut pid = 0;
            if GetWindowThreadProcessId(hwnd, Some(&mut pid)) != tid || pid != owner.pid {
                return Err(denied());
            }
            let mut area = RECT::default();
            GetWindowRect(hwnd, &mut area)?;
            if display != area {
                continue;
            }
            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client)?;
            let style = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
            let mut class = [0u16; 64];
            let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
            if GetAncestor(hwnd, GA_ROOT) != hwnd
                || !IsWindowVisible(hwnd).as_bool()
                || IsIconic(hwnd).as_bool()
                || GetForegroundWindow() == hwnd
                || style.contains(WS_EX_TOPMOST)
                || !style.contains(WS_EX_NOACTIVATE)
                || !class[..len]
                    .iter()
                    .copied()
                    .eq("LexiftNextRecorderFixture".encode_utf16())
                || style.0 & (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP).0 != 0
                || client.right != display.right - display.left
                || client.bottom != display.bottom - display.top
            {
                return Err(denied());
            }
            return Ok(hwnd);
        }
    }
    Err(denied())
}

/// Set only for an explicitly authorized fixture process. No ambient
/// environment variable can enable an input device or alter production.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Fault {
    None,
    AudioUnavailable,
    AudioDenied,
    AudioInitialization,
    AudioFormat,
    AudioStartTimeout,
    AudioNoSamples,
    AudioTail,
    DeviceChanged,
    DeviceDisconnected,
    ServiceStopped,
    AudioBacklog,
    SourceClosed,
    DisplayChanged,
    CaptureLost,
    Write,
    Finalize,
    Delay20,
    Delay50,
    Delay100,
}
static FAULT: AtomicU8 = AtomicU8::new(0);
pub fn inject_recording_fault_for_test(fault: Fault) -> Result<()> {
    if FIXTURE.get().is_none() {
        return Err(Error::PermissionDenied);
    }
    FAULT.store(fault as u8, Ordering::Release);
    Ok(())
}
pub(super) fn active(fault: Fault) -> bool {
    FAULT.load(Ordering::Acquire) == fault as u8
}

/// Only recognized synthetic-source profiles can opt in to diagnostics.
/// The marker is a fixed directory and is never interpreted as a DLL path.
fn diagnostic_folder(
    workspace: &std::path::Path,
    request: &crate::Prepare,
    leaf: &str,
) -> Option<std::path::PathBuf> {
    use std::{os::windows::fs::MetadataExt, path::Path};
    let profile = workspace.parent()?;
    let name = profile.file_name()?.to_str()?;
    if name.len() != 32
        || !name.as_bytes().iter().all(u8::is_ascii_hexdigit)
        || workspace != profile.join("Recording")
        || Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)?
            .join("target/m3/profiles")
            .join(name)
            != profile
    {
        return None;
    }
    let destination = profile.join(leaf);
    if !destination.ancestors().take(5).all(|p| {
        p.symlink_metadata()
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
    }) || !approved(request.monitor_bounds)
    {
        return None;
    }
    Some(destination)
}

pub(super) fn device_timeout(workspace: &std::path::Path, request: &crate::Prepare) -> bool {
    request.identity.session == 1
        && diagnostic_folder(workspace, request, "record-device-timeout").is_some()
}

pub(super) fn missing_media(workspace: &std::path::Path, request: &crate::Prepare) -> bool {
    request.identity.session == 1
        && diagnostic_folder(workspace, request, "record-missing-media").is_some()
}

/// Bounded, test-only observations of one start. No additional encoder
/// queries or clock conversion from a media timestamp.
#[derive(Default)]
pub(super) struct Opening {
    pub control: i64,
    pub writer: i64,
    pub permit: i64,
    pub grant: i64,
    pub first_frame: i64,
    pub submitted: i64,
}

impl Opening {
    fn valid(&self, encoded: i64) -> bool {
        let samples = [
            self.control,
            self.writer,
            self.permit,
            self.grant,
            self.first_frame,
            self.submitted,
            encoded,
        ];
        self.control > 0 && samples.is_sorted()
    }
}

/// Times are monotonic 100 ns QPC readings, not wall-clock times.
pub(super) fn timing(
    workspace: &std::path::Path,
    request: &crate::Prepare,
    first: Option<i64>,
    sealed: Option<i64>,
    opening: &Opening,
) {
    use std::{fs, io::Write};
    let (Some(first), Some(sealed)) = (first, sealed) else {
        return;
    };
    let session = request.identity.session;
    if !(1..=41).contains(&session) || first <= 0 || sealed <= first {
        return;
    }
    let Some(destination) = diagnostic_folder(workspace, request, "record-timing") else {
        return;
    };
    let path = destination.join(format!("session-{session}.txt"));
    if let Ok(mut file) = fs::File::create_new(path) {
        let pid = std::process::id();
        let fps = request.video.frame_rate.get();
        let high = u8::from(request.video.quality == crate::Quality::High);
        let _ = writeln!(file, "{pid} {session} {fps} {high} {first} {sealed}");
        if opening.valid(first)
            && let Ok(mut detail) =
                fs::File::create_new(destination.join(format!("opening-{session}.txt")))
        {
            let _ = writeln!(
                detail,
                "{pid} {session} {first} {sealed} {} {} {} {} {} {}",
                opening.control,
                opening.writer,
                opening.permit,
                opening.grant,
                opening.first_frame,
                opening.submitted,
            );
        }
    }
}

/// Last admitted NV12 slot for the guarded 640 x 360 color card only.
/// Store the fixture ID and timing, never source bytes or endpoint IDs.
pub(super) struct InkTail<'a> {
    pub slot: &'a [u8],
    pub frames: u64,
    pub pts: i64,
    pub fresh: i64,
    pub source: i64,
    pub sealed: i64,
    pub interrupted: Option<crate::Interruption>,
}

pub(super) fn ink_tail(workspace: &std::path::Path, request: &crate::Prepare, tail: InkTail<'_>) {
    use std::io::Write;
    let r = request.bounds;
    let area = request.monitor_bounds;
    if request.identity.session != 1
        || request.identity.operation != 1
        || r.width() != 640
        || r.height() != 360
        || r.left != area.left + 8
        || r.top != area.top + 4
    {
        return;
    }
    let Some(folder) = diagnostic_folder(workspace, request, "record-ink") else {
        return;
    };
    let Some(marker) = card_marker(tail.slot) else {
        return;
    };
    let file_name = match tail.interrupted {
        None => "timing.txt",
        Some(crate::Interruption::CaptureUnavailable)
            if {
                use std::os::windows::fs::MetadataExt;
                folder
                    .join("reject-ink-confirmation")
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file() && m.len() == 0 && m.file_attributes() & 0x400 == 0)
            } =>
        {
            "ink-interrupted.txt"
        }
        _ => return,
    };
    if let Ok(mut file) = std::fs::File::create_new(folder.join(file_name)) {
        let _ = writeln!(
            file,
            "{} {} {} {} {} {} {} {} {}",
            std::process::id(),
            request.identity.request,
            request.video.frame_rate.get(),
            tail.frames,
            tail.pts,
            tail.fresh,
            tail.source,
            tail.sealed,
            marker
        );
    }
}

fn card_marker(slot: &[u8]) -> Option<u32> {
    if slot.len() != 640 * 360 * 3 / 2 {
        return None;
    }
    let mut mark = 0;
    for i in 0..18 {
        let upper = slot[640 * 23 + 16 + i * 32];
        let lower = slot[640 * 214 + 106 + i * 24];
        match (upper, lower) {
            (16, 16) => {}
            (235, 235) => mark |= 1 << i,
            _ => return None,
        }
    }
    (mark < 262142).then_some(mark)
}

#[test]
fn both_markers_must_match_at_the_sealed_ink_tail() {
    let mut slot = vec![16; 640 * 360 * 3 / 2];
    assert_eq!(card_marker(&slot[..640]), None);
    assert_eq!(card_marker(&slot), Some(0));
    slot[640 * 23 + 16 + 32] = 235;
    assert_eq!(card_marker(&slot), None);
    slot[640 * 214 + 106 + 24] = 235;
    assert_eq!(card_marker(&slot), Some(2));
    slot.fill(125);
    assert_eq!(card_marker(&slot), None);
    slot.fill(235);
    assert_eq!(card_marker(&slot), None);
}

/// The editor-host fixture exercises three stages in one recording. The
/// standalone probe owns its own faults and never opts into this sequence.
pub(super) struct AudioProof {
    next: u8,
    armed: Fault,
}

impl AudioProof {
    pub(super) fn new(workspace: &std::path::Path, request: &crate::Prepare) -> Option<Self> {
        (request.identity.session == 1
            && diagnostic_folder(workspace, request, "record-audio-proof").is_some())
        .then_some(Self {
            next: 0,
            armed: Fault::None,
        })
    }
    pub(super) fn action(&mut self, control: crate::Control) -> Result<()> {
        use crate::{AudioMode, Control};
        let (next, fault) = match (self.next, control) {
            (0, Control::ConfigureAudio(AudioMode::Microphone)) => (1, Fault::AudioDenied),
            (1, Control::ConfigureAudio(AudioMode::Microphone)) => (2, Fault::None),
            (2, Control::Start) => (3, Fault::AudioNoSamples),
            (3, Control::ConfigureAudio(AudioMode::Mixed)) => (4, Fault::None),
            (4, Control::Finish) => (5, Fault::AudioTail),
            _ => return Ok(()),
        };
        FAULT
            .compare_exchange(
                self.armed as u8,
                fault as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_err(|_| Error::Stale)?;
        self.next = next;
        self.armed = fault;
        Ok(())
    }
}
impl Drop for AudioProof {
    fn drop(&mut self) {
        let _ = FAULT.compare_exchange(
            self.armed as u8,
            Fault::None as u8,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
}
