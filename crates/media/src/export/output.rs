//! Sequential writers, the Media Foundation pathname encoder and the final
//! native rename must refer to one file. No temporary filename is accepted
//! from an external caller.
use super::{Destination, Error, ExportStage, Result, approval_file, check, stamp_file};
use lexift_platform::export::{Error as NativeError, Staging};
use std::{
    fs::{File, Permissions},
    os::windows::fs::OpenOptionsExt,
    path::Path,
    sync::atomic::AtomicBool,
};
use windows::Win32::Storage::FileSystem::*;

fn native(error: NativeError) -> Error {
    match error {
        NativeError::Conflict | NativeError::Stale => Error::Stale,
        NativeError::Permission | NativeError::Locked => Error::PermissionDenied,
        NativeError::Cancelled => Error::Cancelled,
        NativeError::Unsupported => Error::Unsupported,
        NativeError::Unavailable => Error::Unavailable,
        _ => Error::Io(std::io::ErrorKind::Other),
    }
}

struct Attributes {
    file: File,
    restore: Option<Permissions>,
}
impl Attributes {
    fn protect(&mut self) -> Result<()> {
        let original = self.file.metadata()?.permissions();
        let mut protected = original.clone();
        protected.set_readonly(true);
        self.file.set_permissions(protected)?;
        self.restore = Some(original);
        Ok(())
    }
    fn restore(&mut self) -> Result<()> {
        if let Some(original) = &self.restore {
            self.file.set_permissions(original.clone())?;
            self.restore = None;
        }
        Ok(())
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

pub(crate) struct Output {
    // Close the writer and restore attributes before Staging does its
    // identity-checked cancellation cleanup.
    writer: Option<File>,
    attributes: Attributes,
    staging: Staging,
}
impl Output {
    pub(super) fn new(parent: &Path, suffix: &str) -> Result<Self> {
        // Retain the distinction between a missing directory and denied access.
        if !parent.metadata()?.is_dir() {
            return Err(Error::PermissionDenied);
        }
        let staging = Staging::new(parent, suffix).map_err(native)?;
        let writer = staging.writer().map_err(native)?;
        // Attribute access alone does not participate in Windows sharing.
        // Include read data so omitting FILE_SHARE_DELETE actually pins the
        // name while the path-only encoder opens and closes its own writer.
        let file = File::options()
            .access_mode(FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0 | FILE_READ_DATA.0)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(staging.path())?;
        if file.metadata()?.len() != 0 || stamp_file(&file)? != stamp_file(&writer)? {
            return Err(Error::Stale);
        }
        Ok(Self {
            writer: Some(writer),
            attributes: Attributes {
                file,
                restore: None,
            },
            staging,
        })
    }

    pub(super) fn writer(&mut self) -> Result<&mut File> {
        self.writer.as_mut().ok_or(Error::Stale)
    }

    /// Only the MF sink needs to open a pathname. The attributes handle
    /// excludes renames throughout, including encoder startup and teardown.
    pub(crate) fn begin_encoder(&mut self) -> &Path {
        self.writer = None;
        self.staging.path()
    }

    pub(crate) fn finalize(&mut self, finish: impl FnOnce() -> Result<()>) -> Result<()> {
        self.attributes.protect()?;
        finish()?;
        // Finalize releases the encoder's own exclusive access. Keep the
        // metadata handle live, then compare the seal across reacquisition.
        let expected = stamp_file(&self.attributes.file)?;
        self.attributes.restore()?;
        let writer = self.staging.writer().map_err(native)?;
        if stamp_file(&writer)? != expected {
            return Err(Error::Stale);
        }
        self.writer = Some(writer);
        Ok(())
    }

    /// The reader and exclusive writer are pinned to the finalized file.
    pub(crate) fn finish_aperture(
        &mut self,
        visible: (u32, u32),
        cancel: &AtomicBool,
    ) -> Result<()> {
        if crate::aperture::encode_size(visible) != visible {
            let writer = self.writer.as_mut().ok_or(Error::Stale)?;
            crate::aperture::finish(&mut self.attributes.file, writer, visible, cancel)?;
        }
        Ok(())
    }

    pub(super) fn publish(
        mut self,
        destination: &Destination,
        cancel: &AtomicBool,
        report: &impl Fn(ExportStage, u64, u64),
    ) -> Result<()> {
        check(cancel)?;
        let writer = self.writer.take().ok_or(Error::Stale)?;
        writer.sync_all()?;
        let len = writer.metadata()?.len();
        if len == 0 {
            return Err(Error::Finalize);
        }
        // No unprotected gap while switching from an exclusive writer to
        // the rename handle. A read guard survives through the lock callback.
        self.attributes.protect()?;
        drop(writer);
        let reader = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(self.staging.path())?;
        let expected = stamp_file(&reader)?;
        if reader.metadata()?.len() != len || stamp_file(&self.attributes.file)? != expected {
            return Err(Error::Stale);
        }
        self.attributes.restore()?;
        drop(self.attributes);
        check(cancel)?;
        let mut commit = self
            .staging
            .lock_with(&destination.path, destination.prior.is_some(), || {
                report(ExportStage::Publishing, 0, 1)
            })
            .map_err(native)?;
        check(cancel)?;
        if stamp_file(commit.source())? != expected
            || commit
                .existing()
                .map(|file| approval_file(file))
                .transpose()?
                != destination.prior
        {
            return Err(Error::Stale);
        }
        drop(reader);
        commit.publish(cancel).map_err(native)?;
        report(ExportStage::Publishing, 1, 1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Format;
    use std::{fs, io::Write, sync::atomic::Ordering};

    #[test]
    fn external_encoder_name_cannot_be_moved_before_it_opens() {
        let dir = tempfile::tempdir().unwrap();
        let mut stage = Output::new(dir.path(), ".tmp.mp4").unwrap();
        let path = stage.begin_encoder().to_owned();
        assert!(fs::rename(&path, dir.path().join("moved")).is_err());
        drop(stage);
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    }

    #[test]
    fn cancellation_before_sync_does_not_leave_a_staging_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = Destination::new(dir.path().join("cancel.mp4"), Format::Mp4, false).unwrap();
        let mut stage = Output::new(dir.path(), ".tmp.mp4").unwrap();
        stage.writer().unwrap().write_all(b"cancelled").unwrap();
        let result = stage.publish(&target, &AtomicBool::new(true), &|_, _, _| unreachable!());
        assert_eq!(result, Err(Error::Cancelled));
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    }

    #[test]
    fn empty_output_is_rejected_without_leaving_a_staging_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = Destination::new(dir.path().join("empty.gif"), Format::Gif, false).unwrap();
        let stage = Output::new(dir.path(), ".tmp.gif").unwrap();
        let result = stage.publish(&target, &AtomicBool::new(false), &|_, _, _| unreachable!());
        assert_eq!(result, Err(Error::Finalize));
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    }

    #[test]
    fn failed_external_finalize_restores_permissions_then_retires() {
        let dir = tempfile::tempdir().unwrap();
        let mut stage = Output::new(dir.path(), ".tmp.mp4").unwrap();
        let path = stage.begin_encoder().to_owned();
        let mut encoder = File::create(&path).unwrap();
        encoder.write_all(&[7; 128]).unwrap();
        let result = stage.finalize(|| {
            // The existing sink drains, then releases its handle. New write
            // opens still fail until the native commit guard takes over.
            encoder.write_all(&[9; 128]).unwrap();
            drop(encoder);
            assert!(File::options().write(true).open(&path).is_err());
            Err(Error::Finalize)
        });
        assert_eq!(result, Err(Error::Finalize));
        drop(stage);
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    }

    #[test]
    fn unsupported_narrow_recording_does_not_disturb_the_destination() {
        let dir = tempfile::tempdir().unwrap();
        let prior = dir.path().join("unchanged.mp4");
        fs::write(&prior, b"unchanged").unwrap();
        let mut stage = Output::new(dir.path(), ".tmp.mp4").unwrap();
        let path = stage.begin_encoder().to_owned();
        let mut sink = File::create(&path).unwrap();
        sink.write_all(&[55; 128]).unwrap();
        stage
            .finalize(|| {
                drop(sink);
                Ok(())
            })
            .unwrap();
        assert_eq!(
            stage.finish_aperture((16, 16), &AtomicBool::new(false)),
            Err(Error::Finalize)
        );
        drop(stage);
        assert!(!path.exists());
        assert_eq!(fs::read(&prior).unwrap(), b"unchanged");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn cancellation_during_locked_publication_preserves_the_old_target() {
        let dir = tempfile::tempdir().unwrap();
        let prior = dir.path().join("old.mp4");
        fs::write(&prior, b"old").unwrap();
        let target = Destination::new(prior.clone(), Format::Mp4, true).unwrap();
        let mut stage = Output::new(dir.path(), ".tmp.mp4").unwrap();
        let path = stage.staging.path().to_owned();
        stage.writer().unwrap().write_all(b"new").unwrap();
        let cancel = AtomicBool::new(false);
        let result = stage.publish(&target, &cancel, &|phase, done, total| {
            assert_eq!((phase, done, total), (ExportStage::Publishing, 0, 1));
            assert!(File::options().write(true).open(&path).is_err());
            assert!(fs::rename(&path, dir.path().join("other")).is_err());
            cancel.store(true, Ordering::Release);
        });
        assert_eq!(result, Err(Error::Cancelled));
        assert_eq!(fs::read(prior).unwrap(), b"old");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
