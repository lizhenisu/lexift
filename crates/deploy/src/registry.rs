//! Transactional HKCU registration. No HKLM, HKCR or legacy keys are opened.
use crate::{
    deploy::{Failure, Result},
    shell::wide,
};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{CommitTransaction, CreateTransaction, RollbackTransaction},
    System::Registry::*,
};

pub(super) const PRODUCT: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LexiftNext";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const ENTRY: &str = "LexiftNext";

fn ok(code: u32) -> Result<()> {
    (code == ERROR_SUCCESS)
        .then_some(())
        .ok_or(Failure::Registry)
}

pub(super) struct Tx(OwnedHandle);
pub(super) struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: Every Key owns exactly one successfully opened handle.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

impl Tx {
    pub(super) fn new() -> Result<Self> {
        // SAFETY: Anonymous transaction with a finite timeout.
        let handle = unsafe { CreateTransaction(null_mut(), null_mut(), 0, 0, 0, 60_000, null()) };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            return Err(Failure::Registry);
        }
        // SAFETY: The above call transferred a unique CloseHandle handle.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
    }

    pub(super) fn open(&self, path: &str, create: bool) -> Result<Option<Key>> {
        let path = wide(path);
        let flags = KEY_QUERY_VALUE | KEY_SET_VALUE | KEY_WOW64_64KEY;
        let mut raw = null_mut();
        let tx = self.0.as_raw_handle();
        // SAFETY: Path is terminated. The handle and output pointer are live.
        let status = unsafe {
            if create {
                RegCreateKeyTransactedW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    0,
                    null(),
                    REG_OPTION_NON_VOLATILE,
                    flags,
                    null(),
                    &mut raw,
                    null_mut(),
                    tx,
                    null(),
                )
            } else {
                RegOpenKeyTransactedW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    0,
                    flags,
                    &mut raw,
                    tx,
                    null(),
                )
            }
        };
        if !create && matches!(status, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
            return Ok(None);
        }
        ok(status)?;
        Ok(Some(Key(raw)))
    }

    pub(super) fn delete(&self, path: &str) -> Result<()> {
        let path = wide(path);
        // SAFETY: No recursive delete. All callers first verify the identity.
        ok(unsafe {
            RegDeleteKeyTransactedW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                KEY_WOW64_64KEY,
                0,
                self.0.as_raw_handle(),
                null(),
            )
        })
    }

    pub(super) fn migrate_run(&self, previous: &str, next: Option<&str>) -> Result<()> {
        if next == Some(previous) {
            return Ok(());
        }
        let Some(run) = self.open(RUN, false)? else {
            return Ok(());
        };
        // Mismatched command, value type, oversized or malformed data never
        // authorizes an installer to take over somebody else's registration.
        if !run.matches(ENTRY, previous)? {
            return Ok(());
        }
        if let Some(replacement) = next {
            run.text(ENTRY, replacement)
        } else {
            // SAFETY: Only our named value in the transacted key.
            ok(unsafe { RegDeleteValueW(run.0, wide(ENTRY).as_ptr()) })
        }
    }

    pub(super) fn commit(self) -> Result<()> {
        // SAFETY: All transacted keys have been closed before committing.
        let handle = self.0.as_raw_handle();
        if unsafe { CommitTransaction(handle) } == 0 {
            // SAFETY: handle remains owned even if commit failed.
            unsafe {
                RollbackTransaction(handle);
            }
            Err(Failure::Registry)
        } else {
            Ok(())
        }
    }
}

impl Key {
    fn raw(&self, name: &str) -> Result<Option<Vec<u16>>> {
        let mut buf = [0u16; 1024];
        let mut size = size_of_val(&buf) as u32;
        let mut kind = 0;
        // SAFETY: Size in bytes, no second query. Surplus or malformed
        // values cannot claim a path or authorize a deletion.
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                wide(name).as_ptr(),
                null(),
                &mut kind,
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status == windows_sys::Win32::Foundation::ERROR_MORE_DATA {
            return Ok(Some(Vec::new()));
        }
        ok(status)?;
        if kind != REG_SZ || !size.is_multiple_of(2) || size == 0 {
            return Ok(Some(Vec::new()));
        }
        Ok(Some(buf[..size as usize / 2].to_vec()))
    }

    fn matches(&self, name: &str, expected: &str) -> Result<bool> {
        Ok(self.raw(name)? == Some(wide(expected)))
    }

    pub(super) fn required(&self, name: &str) -> Result<String> {
        let mut raw = self.raw(name)?.ok_or(Failure::Foreign)?;
        if raw.pop() != Some(0) || raw.contains(&0) {
            return Err(Failure::Foreign);
        }
        String::from_utf16(&raw).map_err(|_| Failure::Foreign)
    }

    pub(super) fn text(&self, name: &str, value: &str) -> Result<()> {
        let data = wide(value);
        // SAFETY: Names and values are terminated. Length includes the NUL.
        ok(unsafe {
            RegSetValueExW(
                self.0,
                wide(name).as_ptr(),
                0,
                REG_SZ,
                data.as_ptr().cast(),
                size_of_val(data.as_slice()) as u32,
            )
        })
    }

    pub(super) fn number(&self, name: &str, value: u32) -> Result<()> {
        // SAFETY: RegSetValueExW copies the four bytes synchronously.
        ok(unsafe {
            RegSetValueExW(
                self.0,
                wide(name).as_ptr(),
                0,
                REG_DWORD,
                value.to_le_bytes().as_ptr(),
                4,
            )
        })
    }
}
