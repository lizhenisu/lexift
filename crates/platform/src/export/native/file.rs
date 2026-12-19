use super::super::{Cancellation, Error, png_name, png_payload};
use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    mem::{offset_of, size_of},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, ERROR_LOCK_VIOLATION,
        ERROR_SHARING_VIOLATION, ERROR_USER_MAPPED_FILE, ERROR_WRITE_PROTECT,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES,
        FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileBasicInfo,
        FileRenameInfo, FileRenameInfoEx, GetFileInformationByHandle, GetFileInformationByHandleEx,
        SetFileInformationByHandle,
    },
};

fn classify(error: io::Error) -> Error {
    match error.raw_os_error().map(|n| n as u32) {
        Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION | ERROR_USER_MAPPED_FILE) => {
            Error::Locked
        }
        Some(ERROR_ALREADY_EXISTS | ERROR_FILE_EXISTS) => Error::Conflict,
        Some(ERROR_ACCESS_DENIED | ERROR_WRITE_PROTECT) => Error::Permission,
        _ => Error::Write,
    }
}

mod document;
pub use document::update_document;
mod staging;
#[cfg(test)]
mod tests;
pub use staging::{Commit, FileIdentity, Staging};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct Stamp {
    volume: u32,
    index: (u32, u32),
    size: (u32, u32),
    times: (i64, i64, i64),
}

fn stamp(file: &File) -> Result<Stamp, Error> {
    let mut identity = BY_HANDLE_FILE_INFORMATION::default();
    let mut basic = FILE_BASIC_INFO::default();
    // SAFETY: Both buffers are exactly the Win32 types required, and file
    // retains ownership of its native handle throughout the calls.
    unsafe {
        if GetFileInformationByHandle(file.as_raw_handle(), &mut identity) == 0
            || GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileBasicInfo,
                (&raw mut basic).cast(),
                size_of::<FILE_BASIC_INFO>() as u32,
            ) == 0
        {
            return Err(classify(io::Error::last_os_error()));
        }
    }
    if basic.FileAttributes
        & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_READONLY)
        != 0
    {
        return Err(Error::Permission);
    }
    Ok(Stamp {
        volume: identity.dwVolumeSerialNumber,
        index: (identity.nFileIndexHigh, identity.nFileIndexLow),
        size: (identity.nFileSizeHigh, identity.nFileSizeLow),
        times: (basic.CreationTime, basic.LastWriteTime, basic.ChangeTime),
    })
}

/// Called before Windows displays the overwrite prompt. No file contents
/// are read and the application does not hold a lock while the user decides.
pub(super) fn observe(path: &Path) -> Result<Stamp, Error> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(classify)?;
    stamp(&file)
}

pub(super) fn pin_directory(path: &Path) -> Result<File, Error> {
    let directory = OpenOptions::new()
        // Attribute-only handles do not participate in share checks.
        // Request actual directory access so denying FILE_SHARE_DELETE
        // keeps this parent in place until the operation retires.
        .access_mode(
            FILE_READ_ATTRIBUTES | windows_sys::Win32::Storage::FileSystem::FILE_LIST_DIRECTORY,
        )
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(classify)?;
    let info = directory.metadata().map_err(classify)?;
    if !info.is_dir() || info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(Error::Permission);
    }
    Ok(directory)
}

fn lock_destination(path: &Path) -> Result<File, Error> {
    OpenOptions::new()
        .access_mode(FILE_GENERIC_READ | DELETE)
        .share_mode(FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => Error::Conflict,
            _ => classify(error),
        })
}

/// SetFileInformationByHandle takes a UTF-16 name directly. Unlike Rust's
/// file APIs, it can enforce MAX_PATH without the machine-wide opt-in.
/// Normalize before prefixing: a verbatim path treats dot segments and
/// forward slashes literally. Do not resolve links or open the target.
fn rename_name(target: &Path) -> Result<Vec<u16>, Error> {
    use std::path::{Component, Prefix};
    let mut units: Vec<u16> = target.as_os_str().encode_wide().collect();
    if units.len() > 32767 || units.contains(&0) || !target.is_absolute() {
        return Err(Error::Permission);
    }
    if units.len() >= 260 {
        let absolute = std::path::absolute(target).map_err(classify)?;
        let Some(Component::Prefix(prefix)) = absolute.components().next() else {
            return Err(Error::Permission);
        };
        let wide = absolute.as_os_str().encode_wide();
        units = match prefix.kind() {
            Prefix::Disk(_) => r"\\?\".encode_utf16().chain(wide).collect(),
            Prefix::UNC(_, _) => r"\\?\UNC\".encode_utf16().chain(wide.skip(2)).collect(),
            Prefix::VerbatimDisk(_) | Prefix::VerbatimUNC(_, _) => wide.collect(),
            _ => return Err(Error::Permission),
        };
    }
    if units.len() > 32767 {
        return Err(Error::Permission);
    }
    Ok(units)
}

