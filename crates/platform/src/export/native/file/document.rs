//! Bounded read-modify-replace for application-owned records. This never
//! follows a link, truncates a destination or reuses an approved path alone.
use super::*;
use std::{fs, io::Read, sync::atomic::AtomicBool};

fn read(file: &mut File, limit: usize) -> Result<(FileIdentity, Vec<u8>), Error> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is borrowed and the output has the Win32 layout.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(classify(io::Error::last_os_error()));
    }
    if info.nNumberOfLinks != 1 {
        return Err(Error::Permission);
    }
    let identity = FileIdentity::read(file)?;
    let len = file.metadata().map_err(classify)?.len();
    if len > limit as u64 {
        return Err(Error::InvalidData);
    }
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(classify)?;
    if bytes.len() != len as usize {
        return Err(Error::Conflict);
    }
    Ok((identity, bytes))
}

/// Run on a blocking worker. The directory must be the selected application
/// profile and its parent must already exist. The callback rejects malformed
/// documents by returning None. A concurrent modification aborts publication.
pub fn update_document(
    root: &Path,
    name: &str,
    limit: usize,
    update: impl FnOnce(Option<&[u8]>) -> Option<Vec<u8>>,
) -> Result<(), Error> {
    if !root.is_absolute()
        || !matches!(limit, 1..=1048576)
        || !(1..=96).contains(&name.len())
        || name.starts_with('.')
        || name.ends_with('.')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err(Error::InvalidData);
    }
    match fs::create_dir(root) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(classify(e)),
    }
    let pending = Staging::new(root, ".part")?;
    let path = root.join(name);
    let original = match OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&path)
    {
        Ok(mut source) => Some(read(&mut source, limit)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(classify(e)),
    };
    let next = update(original.as_ref().map(|(_, bytes)| bytes.as_slice()))
        .filter(|bytes| !bytes.is_empty() && bytes.len() <= limit)
        .ok_or(Error::InvalidData)?;
    let mut writer = pending.writer()?;
    writer.write_all(&next).map_err(classify)?;
    writer.sync_all().map_err(classify)?;
    drop(writer);
    let mut commit = pending.lock(&path, original.is_some())?;
    if let Some(expected) = original
        && read(commit.existing().ok_or(Error::Conflict)?, limit)? != expected
    {
        return Err(Error::Conflict);
    }
    if read(commit.source(), limit)?.1 != next {
        return Err(Error::Conflict);
    }
    commit.publish(&AtomicBool::new(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    fn sample() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("profile");
        (dir, root)
    }
    #[test]
    fn update_uses_a_single_regular_file_and_rechecks_the_same_bytes() {
        let (dir, root) = sample();
        let name = "sample-1.log";
        let path = root.join(name);
        update_document(&root, name, 12, |old| {
            assert!(old.is_none());
            Some(b"first".to_vec())
        })
        .unwrap();
        update_document(&root, name, 12, |old| {
            Some([old.unwrap(), b"-two"].concat())
        })
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"first-two");
        assert_eq!(
            update_document(&root, name, 12, |old| {
                fs::write(&path, b"different").unwrap();
                Some(old.unwrap().to_vec())
            }),
            Err(Error::Conflict)
        );
        assert_eq!(fs::read(&path).unwrap(), b"different");
        let held = dir.path().join("held");
        assert_eq!(
            update_document(&root, name, 12, |old| {
                fs::rename(&path, &held).unwrap();
                fs::write(&path, old.unwrap()).unwrap();
                Some(b"replacement".to_vec())
            }),
            Err(Error::Conflict)
        );
        assert_eq!(fs::read(&path).unwrap(), b"different");
        let alias = dir.path().join("alias");
        fs::hard_link(&path, &alias).unwrap();
        assert_eq!(
            update_document(&root, name, 12, |_| panic!()),
            Err(Error::Permission)
        );
        assert_eq!(fs::read(&alias).unwrap(), b"different");
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    }
    #[test]
    fn refuses_oversize_and_preserves_unrecognized_or_late_files() {
        let (_dir, root) = sample();
        let name = "sample-2.log";
        let path = root.join(name);
        for n in ["", "..", "..\\log", "escape/log", "record:fork", "end."] {
            assert_eq!(
                update_document(&root, n, 12, |_| panic!()),
                Err(Error::InvalidData)
            );
        }
        assert!(!root.exists());
        assert_eq!(
            update_document(&root, name, 4, |_| Some(vec![0; 5])),
            Err(Error::InvalidData)
        );
        assert!(!path.exists());
        assert!(
            update_document(&root, name, 12, |_| {
                fs::write(&path, b"other").unwrap();
                Some(vec![1])
            })
            .is_err()
        );
        assert_eq!(
            update_document(&root, name, 4, |_| panic!()),
            Err(Error::InvalidData)
        );
        assert_eq!(
            update_document(&root, name, 12, |_| None),
            Err(Error::InvalidData)
        );
        assert_eq!(fs::read(&path).unwrap(), b"other");
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    }
}
