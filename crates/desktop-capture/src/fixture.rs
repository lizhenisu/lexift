//! A single, explicitly named process for this disposable test replica.
//! This never grants screen access. The independent platform DC guard remains
//! mandatory and verifies complete, unobscured fixture coverage.
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::WAIT_TIMEOUT,
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

static TARGET: OnceLock<(u32, OwnedHandle)> = OnceLock::new();

pub fn restrict_capture_for_test(pid: u32) -> io::Result<()> {
    if pid == 0 || pid == std::process::id() {
        return super::denied();
    }
    // SAFETY: Synchronization only. Never request memory or write access.
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        return super::denied();
    }
    // SAFETY: Successful OpenProcess transfers a fresh owned handle.
    let guard = unsafe { OwnedHandle::from_raw_handle(handle) };
    TARGET
        .set((pid, guard))
        .map_err(|_| io::ErrorKind::AlreadyExists)?;
    process().map(|_| ())
}
pub(crate) fn process() -> io::Result<u32> {
    let Some((pid, held)) = TARGET.get() else {
        return super::denied();
    };
    // SAFETY: A terminated process cannot authorize its recycled identifier.
    if unsafe { WaitForSingleObject(held.as_raw_handle(), 0) } != WAIT_TIMEOUT {
        return super::denied();
    }
    Ok(*pid)
}
