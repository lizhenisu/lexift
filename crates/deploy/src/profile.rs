//! An explicit purge is part of the ordinary rollback transaction. All paths
//! come from this build. Never follow a saved path, enumerate a credential
//! namespace, decrypt the clipboard archive or recursively delete anything.
use crate::{
    deploy::{Failure, Result},
    files::{self, Changes, Directory},
};
use lexift_ocr::{Pack, REMOVAL_MARKER};
use lexift_storage::{PreferenceFile, RecentDatabase, Settings, Store};
use lexift_translation::{ProfileRemoval, Store as Translation};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

impl From<lexift_translation::Error> for Failure {
    fn from(_: lexift_translation::Error) -> Self {
        Self::Data
    }
}

fn checked(
    changes: &mut Changes,
    path: &Path,
    limit: u64,
    accept: impl FnOnce(&[u8], u64) -> bool,
) -> Result<()> {
    if files::exists(path)? {
        changes.retire(path, files::inspected(path, limit, accept)?)?;
    }
    Ok(())
}

/// Use the same closed schemas and value checks as the application. All
/// validation here is in memory, including path syntax and monitor geometry.
fn recognizes_preference(file: PreferenceFile, bytes: &[u8]) -> bool {
    use lexift_capture::{
        preferences::Preferences,
        presets::{CustomPreferences, CustomPresets, Regions},
        save::SavePaths,
    };
    match file {
        PreferenceFile::Capture => file.recognizes(bytes, |p: Preferences| p.valid()),
        PreferenceFile::Clipboard => {
            file.recognizes(bytes, lexift_history::clipboard::Preferences::valid)
        }
        PreferenceFile::SavePaths => file.recognizes(bytes, |paths: SavePaths| paths.valid()),
        PreferenceFile::CustomPresets => {
            file.recognizes(bytes, |presets: CustomPresets| presets.valid())
        }
        PreferenceFile::CapturePresets => {
            file.recognizes(bytes, |regions: Regions| regions.valid())
        }
        PreferenceFile::CustomCapture => file.recognizes(bytes, CustomPreferences::valid),
    }
}

fn documents(changes: &mut Changes, root: &Path) -> Result<()> {
    checked(
        changes,
        &root.join(Store::CONFIG_FILE),
        65536,
        |bytes, len| len == bytes.len() as u64 && Settings::recognizes(bytes),
    )?;
    for file in PreferenceFile::ALL {
        checked(
            changes,
            &root.join(file.filename()),
            1 << 20,
            |bytes, len| len == bytes.len() as u64 && recognizes_preference(file, bytes),
        )?;
    }
    for name in lexift_storage::diagnostics::SLOTS {
        checked(
            changes,
            &root.join(name),
            lexift_storage::diagnostics::LIMIT as u64,
            |bytes, len| {
                len == bytes.len() as u64 && lexift_storage::diagnostics::recognizes(name, bytes)
            },
        )?;
    }
    let recent = root.join(Store::HISTORY_FILE);
    if files::exists(&recent)? {
        let mut owner = None;
        let hash = files::inspected(&recent, 65_536, |bytes, size| {
            owner = RecentDatabase::identify(bytes, size);
            owner.is_some()
        })?;
        let owner = owner.ok_or(Failure::Data)?;
        changes.retire(&recent, hash)?;
        for suffix in ["-journal", "-wal", "-shm"] {
            let path = root.join(format!("{}{suffix}", Store::HISTORY_FILE));
            // Only the WAL may contain a newer schema page. Bound the
            // uninstall-only read and preserve oversized or ambiguous data.
            let limit = if suffix == "-wal" { 8 << 20 } else { 32 };
            checked(changes, &path, limit, |bytes, len| {
                len == 0
                    || match suffix {
                        "-journal" => {
                            len >= 512
                                && (bytes
                                    .starts_with(&[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7])
                                    || bytes.starts_with(&[0; 28]))
                        }
                        "-wal" => bytes.len() as u64 == len && owner.recognizes_wal(bytes),
                        "-shm" => {
                            owner.uses_wal()
                                && len.is_multiple_of(32_768)
                                && bytes.starts_with(&3_007_000_u32.to_le_bytes())
                        }
                        _ => false,
                    }
            })?;
        }
    }
    Ok(())
}

