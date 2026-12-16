//! Export a sealed artifact into an independently owned, same-directory
//! temporary file. Publish only after finalization and a second identity check.
use crate::{Artifact, Edit, Error, Format, FrameCrop, Result};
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

/// Fetch all properties from the same open handle. A name-only query
/// followed by a second open could accidentally describe two different files.
#[cfg(windows)]
pub(crate) fn stamp(path: &Path) -> Result<Option<Stamp>> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::*};
    let file = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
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
    Ok(Some(stamp))
}

/// Construct after an explicit save decision. Existing files require explicit
/// replacement consent. Never implement Debug for the user's selected path.
pub struct Destination {
    path: PathBuf,
    format: Format,
    prior: Option<Stamp>,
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
        let prior = stamp(&path)?;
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
        approved: Option<Stamp>,
    ) -> Result<Self> {
        let destination = Self::new(path, format, approved.is_some())?;
        if destination.prior != approved {
            return Err(Error::Stale);
        }
        Ok(destination)
    }
    fn check(&self) -> Result<()> {
        if stamp(&self.path)? != self.prior {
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
        let original: &Path = &source.file;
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
        let temp = tempfile::Builder::new()
            .prefix(".lexift-next-")
            .suffix(match destination.format {
                Format::Mp4 => ".tmp.mp4",
                Format::Gif => ".tmp.gif",
            })
            .tempfile_in(parent)?
            .into_temp_path();
        let report = |stage, completed, total| {
            progress(ExportProgress {
                stage,
                completed,
                total,
            })
        };
        let source = &*self.source.file;
        match destination.format {
            Format::Mp4 if self.edit == self.source.edit() => copy(source, &temp, cancel, &report)?,
            #[cfg(windows)]
            Format::Mp4 => crate::trim::export(
                source,
                &temp,
                &self.source.info(),
                self.edit,
                cancel,
                &report,
            )?,
            #[cfg(windows)]
            Format::Gif => crate::animate::export(
                source,
                &temp,
                &self.source.info(),
                self.edit,
                cancel,
                &report,
            )?,
            #[cfg(not(windows))]
            _ => return Err(Error::Unsupported),
        }
        check(cancel)?;
        let file = File::options().read(true).write(true).open(&temp)?;
        if file.metadata()?.len() == 0 {
            return Err(Error::Finalize);
        }
        file.sync_all()?;
        drop(file);
        report(ExportStage::Publishing, 0, 1);
        check(cancel)?;
        destination.check()?;
        check(cancel)?;
        let persist = if destination.prior.is_some() {
            temp.persist(&destination.path)
        } else {
            temp.persist_noclobber(&destination.path)
        };
        persist.map_err(|e| Error::from(e.error))?;
        report(ExportStage::Publishing, 1, 1);
        Ok(())
    }
}
fn copy(
    source: &Path,
    output: &Path,
    cancel: &AtomicBool,
    notify: &impl Fn(ExportStage, u64, u64),
) -> Result<()> {
    let mut input = File::open(source)?;
    let total = input.metadata()?.len();
    let mut out = File::options().write(true).truncate(true).open(output)?;
    let mut buffer = vec![0; 128 * 1024];
    let mut written = 0;
    let mut last = Instant::now();
    notify(ExportStage::Copying, 0, total);
    loop {
        check(cancel)?;
        let n = input.read(&mut buffer)?;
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
    if total != written {
        return Err(Error::SourceLost);
    }
    notify(ExportStage::Copying, written, total);
    Ok(())
}
