//! The private recording, unlike a user-selected export, is deleted by
//! Windows when its last handle closes. Keep the same identity across the
//! Media Foundation writer, decoder and all background export tasks.
use crate::{
    Error, Result,
    export::{Stamp, stamp, stamp_file},
};
use std::{
    fs::{File, Permissions},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Path, PathBuf},
};
use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::*};

// Stamp stores a volume serial number, a 64-bit file index, then size
// and last-write time. Only size and time change during encoding.
const ID_BYTES: usize = 12;

pub(super) struct WritingFile {
    owner: File,
    path: PathBuf,
    id: [u8; ID_BYTES],
}

pub(crate) struct SealedFile {
    // Arm deletion before releasing write exclusion. There is one pair of
    // handles per recording, shared by every Artifact clone.
    file: WritingFile,
    _reader: File,
    sealed: Stamp,
}

impl WritingFile {
    pub(super) fn create(scratch: &Path) -> Result<Self> {
        let mut temp = tempfile::Builder::new()
            .prefix("lexift-next-")
            .suffix(".part.mp4")
            .tempfile_in(scratch)?;
        let initial = stamp_file(temp.as_file())?;
        // SAFETY: Reopen the just-created object, never a second lookup of
        // its name. Only this handle may delete it. The sink may write.
        let raw = unsafe {
            ReOpenFile(
                HANDLE(temp.as_file().as_raw_handle()),
                FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                FILE_FLAG_DELETE_ON_CLOSE,
            )
        }
        .map_err(|_| Error::PermissionDenied)?;
        // SAFETY: ReOpenFile transfers a unique, valid kernel handle.
        let owner = unsafe { File::from_raw_handle(raw.0) };
        temp.disable_cleanup(true);
        let path = temp.path().to_owned();
        drop(temp);
        let id = initial[..ID_BYTES].try_into().map_err(|_| Error::Stale)?;
        if stamp_file(&owner)?[..ID_BYTES] != initial[..ID_BYTES] {
            return Err(Error::Stale);
        }
        Ok(Self { owner, path, id })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// Finalize releases the sink's write exclusion before it returns.
    /// Make new write opens fail first. The existing writer can still flush.
    pub(super) fn protect(&self) -> Result<Permissions> {
        let original = self.owner.metadata()?.permissions();
        let mut protected = original.clone();
        protected.set_readonly(true);
        self.owner.set_permissions(protected)?;
        Ok(original)
    }

    /// Correct only our own narrow recording before exposing an Artifact.
    /// The original delete-on-close handle stays live. Reopen that object
    /// with exclusive write access and recheck the post-finalization seal.
    pub(super) fn correct_aperture(
        &self,
        visible: (u32, u32),
        original: &Permissions,
    ) -> Result<()> {
        let expected = stamp_file(&self.owner)?;
        if self.owner.metadata()?.len() < 16 || expected[..ID_BYTES] != self.id {
            return Err(Error::Finalize);
        }
        self.owner.set_permissions(original.clone())?;
        // SAFETY: The owner is a live kernel file handle. No path lookup is
        // performed, and no second writer or replacement can enter.
        let raw = unsafe {
            ReOpenFile(
                HANDLE(self.owner.as_raw_handle()),
                FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_DELETE,
                FILE_FLAGS_AND_ATTRIBUTES(0),
            )
        }
        .map_err(|_| Error::PermissionDenied)?;
        // SAFETY: ReOpenFile transferred a fresh owning handle.
        let mut writer = unsafe { File::from_raw_handle(raw.0) };
        self.protect()?;
        if stamp_file(&writer)? != expected {
            return Err(Error::Stale);
        }
        let mut reader = writer.try_clone()?;
        crate::aperture::finish(
            &mut reader,
            &mut writer,
            visible,
            &std::sync::atomic::AtomicBool::new(false),
        )?;
        writer.sync_all()?;
        Ok(())
    }

    pub(super) fn seal(self, original: Permissions) -> Result<SealedFile> {
        let sealed = stamp_file(&self.owner)?;
        if self.owner.metadata()?.len() < 16 || sealed[..ID_BYTES] != self.id {
            return Err(Error::Finalize);
        }
        // The original handle already excludes deletion. The reader shares
        // that owner's delete access and excludes all other write access.
        let reader = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(&self.path)?;
        if stamp_file(&reader)? != sealed {
            return Err(Error::Stale);
        }
        self.owner.set_permissions(original)?;
        Ok(SealedFile {
            file: self,
            _reader: reader,
            sealed,
        })
    }
}

impl SealedFile {
    pub(crate) fn checked_path(&self) -> Result<&Path> {
        if stamp(&self.file.path)? != Some(self.sealed) {
            return Err(Error::Stale);
        }
        Ok(&self.file.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write, sync::Arc};

    #[test]
    fn final_write_can_drain_but_no_new_writer_or_replacement_can_enter() {
        let dir = tempfile::tempdir().unwrap();
        let owner = WritingFile::create(dir.path()).unwrap();
        let path = owner.path().to_owned();
        let write = || File::options().write(true).open(&path);
        let mut sink = write().unwrap();
        sink.write_all(&[1; 32]).unwrap();
        let original = owner.protect().unwrap();
        assert!(write().is_err());
        // An already-open sink retains its right to write the MP4 tail.
        sink.write_all(&[2; 32]).unwrap();
        drop(sink);
        assert!(write().is_err());
        assert!(fs::rename(&path, dir.path().join("other")).is_err());
        let sealed = owner.seal(original).unwrap();
        assert_eq!(
            fs::metadata(sealed.checked_path().unwrap()).unwrap().len(),
            64
        );
        assert!(!fs::metadata(&path).unwrap().permissions().readonly());
        assert!(write().is_err());
        assert!(fs::rename(&path, dir.path().join("other")).is_err());
        let shared = Arc::new(sealed);
        let reader = Arc::clone(&shared);
        drop(shared);
        std::thread::spawn(move || {
            let bytes = fs::read(reader.checked_path().unwrap()).unwrap();
            assert_eq!(&bytes[..32], &[1; 32]);
            assert_eq!(&bytes[32..], &[2; 32]);
        })
        .join()
        .unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn abandoned_and_incomplete_seals_release_even_read_only_data() {
        let dir = tempfile::tempdir().unwrap();
        let owner = WritingFile::create(dir.path()).unwrap();
        let path = owner.path().to_owned();
        owner.protect().unwrap();
        drop(owner);
        assert!(!path.exists());
        let owner = WritingFile::create(dir.path()).unwrap();
        let path = owner.path().to_owned();
        let original = owner.protect().unwrap();
        assert!(matches!(owner.seal(original), Err(Error::Finalize)));
        assert!(!path.exists());
        let owner = WritingFile::create(dir.path()).unwrap();
        let path = owner.path().to_owned();
        let mut competing = File::options().write(true).open(&path).unwrap();
        competing.write_all(&[17; 128]).unwrap();
        let original = owner.protect().unwrap();
        assert!(owner.seal(original).is_err());
        drop(competing);
        assert!(!path.exists());
    }

    #[test]
    fn a_narrow_seal_rejects_another_writer_and_cleans_unparseable_output() {
        let dir = tempfile::tempdir().unwrap();
        let owner = WritingFile::create(dir.path()).unwrap();
        let path = owner.path().to_owned();
        let mut competing = File::options().write(true).open(&path).unwrap();
        competing.write_all(&[73; 128]).unwrap();
        let original = owner.protect().unwrap();
        assert_eq!(
            owner.correct_aperture((16, 16), &original),
            Err(Error::PermissionDenied)
        );
        drop(competing);
        drop(owner);
        assert!(!path.exists());

        let owner = WritingFile::create(dir.path()).unwrap();
        let path = owner.path().to_owned();
        fs::write(&path, [42; 128]).unwrap();
        let original = owner.protect().unwrap();
        assert_eq!(
            owner.correct_aperture((16, 16), &original),
            Err(Error::Finalize)
        );
        assert_eq!(fs::read(&path).unwrap(), [42; 128]);
        assert!(File::options().write(true).open(&path).is_err());
        drop(owner);
        assert!(!path.exists());
    }

    #[test]
    fn wrong_volume_or_length_never_yields_a_checked_path() {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = WritingFile::create(dir.path()).unwrap();
        fs::write(owner.path(), [24; 64]).unwrap();
        let original = owner.protect().unwrap();
        owner.id[0] ^= 1;
        assert!(matches!(owner.seal(original), Err(Error::Finalize)));
        let owner = WritingFile::create(dir.path()).unwrap();
        fs::write(owner.path(), [19; 32]).unwrap();
        let original = owner.protect().unwrap();
        let mut held = owner.seal(original).unwrap();
        held.sealed[ID_BYTES + 4] ^= 1;
        assert_eq!(held.checked_path(), Err(Error::Stale));
        drop(held);
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    }
}
