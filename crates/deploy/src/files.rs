//! Replace only inventoried, immutable program files and owned shortcuts.
//! Every temporary path stays on its destination volume. Moves are no-clobber.
use crate::deploy::{Failure, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

pub(super) fn valid_root(path: &Path) -> bool {
    let mut components = path.components();
    matches!(components.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && matches!(components.next(), Some(Component::RootDir))
        && components.all(|part| {
            matches!(part, Component::Normal(name)
            if name.to_str().is_some_and(|v| !v.contains([':', '"', '*', '?', '<', '>', '|'])
                && !v.ends_with(['.', ' '])))
        })
        && path.file_name().is_some_and(|name| name == "Lexift Next")
        && super::shell::wide(path.as_os_str()).len() <= 185
}

/// Refuse junctions and pin every parent for the duration of the operation.
/// Each handle denies DELETE sharing until publication or rollback completes.
pub(super) fn pin(dir: &Path) -> Result<Vec<File>> {
    let mut handles = Vec::new();
    for folder in dir.ancestors() {
        if folder.parent().is_none() {
            continue;
        }
        let handle = OpenOptions::new()
            // Attributes alone do not participate in delete sharing checks.
            .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(folder)?;
        let meta = handle.metadata()?;
        if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(Failure::Location);
        }
        handles.push(handle);
    }
    Ok(handles)
}

fn open(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || meta.len() > 512 * 1024 * 1024
    {
        return Err(Failure::Foreign);
    }
    Ok(file)
}

pub(super) fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut open(path)?, &mut hash)?;
    Ok(format!("{:X}", hash.finalize()))
}

pub(super) fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
        Ok(value) if value.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
            Err(Failure::Foreign)
        }
        Ok(_) => Ok(true),
    }
}

pub(super) fn copy(source: &Path, staged: &Path) -> Result<()> {
    let mut from = open(source)?;
    let mut to = File::create_new(staged)?;
    io::copy(&mut from, &mut to)?;
    to.flush()?;
    to.sync_all()?;
    Ok(())
}

fn relocate(from: &Path, to: &Path) -> Result<()> {
    let from = super::shell::wide(from.as_os_str());
    let to = super::shell::wide(to.as_os_str());
    // SAFETY: Both paths are terminated and owned until the call returns.
    // Deliberately omit MOVEFILE_REPLACE_EXISTING and COPY_ALLOWED.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Changes {
    entries: Vec<Entry>,
    committed: bool,
}

struct Entry {
    live: PathBuf,
    staged: PathBuf,
    saved: PathBuf,
    scratch: PathBuf,
    original: Option<String>,
    incoming: Option<String>,
    published: bool,
    retired: bool,
    _pins: Vec<File>,
}

impl Changes {
    pub(super) fn stage(
        &mut self,
        live: &Path,
        original: Option<String>,
        create: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<String> {
        let entry = self.reserve(live, original)?;
        create(&entry.staged)?;
        let hash = digest(&entry.staged)?;
        entry.incoming = Some(hash.clone());
        Ok(hash)
    }

    pub(super) fn retire(&mut self, live: &Path, original: String) -> Result<()> {
        self.reserve(live, Some(original))?;
        Ok(())
    }

    fn reserve(&mut self, live: &Path, original: Option<String>) -> Result<&mut Entry> {
        let dir = live.parent().ok_or(Failure::Location)?;
        let pins = pin(dir)?;
        if exists(live)? != original.is_some()
            || original
                .as_ref()
                .is_some_and(|old| digest(live).as_ref().ok() != Some(old))
        {
            return Err(Failure::Foreign);
        }
        let scratch = tempfile::Builder::new()
            .prefix(".lexift-next-")
            .rand_bytes(16)
            .tempdir_in(dir)?
            .keep();
        let staged = scratch.join(live.file_name().ok_or(Failure::Location)?);
        self.entries.push(Entry {
            live: live.to_owned(),
            saved: scratch.join("original"),
            staged,
            scratch,
            original,
            incoming: None,
            published: false,
            retired: false,
            _pins: pins,
        });
        self.entries.last_mut().ok_or(Failure::Write)
    }

    pub(super) fn commit(mut self, registry: impl FnOnce() -> Result<()>) -> Result<()> {
        for entry in &mut self.entries {
            if let Some(expected) = &entry.original {
                if digest(&entry.live)? != *expected {
                    return Err(Failure::Foreign);
                }
                relocate(&entry.live, &entry.saved)?;
                entry.retired = true;
                if digest(&entry.saved)? != *expected {
                    return Err(Failure::Foreign);
                }
            }
            if let Some(expected) = &entry.incoming {
                if digest(&entry.staged)? != *expected {
                    return Err(Failure::Write);
                }
                relocate(&entry.staged, &entry.live)?;
                entry.published = true;
            }
        }
        registry()?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        for entry in self.entries.iter_mut().rev() {
            if self.committed {
                if entry.retired && digest(&entry.saved).ok() == entry.original {
                    let _ = fs::remove_file(&entry.saved);
                }
            } else {
                if entry.published && digest(&entry.live).ok() == entry.incoming {
                    let _ = relocate(&entry.live, &entry.staged);
                }
                if entry.retired {
                    // If a third party has filled the name, preserve both.
                    let _ = relocate(&entry.saved, &entry.live);
                }
            }
            if entry.incoming.is_some() && digest(&entry.staged).ok() == entry.incoming {
                let _ = fs::remove_file(&entry.staged);
            }
            // Only an empty, private staging directory can be removed.
            let _ = fs::remove_dir(&entry.scratch);
        }
    }
}

mod profile;
pub(super) use profile::{Directory, inspected};

#[cfg(test)]
mod tests;
