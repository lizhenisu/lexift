//! Limit cleanup to a previously pinned, non-linked directory or ordinary file.
use super::{Failure, Result, open, pin};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FileDispositionInfo, GetFileInformationByHandle, SetFileInformationByHandle,
};

pub(super) fn info(file: &File) -> Result<BY_HANDLE_FILE_INFORMATION> {
    let mut value = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: live file and full writable output buffer.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut value) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(value)
}

pub(super) fn same(
    before: &BY_HANDLE_FILE_INFORMATION,
    after: &BY_HANDLE_FILE_INFORMATION,
) -> bool {
    before.dwVolumeSerialNumber == after.dwVolumeSerialNumber
        && before.nFileIndexHigh == after.nFileIndexHigh
        && before.nFileIndexLow == after.nFileIndexLow
        && before.ftCreationTime.dwHighDateTime == after.ftCreationTime.dwHighDateTime
        && before.ftCreationTime.dwLowDateTime == after.ftCreationTime.dwLowDateTime
}

pub(super) fn dispose(file: &File) -> Result<()> {
    let delete = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: The caller acquired DELETE on the verified file or empty
    // directory. Windows rejects non-empty directories. No traversal.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&raw const delete).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

/// Validate the header and calculate the revision using the same handle. In
/// particular, nobody can replace an encrypted archive between the two reads.
pub(crate) fn inspected(
    path: &Path,
    limit: u64,
    check: impl FnOnce(&[u8], u64) -> bool,
) -> Result<String> {
    let mut input = open(path)?;
    let size = input.metadata()?.len();
    if info(&input)?.nNumberOfLinks != 1 {
        return Err(Failure::Foreign);
    }
    let mut prefix = Vec::new();
    (&mut input).take(limit).read_to_end(&mut prefix)?;
    if !check(&prefix, size) {
        return Err(Failure::Data);
    }
    let mut hash = Sha256::new();
    hash.update(&prefix);
    io::copy(&mut input, &mut hash)?;
    Ok(format!("{:X}", hash.finalize()))
}

pub(crate) struct Directory {
    path: PathBuf,
    pins: Vec<File>,
}
impl Directory {
    pub(crate) fn claim(path: &Path) -> Result<Self> {
        let pins = pin(path)?;
        if pins.is_empty() {
            return Err(Failure::Location);
        }
        Ok(Self {
            path: path.to_owned(),
            pins,
        })
    }

    pub(crate) fn remove_if_empty(mut self) -> Result<()> {
        let before = info(&self.pins[0])?;
        // Retain every parent until the identity check and disposition finish.
        drop(self.pins.remove(0));
        let leaf = OpenOptions::new()
            .access_mode(DELETE | FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(&self.path)?;
        let after = info(&leaf)?;
        if after.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY)
            != FILE_ATTRIBUTE_DIRECTORY
            || !same(&before, &after)
        {
            return Err(Failure::Foreign);
        }
        dispose(&leaf)
    }
}
