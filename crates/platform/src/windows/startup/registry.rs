//! Only the LexiftNext value is queried. The caller constructs the fixed
//! per-user path or a validated, isolated native-test path.

use std::{
    io::{Error, Result},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
};

use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
            INVALID_HANDLE_VALUE,
        },
        Storage::FileSystem::{CommitTransaction, CreateTransaction, RollbackTransaction},
        System::Registry::*,
    },
    core::{PCWSTR, w},
};

const VALUE: PCWSTR = w!("LexiftNext");

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Registration {
    Missing,
    Ours,
    Other,
}

pub(super) struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: Each successful registry open hands us exactly one HKEY.
        unsafe { RegCloseKey(self.0) };
    }
}

fn check(status: u32) -> Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(Error::from_raw_os_error(status as i32))
    }
}

impl Key {
    pub(super) fn read_only(path: &[u16]) -> Result<Option<Self>> {
        let mut raw = null_mut();
        // SAFETY: The terminated path is valid until the call returns.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut raw,
            )
        };
        Self::opened(status, raw)
    }

    fn opened(status: u32, raw: HKEY) -> Result<Option<Self>> {
        if matches!(status, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
            return Ok(None);
        }
        check(status)?;
        Ok(Some(Self(raw)))
    }

    pub(super) fn registration(&self, expected: &[u16]) -> Result<Registration> {
        // Bound allocation even for a malformed or maliciously large value.
        // One query obtains the data and the type without a size-query race.
        let mut data = [0u16; super::MAX_COMMAND + 1];
        let mut bytes = size_of_val(&data) as u32;
        let mut kind = 0;
        // SAFETY: The byte size matches the stack array. VALUE is terminated.
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                VALUE,
                null(),
                &mut kind,
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match status {
            ERROR_FILE_NOT_FOUND => return Ok(Registration::Missing),
            ERROR_MORE_DATA => return Ok(Registration::Other),
            other => check(other)?,
        }
        Ok(classify(kind, bytes as usize, &data, expected))
    }

    pub(super) fn write(&self, command: &[u16]) -> Result<()> {
        // SAFETY: The validated, terminated command includes its trailing NUL
        // in the byte count. RegSetValueExW copies the data synchronously.
        check(unsafe {
            RegSetValueExW(
                self.0,
                VALUE,
                0,
                REG_SZ,
                command.as_ptr().cast(),
                size_of_val(command) as u32,
            )
        })
    }

    pub(super) fn delete(&self) -> Result<()> {
        // SAFETY: The transaction owns this key. Only one literal value is removed.
        check(unsafe { RegDeleteValueW(self.0, VALUE) })
    }
}

// Require the exact UTF-16 bytes including the sole terminator. Never
// truncate at an embedded NUL or expand variables from another program.
fn classify(kind: REG_VALUE_TYPE, bytes: usize, data: &[u16], expected: &[u16]) -> Registration {
    if kind == REG_SZ
        && bytes == size_of_val(expected)
        && data.get(..expected.len()) == Some(expected)
    {
        Registration::Ours
    } else {
        Registration::Other
    }
}

pub(super) struct Transaction(OwnedHandle);

pub(super) fn transact(change: impl FnOnce(&Transaction) -> Result<()>) -> Result<()> {
    // SAFETY: Default transaction attributes, finite timeout, no out pointers.
    let handle = unsafe { CreateTransaction(null_mut(), null_mut(), 0, 0, 0, 5000, null()) };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return Err(Error::last_os_error());
    }
    // SAFETY: The successful KTM call transferred a unique CloseHandle handle.
    let tx = Transaction(unsafe { OwnedHandle::from_raw_handle(handle) });
    let result = change(&tx).and_then(|()| {
        // SAFETY: The closure released its registry keys. tx owns the live handle.
        super::super::check(unsafe { CommitTransaction(handle) })
    });
    if result.is_err() {
        // SAFETY: A failed commit may already have aborted the transaction.
        // Preserve the original error, and close our handle on every path.
        unsafe { RollbackTransaction(handle) };
    }
    result
}

impl Transaction {
    pub(super) fn open(&self, path: &[u16], create: bool) -> Result<Option<Key>> {
        let access = KEY_QUERY_VALUE | KEY_SET_VALUE;
        let mut raw = null_mut();
        let handle = self.0.as_raw_handle();
        // SAFETY: The transaction, terminated path and out pointer all stay
        // alive during the synchronous operation. Only enabling creates keys.
        let status = unsafe {
            if create {
                RegCreateKeyTransactedW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    0,
                    null(),
                    REG_OPTION_NON_VOLATILE,
                    access,
                    null(),
                    &mut raw,
                    null_mut(),
                    handle,
                    null(),
                )
            } else {
                RegOpenKeyTransactedW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    0,
                    access,
                    &mut raw,
                    handle,
                    null(),
                )
            }
        };
        if create {
            check(status)?;
        }
        Key::opened(status, raw)
    }

    #[cfg(feature = "native-tests")]
    pub(super) fn delete_empty(&self, path: &[u16]) -> Result<()> {
        let Some(key) = self.open(path, false)? else {
            return Ok(());
        };
        let mut children = 0;
        let mut values = 0;
        // SAFETY: Query counts only, no names or payloads. The output pointers
        // are writable for the duration of the call.
        check(unsafe {
            RegQueryInfoKeyW(
                key.0,
                null_mut(),
                null_mut(),
                null(),
                &mut children,
                null_mut(),
                null_mut(),
                &mut values,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        })?;
        drop(key);
        if children != 0 || values != 0 {
            return Err(std::io::ErrorKind::DirectoryNotEmpty.into());
        }
        // SAFETY: A validated, empty test key, within the same transaction
        // as the check above. This operation does not recurse.
        check(unsafe {
            RegDeleteKeyTransactedW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                0,
                self.0.as_raw_handle(),
                null(),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_or_wrongly_typed_values_are_foreign() {
        let expected = [65u16, 66, 0];
        for (kind, bytes, data) in [
            (REG_SZ, 5, expected),
            (REG_SZ, 8, expected),
            (REG_SZ, 6, [65, 0, 66]),
            (REG_SZ, 6, [65, 66, 67]),
            (REG_EXPAND_SZ, 6, expected),
            (REG_BINARY, 6, expected),
        ] {
            assert_eq!(classify(kind, bytes, &data, &expected), Registration::Other);
        }
    }
}