fn archive(changes: &mut Changes, dir: &Path) -> Result<()> {
    let (name, magic, max) = lexift_history_native::archive_layout();
    checked(
        changes,
        &dir.join(name),
        magic.len() as u64 + 4,
        |header, size| {
            let Some(length) = header
                .strip_prefix(magic)
                .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
            else {
                return false;
            };
            size <= max as u64
                && size > header.len() as u64
                && size == header.len() as u64 + u64::from(u32::from_le_bytes(length))
        },
    )
}

fn translation(
    changes: &mut Changes,
    root: &Path,
    make_store: impl FnOnce(PathBuf) -> Translation,
) -> Result<Option<ProfileRemoval>> {
    let config = root.join("translation.toml");
    let journal = root.join("translation.lock");
    let present = files::exists(&config)?;
    let locked = files::exists(&journal)?;
    if !present && !locked {
        return Ok(None);
    }
    for (path, exists) in [(&config, present), (&journal, locked)] {
        if exists {
            // Validate regular-file type, size and absence of hard links before
            // any recovery of a pending signed journal is allowed to run.
            files::inspected(path, 0, |_, size| size <= 2 * 1024 * 1024)?;
        }
    }
    let removal = make_store(root.to_owned()).prepare_removal()?;
    match (removal.revision(), present) {
        (Some(revision), true) => {
            let expected = format!("{:X}", sha2::digest::Output::<Sha256>::from(revision));
            changes.retire(&config, expected)?;
        }
        (None, false) => {}
        _ => return Err(Failure::Data),
    }
    if locked {
        changes.retire(&journal, format!("{:X}", Sha256::digest([])))?;
    }
    Ok(Some(removal))
}

#[derive(Default)]
pub(super) struct Removal {
    credentials: Option<ProfileRemoval>,
    dirs: Vec<Directory>,
}

impl Removal {
    fn claim(&mut self, path: &Path) -> Result<bool> {
        if !files::exists(path)? {
            return Ok(false);
        }
        self.dirs.push(Directory::claim(path)?);
        Ok(true)
    }

    pub(super) fn plan(
        changes: &mut Changes,
        purge: bool,
        root: &Path,
        make_store: impl FnOnce(PathBuf) -> Translation,
    ) -> Result<Self> {
        let mut removal = Self::default();
        if !purge || !removal.claim(root)? {
            return Ok(removal);
        }
        documents(changes, root)?;
        let history = root.join("history");
        if removal.claim(&history)? {
            archive(changes, &history)?;
        }
        let ocr = root.join("ocr");
        if removal.claim(&ocr)? {
            let (name, expected) = REMOVAL_MARKER;
            checked(
                changes,
                &ocr.join(name),
                expected.len() as u64,
                |bytes, len| bytes == expected && len == expected.len() as u64,
            )?;
            for pack in [Pack::Base, Pack::Korean] {
                let dir = ocr.join(pack.version());
                if removal.claim(&dir)? {
                    for (name, digest) in pack.payload() {
                        let path = dir.join(name);
                        if files::exists(&path)? {
                            changes.retire(&path, digest.to_ascii_uppercase())?;
                        }
                    }
                }
            }
        }
        removal.credentials = translation(changes, root, make_store)?;
        Ok(removal)
    }

    pub(super) fn commit(
        self,
        changes: Changes,
        finalize: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        changes.commit(|| match self.credentials {
            Some(credentials) => credentials.commit(finalize),
            None => finalize(),
        })?;
        // Unknown files prevent removal and stay exactly where they were.
        for dir in self.dirs.into_iter().rev() {
            let _ = dir.remove_if_empty();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
