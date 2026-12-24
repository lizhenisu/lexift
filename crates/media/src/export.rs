//! Export a sealed artifact into an independently owned, same-directory
//! temporary file. Publish only after finalization and a second identity check.
use crate::{Artifact, Edit, Error, Format, FrameCrop, Result};
#[cfg(windows)]
pub(crate) mod output;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExportStage {
    Copying,
    AnalyzingColors,
    Transcoding,
    EncodingGif,
    Finalizing,
    Publishing,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExportProgress {
    pub stage: ExportStage,
    pub completed: u64,
    pub total: u64,
}

#[cfg(not(windows))]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: std::time::SystemTime,
}
#[cfg(not(windows))]
fn stamp(path: &Path) -> Result<Option<Stamp>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if !meta.file_type().is_file() {
        return Err(Error::PermissionDenied);
    }
    Ok(Some(Stamp {
        size: meta.len(),
        modified: meta.modified()?,
    }))
}

#[cfg(windows)]
pub(crate) type Stamp = [u8; 28];

#[cfg(not(windows))]
type Approval = Stamp;
#[cfg(not(windows))]
use stamp as approval;

/// Consent to replace an existing user file must also become stale if its
/// contents changed in place and a writer restored the old modification time.
/// Private recordings set and restore read-only attributes during sealing,
/// so those use a separate stamp that intentionally excludes ChangeTime.
#[cfg(windows)]
pub(crate) type Approval = [u8; size_of::<Stamp>() + 16];

/// Fetch all properties from the same open handle. A name-only query
/// followed by a second open could accidentally describe two different files.
#[cfg(windows)]
fn existing(path: &Path) -> Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
    let file = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    Ok(Some(file))
}

#[cfg(windows)]
pub(crate) fn stamp(path: &Path) -> Result<Option<Stamp>> {
    existing(path)?.as_ref().map(stamp_file).transpose()
}

#[cfg(windows)]
pub(crate) fn approval(path: &Path) -> Result<Option<Approval>> {
    existing(path)?.as_ref().map(approval_file).transpose()
}

#[cfg(windows)]
fn approval_file(file: &File) -> Result<Approval> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::*};
    let mut basic = FILE_BASIC_INFO::default();
    // SAFETY: The handle belongs to this file throughout the query; the
    // output pointer and byte count describe a single FILE_BASIC_INFO.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileBasicInfo,
            (&raw mut basic).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        )
    }
    .map_err(|_| Error::PermissionDenied)?;
    let mut token = [0; size_of::<Approval>()];
    let (identity, times) = token.split_at_mut(size_of::<Stamp>());
    identity.copy_from_slice(&stamp_file(file)?);
    times[..8].copy_from_slice(&basic.CreationTime.to_le_bytes());
    times[8..].copy_from_slice(&basic.ChangeTime.to_le_bytes());
    Ok(token)
}

#[cfg(windows)]
pub(crate) fn stamp_file(file: &File) -> Result<Stamp> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::*};
    let mut facts = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: The owned file handle remains live through this metadata query.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut facts) }
        .map_err(|_| Error::PermissionDenied)?;
    if facts.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT.0 | FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
        return Err(Error::PermissionDenied);
    }
    let fields = [
        facts.dwVolumeSerialNumber,
        facts.nFileIndexHigh,
        facts.nFileIndexLow,
        facts.nFileSizeHigh,
        facts.nFileSizeLow,
        facts.ftLastWriteTime.dwHighDateTime,
        facts.ftLastWriteTime.dwLowDateTime,
    ];
    let mut stamp = Stamp::default();
    for (bytes, field) in stamp.as_chunks_mut::<4>().0.iter_mut().zip(fields) {
        *bytes = field.to_le_bytes();
    }
    Ok(stamp)
}

/// Construct after an explicit save decision. Existing files require explicit
/// replacement consent. Never implement Debug for the user's selected path.
pub struct Destination {
    path: PathBuf,
    format: Format,
    prior: Option<Approval>,
}
impl Destination {
    pub fn new(path: PathBuf, format: Format, replace: bool) -> Result<Self> {
        let extension = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if !path.is_absolute()
            || !format.accepts_extension(extension)
            || path
                .file_name()
                .is_none_or(|s| s.to_string_lossy().contains(['\0', ':']))
        {
            return Err(Error::new("File extension does not match export format"));
        }
        let prior = approval(&path)?;
        if prior.is_some() && !replace {
            return Err(Error::Exists);
        }
        Ok(Self {
            path,
            format,
            prior,
        })
    }
    pub fn format(&self) -> Format {
        self.format
    }
    #[cfg(windows)]
    pub(crate) fn from_dialog(
        path: PathBuf,
        format: Format,
        approved: Option<Approval>,
    ) -> Result<Self> {
        let destination = Self::new(path, format, approved.is_some())?;
        if destination.prior != approved {
            return Err(Error::Stale);
        }
        Ok(destination)
    }
    fn check(&self) -> Result<()> {
        if approval(&self.path)? != self.prior {
            return Err(Error::Stale);
        }
        Ok(())
    }
}

pub(crate) fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

