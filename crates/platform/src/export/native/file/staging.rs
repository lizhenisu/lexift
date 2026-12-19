//! A same-directory export can outlive its originating view. Hold the
//! original allocation through external encoding, validation, and rename.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Storage::FileSystem::{FILE_DISPOSITION_INFO, FileDispositionInfo};

/// Identity and creation time from one handle. Never log a path or a stamp.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FileIdentity {
    volume: u32,
    index: (u32, u32),
    created: (u32, u32),
}
impl FileIdentity {
    pub fn read(file: &File) -> Result<Self, Error> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the borrowed File and correctly sized output remain live.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(classify(io::Error::last_os_error()));
        }
        if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return Err(Error::Permission);
        }
        Ok(Self {
            volume: info.dwVolumeSerialNumber,
            index: (info.nFileIndexHigh, info.nFileIndexLow),
            created: (
                info.ftCreationTime.dwHighDateTime,
                info.ftCreationTime.dwLowDateTime,
            ),
        })
    }
}

/// The metadata handle keeps the file ID from being reused while allowing
/// encoders that require a pathname to open their own write handle.
pub struct Staging {
    path: PathBuf,
    original: File,
    _parent: File,
    cleanup: bool,
}

impl Staging {
    pub fn new(directory: &Path, suffix: &str) -> Result<Self, Error> {
        if !directory.is_absolute()
            || !suffix.starts_with('.')
            || !(2..=32).contains(&suffix.len())
            || !suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.')
            || suffix.ends_with('.')
        {
            return Err(Error::InvalidExtension);
        }
        let parent = pin_directory(directory)?;
        let temp = tempfile::Builder::new()
            .prefix(".lexift-next-")
            .suffix(suffix)
            .rand_bytes(16)
            .make_in(directory, |path| {
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .access_mode(FILE_READ_ATTRIBUTES)
                    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                    .open(path)
            })
            .map_err(classify)?;
        let (original, mut cleanup) = temp.into_parts();
        // Deletion by name would remove an unrelated file if another owner
        // replaced the temporary directory entry during encoding.
        cleanup.disable_cleanup(true);
        Ok(Self {
            path: cleanup.to_path_buf(),
            original,
            _parent: parent,
            cleanup: true,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn metadata(&self) -> Result<std::fs::Metadata, Error> {
        self.original.metadata().map_err(classify)
    }

    fn claim(&self, access: u32) -> Result<File, Error> {
        let file = OpenOptions::new()
            .access_mode(access)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&self.path)
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => Error::Conflict,
                _ => classify(error),
            })?;
        if FileIdentity::read(&file)? != FileIdentity::read(&self.original)? {
            return Err(Error::Conflict);
        }
        Ok(file)
    }

    /// Does not truncate or replace any file. Drop before locking.
    pub fn writer(&self) -> Result<File, Error> {
        self.claim(FILE_GENERIC_WRITE | FILE_READ_ATTRIBUTES)
    }

    pub fn lock(self, target: &Path, overwrite: bool) -> Result<Commit, Error> {
        self.lock_with(target, overwrite, || {})
    }

    /// Call before_target after closing out all source writers but before
    /// acquiring the destination guard, for example to report progress.
    pub fn lock_with(
        self,
        target: &Path,
        overwrite: bool,
        before_target: impl FnOnce(),
    ) -> Result<Commit, Error> {
        if target.parent() != self.path.parent()
            || target == self.path
            || target
                .file_name()
                .is_none_or(|name| name.to_string_lossy().contains([':', '\0']))
        {
            return Err(Error::Permission);
        }
        let source = self.claim(FILE_GENERIC_READ | DELETE)?;
        before_target();
        let existing = overwrite.then(|| lock_destination(target)).transpose()?;
        let approved = existing.as_ref().map(stamp).transpose()?;
        Ok(Commit {
            source,
            existing,
            approved,
            target: target.to_path_buf(),
            staging: self,
        })
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if self.cleanup
            && let Ok(file) = self.claim(FILE_READ_ATTRIBUTES | DELETE)
        {
            let delete = FILE_DISPOSITION_INFO { DeleteFile: true };
            // SAFETY: this handle refers to our original file and denies
            // renaming. The kernel reads a complete FILE_DISPOSITION_INFO.
            unsafe {
                SetFileInformationByHandle(
                    file.as_raw_handle(),
                    FileDispositionInfo,
                    (&raw const delete).cast(),
                    size_of::<FILE_DISPOSITION_INFO>() as u32,
                );
            }
        }
    }
}

/// Retains the exact files until the final cancellation and identity checks.
/// Consumers must compare existing() against their original approval.
pub struct Commit {
    // Close the protected handles before a failed operation drops Staging.
    source: File,
    existing: Option<File>,
    approved: Option<Stamp>,
    target: PathBuf,
    staging: Staging,
}
impl Commit {
    pub fn source(&mut self) -> &mut File {
        &mut self.source
    }

    pub fn existing(&mut self) -> Option<&mut File> {
        self.existing.as_mut()
    }

    pub fn publish(self, cancel: &AtomicBool) -> Result<(), Error> {
        self.publish_retained(cancel).map(drop)
    }

    /// Retain the final handle for callers tracking the next replacement.
    /// A file system may transfer creation metadata during atomic replacement.
    pub fn publish_retained(mut self, cancel: &AtomicBool) -> Result<File, Error> {
        rename(&self.source, &self.target, self.approved, || {
            if cancel.load(Ordering::Acquire) {
                Err(Error::Cancelled)
            } else {
                Ok(())
            }
        })?;
        self.staging.cleanup = false;
        Ok(self.source)
    }
}