/// Rename the exact open file. Both the dialog and worker paths supply
/// their final owner/cancellation check immediately before publication.
fn rename(
    source: &File,
    target: &Path,
    approved: Option<Stamp>,
    commit: impl FnOnce() -> Result<(), Error>,
) -> Result<(), Error> {
    let units = rename_name(target)?;
    let size = size_of::<FILE_RENAME_INFO>() + units.len() * 2;
    let mut storage = vec![0_usize; size.div_ceil(size_of::<usize>())];
    let info = storage.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    let replace = approved.is_some();
    // SAFETY: usize storage has pointer alignment and room for the
    // variable UTF-16 tail. The buffer is zeroed, including the flags.
    unsafe {
        (*info).RootDirectory = std::ptr::null_mut();
        (*info).FileNameLength = (units.len() * 2) as u32;
        if replace {
            // REPLACE_IF_EXISTS | POSIX_SEMANTICS. Hold the guard
            // against writers until the atomic switch finishes.
            (*info).Anonymous.Flags = 1 | 2;
        }
        let start = info
            .cast::<u8>()
            .add(offset_of!(FILE_RENAME_INFO, FileName))
            .cast::<u16>();
        start.copy_from_nonoverlapping(units.as_ptr(), units.len());
    }
    if let Some(confirmed) = approved
        && observe(target).ok() != Some(confirmed)
    {
        return Err(Error::Conflict);
    }
    let class = if replace {
        FileRenameInfoEx
    } else {
        FileRenameInfo
    };
    commit()?;
    // SAFETY: source and the initialized buffer above both remain live.
    if unsafe {
        SetFileInformationByHandle(source.as_raw_handle(), class, info.cast(), size as u32)
    } == 0
    {
        return Err(classify(io::Error::last_os_error()));
    }
    Ok(())
}

pub(super) struct Target {
    path: PathBuf,
    _parent: File,
    approved: Option<Stamp>,
}

impl Target {
    pub(super) fn new(path: PathBuf, approved: Option<Stamp>) -> Result<Self, Error> {
        if !path.is_absolute() || !png_name(&path, false) {
            return Err(Error::InvalidExtension);
        }
        let directory = path.parent().ok_or(Error::Permission)?;
        let parent = pin_directory(directory)?;
        Ok(Self {
            path,
            _parent: parent,
            approved,
        })
    }

    fn lock_existing(&self) -> Result<Option<File>, Error> {
        let Some(confirmed) = self.approved else {
            return Ok(None);
        };
        let file = lock_destination(&self.path)?;
        if stamp(&file)? != confirmed {
            return Err(Error::Conflict);
        }
        Ok(Some(file))
    }

    pub(super) fn publish(
        self,
        bytes: &[u8],
        cancel: &Cancellation,
        alive: impl Fn() -> bool,
    ) -> Result<(), Error> {
        let check = || {
            if cancel.is_cancelled() {
                Err(Error::Cancelled)
            } else if !alive() {
                Err(Error::Stale)
            } else {
                Ok(())
            }
        };
        check()?;
        if !png_payload(bytes) {
            return Err(Error::InvalidData);
        }
        let directory = self.path.parent().ok_or(Error::Permission)?;
        let temp = tempfile::Builder::new()
            .prefix(".lexift-")
            .suffix(".tmp")
            .rand_bytes(16)
            .make_in(directory, |path| {
                OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .access_mode(FILE_GENERIC_WRITE | DELETE)
                    .share_mode(0)
                    .open(path)
            })
            .map_err(classify)?;
        let (mut file, mut cleanup) = temp.into_parts();
        let result = (|| {
            for chunk in bytes.chunks(256 * 1024) {
                check()?;
                file.write_all(chunk).map_err(classify)?;
            }
            file.sync_all().map_err(classify)?;
            check()?;
            let _guard = self.lock_existing()?;
            rename(&file, &self.path, self.approved, || {
                check()?;
                cancel.begin_commit()
            })?;
            cleanup.disable_cleanup(true);
            Ok(())
        })();
        // The temporary file has no sharing rights. Close its handle before
        // the TempPath removes it on a cancelled or failed publication.
        drop(file);
        drop(cleanup);
        result
    }
}
