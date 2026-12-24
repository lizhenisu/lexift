//! Admission checks for short-lived Windows workers. The host creates both
//! pipe pairs and launches its own executable. No path or PID is logged.
#![cfg(windows)]

use std::{
    env,
    ffi::{OsString, c_void},
    fs, io,
    os::windows::{
        ffi::OsStringExt,
        io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    },
    process::{self, Child},
};
use windows_sys::{
    Win32::{
        Foundation::{HANDLE, INVALID_HANDLE_VALUE, NTSTATUS},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId},
            Threading::{
                GetCurrentProcess, GetProcessId, OpenProcess, PROCESS_BASIC_INFORMATION,
                PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
    },
    core::{s, w},
};

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

// Microsoft's PROCESS_BASIC_INFORMATION layout may change. Resolve the
// optional API from the loaded system module and require an exact response.
// https://learn.microsoft.com/windows/win32/api/winternl/nf-winternl-ntqueryinformationprocess
fn own_ids() -> Option<(usize, usize)> {
    type Query = unsafe extern "system" fn(HANDLE, i32, *mut c_void, u32, *mut u32) -> NTSTATUS;
    const PROCESS_BASIC_INFORMATION_CLASS: i32 = 0;
    let mut info = PROCESS_BASIC_INFORMATION::default();
    let capacity = size_of_val(&info) as u32;
    let mut length = 0;
    // SAFETY: ntdll is loaded for the process lifetime. The signature matches
    // NtQueryInformationProcess. Query only this process's pseudo handle.
    // The aligned buffer is writable, and no returned pointers are followed.
    let status = unsafe {
        let module = GetModuleHandleW(w!("ntdll.dll"));
        if module.is_null() {
            return None;
        }
        let address = GetProcAddress(module, s!("NtQueryInformationProcess"))?;
        let query: Query = std::mem::transmute(address);
        query(
            GetCurrentProcess(),
            PROCESS_BASIC_INFORMATION_CLASS,
            (&raw mut info).cast(),
            capacity,
            &mut length,
        )
    };
    (status == 0 && length == capacity)
        .then_some((info.UniqueProcessId, info.InheritedFromUniqueProcessId))
}

fn snapshot_ids() -> io::Result<(usize, usize)> {
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: The snapshot is owned once. Only the current process's IDs
    // leave the loop. The caller supplies a correctly sized entry.
    unsafe {
        let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if raw == INVALID_HANDLE_VALUE || raw.is_null() {
            return Err(denied());
        }
        let list = OwnedHandle::from_raw_handle(raw);
        let mut more = Process32FirstW(list.as_raw_handle(), &mut entry);
        while more != 0 {
            if entry.th32ProcessID == process::id() {
                return Ok((
                    entry.th32ProcessID as usize,
                    entry.th32ParentProcessID as usize,
                ));
            }
            more = Process32NextW(list.as_raw_handle(), &mut entry);
        }
    }
    Err(denied())
}

fn parent_id(
    ids: Option<(usize, usize)>,
    fallback: impl FnOnce() -> io::Result<(usize, usize)>,
) -> io::Result<u32> {
    let (child, parent) = match ids {
        Some(pair) => pair,
        None => fallback()?,
    };
    if child != process::id() as usize || parent == 0 || parent == child {
        return Err(denied());
    }
    u32::try_from(parent).map_err(|_| denied())
}

fn check_pipe(pipe: BorrowedHandle<'_>, parent: u32) -> io::Result<()> {
    let (mut server, mut client) = (0, 0);
    // SAFETY: Borrow the standard handle only for the duration of the calls.
    // Windows rejects non-pipe handles and invalid endpoints.
    if unsafe {
        GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut server) == 0
            || GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut client) == 0
    } || server != parent
        || client != parent
    {
        return Err(denied());
    }
    Ok(())
}

fn same_image(process: BorrowedHandle<'_>, expected: u32) -> io::Result<()> {
    let mut path = vec![0u16; 32768];
    let mut length = path.len() as u32;
    // SAFETY: Query only the identified process's ID and image name. The
    // buffer holds length UTF-16 units and the handle stays open throughout.
    if expected == 0
        || unsafe {
            GetProcessId(process.as_raw_handle()) != expected
                || QueryFullProcessImageNameW(
                    process.as_raw_handle(),
                    0,
                    path.as_mut_ptr(),
                    &mut length,
                ) == 0
        }
        || length == 0
        || length as usize >= path.len()
    {
        return Err(denied());
    }
    let name = OsString::from_wide(&path[..length as usize]);
    let current = env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|_| denied())?;
    if fs::canonicalize(name).map_err(|_| denied())? != current {
        return Err(denied());
    }
    Ok(())
}

/// Call before reading any configuration. The ID is also used to validate
/// the owner of requests which refer to a host window.
pub fn verified_parent() -> io::Result<u32> {
    let parent = parent_id(own_ids(), snapshot_ids)?;
    check_pipe(io::stdin().as_handle(), parent)?;
    check_pipe(io::stdout().as_handle(), parent)?;
    // SAFETY: No access to memory, documents or command line is needed.
    // OpenProcess returns either null or a new owned handle.
    let handle = unsafe {
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, parent);
        if raw.is_null() {
            return Err(denied());
        }
        OwnedHandle::from_raw_handle(raw)
    };
    same_image(handle.as_handle(), parent)?;
    Ok(parent)
}

/// Check the child through the original launch handle before passing
/// configuration or duplicating resources into the worker.
pub fn verify_child(child: &Child) -> io::Result<()> {
    same_image(child.as_handle(), child.id())
}

#[cfg(test)]
mod tests;