pub struct Export {
    source: Artifact,
    edit: Edit,
    destination: Destination,
}
impl Export {
    pub fn new(source: Artifact, mut edit: Edit, destination: Destination) -> Result<Self> {
        let info = source.info();
        info.validate(edit)?;
        if edit.crop == Some(FrameCrop::full(info.width, info.height)) {
            edit.crop = None;
        }
        if destination.format == Format::Gif && info.gif_plan(edit).is_err() {
            return Err(Error::new("GIF selection exceeds export limits"));
        }
        let original = source.path().map_err(|_| Error::SourceLost)?;
        if original == destination.path.as_path() {
            return Err(Error::PermissionDenied);
        }
        destination.check()?;
        Ok(Self {
            source,
            edit,
            destination,
        })
    }

    /// Run on a dedicated worker, never a UI event thread. Cancellation or
    /// an error drops the unpublished file without invalidating the artifact.
    pub fn run(self, cancel: &AtomicBool, progress: impl Fn(ExportProgress)) -> Result<()> {
        check(cancel)?;
        let destination = &self.destination;
        destination.check()?;
        let parent = destination.path.parent().ok_or(Error::PermissionDenied)?;
        let suffix = match destination.format {
            Format::Mp4 => ".tmp.mp4",
            Format::Gif => ".tmp.gif",
        };
        let report = |stage, completed, total| {
            progress(ExportProgress {
                stage,
                completed,
                total,
            })
        };
        let source = self.source.path().map_err(|_| Error::SourceLost)?;
        #[cfg(windows)]
        {
            let mut output = output::Output::new(parent, suffix)?;
            match destination.format {
                Format::Mp4 if self.edit == self.source.edit() => {
                    copy(source, output.writer()?, cancel, &report)?
                }
                Format::Mp4 => crate::trim::export(
                    source,
                    &mut output,
                    &self.source.info(),
                    self.edit,
                    cancel,
                    &report,
                )?,
                Format::Gif => crate::animate::export(
                    source,
                    output.writer()?,
                    &self.source.info(),
                    self.edit,
                    cancel,
                    &report,
                )?,
            }
            output.publish(destination, cancel, &report)
        }
        #[cfg(not(windows))]
        {
            if destination.format != Format::Mp4 || self.edit != self.source.edit() {
                return Err(Error::Unsupported);
            }
            let mut output = tempfile::Builder::new()
                .prefix(".lexift-next-")
                .suffix(suffix)
                .tempfile_in(parent)?;
            copy(source, output.as_file_mut(), cancel, &report)?;
            check(cancel)?;
            output.as_file().sync_all()?;
            report(ExportStage::Publishing, 0, 1);
            check(cancel)?;
            destination.check()?;
            check(cancel)?;
            let persist = if destination.prior.is_some() {
                output.persist(&destination.path)
            } else {
                output.persist_noclobber(&destination.path)
            };
            persist.map_err(|e| Error::from(e.error))?;
            report(ExportStage::Publishing, 1, 1);
            Ok(())
        }
    }
}
fn copy(
    source: &Path,
    out: &mut File,
    cancel: &AtomicBool,
    notify: &impl Fn(ExportStage, u64, u64),
) -> Result<()> {
    // Source and output can both fail with the same OS code. Preserve
    // which one failed so the editor can offer the right recovery.
    let mut input = File::open(source).map_err(|_| Error::SourceLost)?;
    let total = input.metadata().map_err(|_| Error::SourceLost)?.len();
    let mut buffer = vec![0; 128 * 1024];
    let mut written = 0;
    let mut last = Instant::now();
    notify(ExportStage::Copying, 0, total);
    loop {
        check(cancel)?;
        let n = input.read(&mut buffer).map_err(|_| Error::SourceLost)?;
        if n == 0 {
            break;
        }
        out.write_all(&buffer[..n])?;
        written += n as u64;
        if last.elapsed() >= Duration::from_millis(100) {
            notify(ExportStage::Copying, written, total);
            last = Instant::now();
        }
    }
    if total == 0 || total != written {
        return Err(Error::SourceLost);
    }
    if out.metadata()?.len() != written {
        return Err(Error::Io(std::io::ErrorKind::WriteZero));
    }
    notify(ExportStage::Copying, written, total);
    Ok(())
}

#[cfg(test)]
mod copy_tests {
    use super::*;

    #[test]
    fn source_read_failure_is_distinct_from_destination_write_failure() {
        let directory = tempfile::tempdir().unwrap();
        let original = directory.path().join("sealed.mp4");
        let mut output = tempfile::tempfile().unwrap();
        let cancel = AtomicBool::new(false);
        let transfer = |file: &mut File| copy(&original, file, &cancel, &|_, _, _| {});
        assert_eq!(transfer(&mut output), Err(Error::SourceLost));
        fs::write(&original, b"recording").unwrap();
        let target = directory.path().join("readonly");
        fs::write(&target, b"").unwrap();
        let mut readonly = File::open(target).unwrap();
        let failed = transfer(&mut readonly).unwrap_err();
        assert_ne!(failed, Error::SourceLost);
        assert_eq!(fs::read(&original).unwrap(), b"recording");
        transfer(&mut output).unwrap();
        assert_eq!(output.metadata().unwrap().len(), 9);
    }
}
