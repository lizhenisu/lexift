use std::{
    ffi::OsString,
    io::{Error, Result},
    os::windows::{
        ffi::OsStringExt,
        io::{FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
    ptr::{null, null_mut},
};

use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, SetLastError},
    System::{Com::CoTaskMemFree, Threading::CreateMutexW},
    UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath},
};

/// Hold this lease for the lifetime of the process, including shell teardown.
/// Object existence, rather than thread ownership, provides single instancing.
pub struct Instance {
    _mutex: OwnedHandle,
}

impl Instance {
    pub fn acquire() -> Result<Option<Self>> {
        Self::open(r"Local\LexiftNext.Desktop")
    }

    #[cfg(any(test, feature = "native-tests"))]
    pub fn for_test(name: &str) -> Result<Option<Self>> {
        if name.is_empty()
            || name.len() > 64
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid test instance name",
            ));
        }
        Self::open(&format!(r"Local\LexiftNext.Test.{name}"))
    }

    fn open(name: &str) -> Result<Option<Self>> {
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        // SAFETY: Neither the null security attributes nor the terminated
        // local name outlive the call. Capture last error before wrapping.
        let (handle, error) = unsafe {
            SetLastError(0);
            let handle = CreateMutexW(null(), 0, wide.as_ptr());
            (handle, GetLastError())
        };
        if handle.is_null() {
            return Err(Error::from_raw_os_error(error as i32));
        }
        // SAFETY: CreateMutexW returns one owned handle even for existing objects.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        Ok((error != ERROR_ALREADY_EXISTS).then_some(Self { _mutex: handle }))
    }
}

/// Resolve the current user's local application folder without creating it.
pub fn data_directory() -> Result<PathBuf> {
    let mut folder = null_mut();
    // SAFETY: Shell allocates a NUL-terminated UTF-16 path on success. The
    // returned buffer must be freed even when SHGetKnownFolderPath fails.
    unsafe {
        let hr = SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, null_mut(), &mut folder);
        let path = if hr < 0 || folder.is_null() {
            Err(Error::other(format!("LocalAppData unavailable ({hr:#x})")))
        } else {
            let mut len = 0;
            while *folder.add(len) != 0 {
                len += 1;
            }
            Ok(
                PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(folder, len)))
                    .join("LexiftNext"),
            )
        };
        CoTaskMemFree(folder.cast());
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutex_lease_is_released_and_test_namespace_is_bounded() -> Result<()> {
        let name = format!("identity-{}", std::process::id());
        let guard = Instance::for_test(&name)?.expect("first test lease");
        assert!(Instance::for_test(&name)?.is_none());
        drop(guard);
        assert!(Instance::for_test(&name)?.is_some());
        for invalid in ["", "a/b", r"a\b", "x\0y", &"x".repeat(65)] {
            assert!(Instance::for_test(invalid).is_err());
        }
        Ok(())
    }

    #[test]
    fn data_root_never_resolves_to_the_legacy_directory() -> Result<()> {
        let folder = data_directory()?;
        assert!(folder.is_absolute() && folder.ends_with("LexiftNext"));
        Ok(())
    }
}
