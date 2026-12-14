//! Restrictions in native test builds only. One external process per fresh
//! test replica. Hold a synchronization-only handle to defeat PID recycling.
use std::{
    io::{self, ErrorKind, Result},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::WAIT_TIMEOUT,
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

struct Guard {
    marker: usize,
    pid: u32,
    process: OwnedHandle,
}
impl Guard {
    fn live(&self) -> bool {
        // SAFETY: The owned, non-inheritable process handle remains valid for
        // this native-test replica. Zero timeout never waits for a process.
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }
}

static FIXTURE: OnceLock<Guard> = OnceLock::new();

fn restrict(marker: usize, pid: u32) -> Result<()> {
    if pid == 0 || pid == std::process::id() {
        return Err(ErrorKind::InvalidInput.into());
    }
    // SAFETY: Synchronization access only, no data or modification rights.
    let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let guard = Guard {
        marker,
        pid,
        // SAFETY: Successful OpenProcess transfers a new handle to the guard.
        process: unsafe { OwnedHandle::from_raw_handle(raw) },
    };
    if !guard.live() {
        return Err(ErrorKind::NotFound.into());
    }
    FIXTURE
        .set(guard)
        .map_err(|_| ErrorKind::AlreadyExists.into())
}

/// Authorize the one synthetic EDIT process before starting the application.
/// The shared Desktop.cs injector uses a zero extra-info field.
pub fn restrict_selection_for_test(pid: u32) -> Result<()> {
    restrict(0, pid)
}

/// Like restrict_selection_for_test, but also require a nonzero marker on
/// injected mouse events. A second authorization is always refused.
pub fn restrict_pointer_for_test(marker: usize, pid: u32) -> Result<()> {
    if marker == 0 {
        return Err(ErrorKind::InvalidInput.into());
    }
    restrict(marker, pid)
}

pub(crate) fn authorized() -> bool {
    FIXTURE.get().is_some_and(Guard::live)
}

pub(crate) fn marker() -> Option<usize> {
    FIXTURE.get().map(|f| f.marker)
}

/// Ambient feature triggers and geometry requests always require explicit
/// authorization. Existing explicit M5/M6 fixtures may also opt into the guard.
pub(crate) fn permits(pid: u32, required: bool) -> bool {
    match FIXTURE.get() {
        Some(f) => f.pid == pid && f.live(),
        None => !required,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn implicit_access_closed_without_matching_fixture() {
        use super::*;
        assert!(!authorized());
        assert!(!permits(123, true));
        assert!(restrict_selection_for_test(0).is_err());
        assert!(restrict_selection_for_test(std::process::id()).is_err());
        assert!(restrict_pointer_for_test(0, 123).is_err());
    }

    #[test]
    fn authorization_expires_on_fixture_exit() {
        use super::*;
        use std::{
            io::Read,
            os::windows::process::CommandExt,
            process::{Command, Stdio},
        };
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        const ROLE: &str = "LEXIFT_TEST_GUARD_PROCESS";
        let child = |role: &str| {
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "native::fixture::tests::authorization_expires_on_fixture_exit",
                ])
                .env(ROLE, role)
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap()
        };
        match std::env::var(ROLE).as_deref() {
            Ok("source") => {
                // This synthetic process has no HWND or input hooks.
                let _ = std::io::stdin().read_exact(&mut [0u8; 1]);
            }
            Ok("verify") => {
                let mut source = child("source");
                let pid = source.id();
                restrict_selection_for_test(pid).unwrap();
                assert!(authorized() && permits(pid, true) && marker() == Some(0));
                assert!(!permits(std::process::id(), false));
                drop(source.stdin.take());
                assert!(source.wait().unwrap().success());
                assert!(!authorized() && !permits(pid, true) && !permits(pid, false));
            }
            _ => {
                // The process-wide test restriction must not escape to other tests.
                assert!(child("verify").wait().unwrap().success());
            }
        }
    }
}
