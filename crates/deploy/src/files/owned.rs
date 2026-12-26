//! Retain the file ID while a writer or a same-volume move needs a pathname.
//! Never authorize cleanup based on a path or a digest alone.
use super::{Failure, Result, SharingBudget, fingerprint, profile};
use std::{
    fs::{File, OpenOptions},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

fn witness(path: &Path, create: bool) -> Result<File> {
    Ok(OpenOptions::new()
        .write(create)
        .create_new(create)
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?)
}

pub(crate) struct Staging<'a> {
    pub(crate) path: &'a Path,
    witness: &'a File,
}

impl Staging<'_> {
    fn claim(&self, access: u32) -> Result<File> {
        self.claim_with(access, &mut SharingBudget::disabled())
    }

    fn claim_with(&self, access: u32, sharing: &mut SharingBudget) -> Result<File> {
        let mut options = OpenOptions::new();
        options
            .access_mode(access)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        let file = sharing.claim(&options, self.path)?;
        let observed = profile::info(&file)?;
        if !profile::same(&profile::info(self.witness)?, &observed)
            || observed.nNumberOfLinks != 1
            || observed.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)
                != 0
        {
            return Err(Failure::Foreign);
        }
        if observed.dwFileAttributes & FILE_ATTRIBUTE_READONLY != 0 {
            return Err(Failure::Write);
        }
        Ok(file)
    }

    pub(super) fn writer(&self) -> Result<File> {
        self.claim(FILE_GENERIC_WRITE | FILE_READ_ATTRIBUTES)
    }
}

pub(super) struct Owned {
    witness: File,
    pub(super) digest: String,
}

impl Owned {
    pub(super) fn existing(path: &Path, digest: String) -> Result<Self> {
        let original = Self {
            witness: witness(path, false)?,
            digest,
        };
        original.verify(path)?;
        Ok(original)
    }

    pub(super) fn create(
        path: &Path,
        write: impl FnOnce(&Staging<'_>) -> Result<()>,
    ) -> Result<Self> {
        let witness = witness(path, true)?;
        let staged = Staging {
            path,
            witness: &witness,
        };
        let result = write(&staged).and_then(|()| fingerprint(staged.claim(FILE_GENERIC_READ)?));
        match result {
            Ok(digest) => Ok(Self { witness, digest }),
            Err(error) => {
                // Even a partially written file belongs to this transaction.
                // Refuse a replacement, including a byte-identical one.
                if let Ok(partial) = staged.claim(FILE_READ_ATTRIBUTES | DELETE) {
                    let _ = profile::dispose(&partial);
                }
                Err(error)
            }
        }
    }

    /// Release the checked handle before the next no-clobber move.
    pub(super) fn verify(&self, path: &Path) -> Result<()> {
        self.lock(path, false).map(drop)
    }

    /// Hold the checked handle across the external commit.
    /// Any sharing, ownership or read-only error must still allow rollback.
    pub(super) fn lock(&self, path: &Path, retiring: bool) -> Result<File> {
        self.lock_with(path, retiring, &mut SharingBudget::disabled())
    }

    pub(super) fn lock_with(
        &self,
        path: &Path,
        retiring: bool,
        sharing: &mut SharingBudget,
    ) -> Result<File> {
        let staged = Staging {
            path,
            witness: &self.witness,
        };
        let access = FILE_GENERIC_READ | if retiring { DELETE } else { 0 };
        let mut file = staged.claim_with(access, sharing)?;
        if fingerprint(&mut file)? != self.digest {
            return Err(Failure::Foreign);
        }
        Ok(file)
    }
}
