//! Replace only inventoried, immutable program files and owned shortcuts.
//! Every temporary path stays on its destination volume. Moves are no-clobber.
use crate::deploy::{Failure, Result};
use owned::{Owned, Staging};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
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
    fingerprint(open(path)?)
}

fn fingerprint(file: impl Read) -> Result<String> {
    const LIMIT: u64 = 512 * 1024 * 1024;
    let mut hash = Sha256::new();
    if io::copy(&mut file.take(LIMIT + 1), &mut hash)? > LIMIT {
        return Err(Failure::Foreign);
    }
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

pub(super) fn copy(source: &Path, staged: &Staging<'_>) -> Result<()> {
    let mut from = open(source)?;
    let mut to = staged.writer()?;
    io::copy(&mut from, &mut to)?;
    to.flush()?;
    to.sync_all()?;
    Ok(())
}

/// Shared across every file in a single commit. Shell readers may briefly
/// deny delete sharing. Never retry a registry operation, a destination
/// collision or any data/identity check that has already failed.
#[derive(Default)]
struct SharingBudget {
    waits: usize,
}

impl SharingBudget {
    const DELAYS_MS: [u64; 6] = [10, 20, 40, 80, 120, 160];

    fn disabled() -> Self {
        Self {
            waits: Self::DELAYS_MS.len(),
        }
    }

    fn pause(&mut self, error: &io::Error) -> bool {
        use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;

        if error.raw_os_error() != Some(ERROR_SHARING_VIOLATION as i32) {
            return false;
        }
        let Some(&millis) = Self::DELAYS_MS.get(self.waits) else {
            return false;
        };
        self.waits += 1;
        std::thread::sleep(std::time::Duration::from_millis(millis));
        true
    }

    fn claim(&mut self, options: &OpenOptions, path: &Path) -> io::Result<File> {
        loop {
            match options.open(path) {
                Err(error) if self.pause(&error) => {}
                result => return result,
            }
        }
    }

    fn move_checked(&mut self, owner: &Owned, from: &Path, to: &Path) -> Result<()> {
        loop {
            // Request DELETE before hashing so a reader denying the move
            // cannot make us hash a large image on every sharing retry.
            drop(owner.lock_with(from, true, self)?);
            match relocate(from, to) {
                Err(error) if self.pause(&error) => {}
                result => return result.map_err(Failure::from),
            }
        }
    }
}

fn relocate(from: &Path, to: &Path) -> io::Result<()> {
    let from = super::shell::wide(from.as_os_str());
    let to = super::shell::wide(to.as_os_str());
    // SAFETY: Both paths are terminated and owned until the call returns.
    // Deliberately omit MOVEFILE_REPLACE_EXISTING and COPY_ALLOWED.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(io::Error::last_os_error());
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
    scratch: Option<Directory>,
    original: Option<Owned>,
    incoming: Option<Owned>,
    published: bool,
    retired: bool,
}

impl Changes {
    pub(super) fn stage(
        &mut self,
        live: &Path,
        original: Option<String>,
        create: impl FnOnce(&Staging<'_>) -> Result<()>,
    ) -> Result<String> {
        let mut entry = Self::reserve(live, original)?;
        let file = Owned::create(&entry.staged, create)?;
        let hash = file.digest.clone();
        entry.incoming = Some(file);
        self.entries.push(entry);
        Ok(hash)
    }

    pub(super) fn retire(&mut self, live: &Path, original: String) -> Result<()> {
        self.entries.push(Self::reserve(live, Some(original))?);
        Ok(())
    }

    fn reserve(live: &Path, original: Option<String>) -> Result<Entry> {
        let dir = live.parent().ok_or(Failure::Location)?;
        let _pins = pin(dir)?;
        if exists(live)? != original.is_some() {
            return Err(Failure::Foreign);
        }
        let original = original
            .map(|hash| Owned::existing(live, hash))
            .transpose()?;
        let scratch = tempfile::Builder::new()
            .prefix(".lexift-next-")
            .rand_bytes(16)
            .tempdir_in(dir)?
            .keep();
        let staged = scratch.join(live.file_name().ok_or(Failure::Location)?);
        Ok(Entry {
            live: live.to_owned(),
            saved: scratch.join("original"),
            staged,
            scratch: Some(Directory::claim(&scratch)?),
            original,
            incoming: None,
            published: false,
            retired: false,
        })
    }

    pub(super) fn commit(self, registry: impl FnOnce() -> Result<()>) -> Result<()> {
        self.commit_with(registry, profile::dispose)
    }

    fn commit_with(
        mut self,
        registry: impl FnOnce() -> Result<()>,
        mut dispose: impl FnMut(&File) -> Result<()>,
    ) -> Result<()> {
        let mut retired = Vec::new();
        let mut published = Vec::new();
        let mut sharing = SharingBudget::default();
        for entry in &mut self.entries {
            if let Some(original) = &entry.original {
                sharing.move_checked(original, &entry.live, &entry.saved)?;
                entry.retired = true;
                retired.push(original.lock_with(&entry.saved, true, &mut sharing)?);
            }
            if let Some(incoming) = &entry.incoming {
                sharing.move_checked(incoming, &entry.staged, &entry.live)?;
                entry.published = true;
                published.push(incoming.lock_with(&entry.live, false, &mut sharing)?);
            }
        }
        registry()?;
        // After registration succeeds, neither files nor credentials can be
        // rolled back. Attempt every cleanup and report incomplete disposal.
        self.committed = true;
        drop(published);
        let mut result = Ok(());
        for file in retired {
            if dispose(&file).is_err() {
                result = Err(Failure::Cleanup);
            }
        }
        for entry in &mut self.entries {
            if entry.close().is_err() {
                result = Err(Failure::Cleanup);
            }
        }
        result
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        for entry in self.entries.iter_mut().rev() {
            if entry.published
                && let Some(incoming) = &entry.incoming
                && incoming.verify(&entry.live).is_ok()
                && relocate(&entry.live, &entry.staged).is_ok()
            {
                entry.published = false;
            }
            if entry.retired {
                // If a third party has filled the name, preserve both.
                let _ = relocate(&entry.saved, &entry.live);
            }
        }
    }
}

impl Entry {
    fn close(&mut self) -> Result<()> {
        // Release file-ID witnesses before retiring the empty directory.
        self.original = None;
        self.incoming = None;
        self.scratch
            .take()
            .map_or(Ok(()), Directory::remove_if_empty)
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        if !self.published
            && let Some(incoming) = &self.incoming
            && let Ok(staged) = incoming.lock(&self.staged, true)
        {
            let _ = profile::dispose(&staged);
        }
        let _ = self.close();
    }
}

mod owned;
mod profile;
pub(super) use profile::{Directory, inspected};

#[cfg(test)]
mod tests;
