use crate::deploy::{Failure, Result};
use std::{
    ffi::{OsStr, OsString},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows::{
    Win32::{
        System::Com::*,
        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{Interface, PCWSTR, w},
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, SetLastError},
    System::{Com::CoTaskMemFree, Threading::CreateMutexW},
    UI::Shell::{FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, SHGetKnownFolderPath},
};

pub(super) fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}

pub(super) fn exclusive() -> Result<OwnedHandle> {
    // SAFETY: Same lifetime mutex as the real application. No other process
    // is terminated, suspended, activated or sent any messages by setup.
    let (raw, error) = unsafe {
        SetLastError(0);
        let raw = CreateMutexW(
            null(),
            0,
            windows_sys::core::w!("Local\\LexiftNext.Desktop"),
        );
        (raw, GetLastError())
    };
    if raw.is_null() {
        return Err(Failure::Busy);
    }
    // SAFETY: A non-null mutex belongs to this function until returned.
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    if error == ERROR_ALREADY_EXISTS {
        Err(Failure::Busy)
    } else {
        Ok(handle)
    }
}

fn known(id: &windows_sys::core::GUID) -> Result<PathBuf> {
    let mut ptr = null_mut();
    // SAFETY: The shell returns a terminated, COM-allocated string.
    unsafe {
        let status = SHGetKnownFolderPath(id, 0, null_mut(), &mut ptr);
        let result = if status < 0 || ptr.is_null() {
            Err(Failure::Location)
        } else {
            let mut n = 0;
            while *ptr.add(n) != 0 {
                n += 1;
            }
            Ok(PathBuf::from(OsString::from_wide(
                std::slice::from_raw_parts(ptr, n),
            )))
        };
        CoTaskMemFree(ptr.cast());
        result
    }
}

pub(super) struct Folders {
    pub local: PathBuf,
    pub menu: PathBuf,
    pub desktop: PathBuf,
}

impl Folders {
    pub fn current() -> Result<Self> {
        Ok(Self {
            local: known(&FOLDERID_LocalAppData)?,
            menu: known(&FOLDERID_Programs)?.join("Lexift Next.lnk"),
            desktop: known(&FOLDERID_Desktop)?.join("Lexift Next.lnk"),
        })
    }
}

pub(super) struct Apartment;
impl Apartment {
    pub fn enter() -> Result<Self> {
        // SAFETY: Only the install helper's main thread participates.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(|_| Failure::Link)?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: This balances the successful call in enter.
        unsafe {
            CoUninitialize();
        }
    }
}

pub(super) fn link(target: &Path, destination: &Path) -> Result<()> {
    let dir = wide(target.parent().ok_or(Failure::Location)?);
    let target = wide(target);
    let destination = wide(destination);
    let fail = |_| Failure::Link;
    // SAFETY: Shell link stays in its creating apartment. All PCWSTRs are
    // terminated and live through Save. The staged destination is new.
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(fail)?;
        link.SetPath(PCWSTR(target.as_ptr())).map_err(fail)?;
        link.SetDescription(w!("Lexift Next")).map_err(fail)?;
        link.SetWorkingDirectory(PCWSTR(dir.as_ptr()))
            .map_err(fail)?;
        link.SetIconLocation(PCWSTR(target.as_ptr()), 0)
            .map_err(fail)?;
        let persist: IPersistFile = link.cast().map_err(fail)?;
        persist
            .Save(PCWSTR(destination.as_ptr()), true)
            .map_err(fail)
    }
}
