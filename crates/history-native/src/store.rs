//! The cleartext exists only in bounded memory. Both the previous file and
//! the staged file contain ciphertext, never ordinary configuration records.
use crate::{Error, Result};
use lexift_history::clipboard::{History, MAX_ENTRY_BYTES, MAX_LIMIT, MAX_TOTAL_BYTES};
#[cfg(windows)]
use lexift_platform::export::{self, FileIdentity, Staging};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
#[cfg(not(windows))]
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

const FILENAME: &str = "clipboard-history.dat";
const MAX_FILE: usize = MAX_TOTAL_BYTES + 65536;
const MAGIC: &[u8] = b"LexiftNext:history\x01";
const INNER: &[u8] = b"LXNH\x01";

/// File name, envelope prefix and whole-file cap for matching Lexift Next's
/// archive in an authorized installation directory. No storage is opened.
pub const fn archive_layout() -> (&'static str, &'static [u8], usize) {
    (FILENAME, MAGIC, MAX_FILE)
}

fn encode(history: &History) -> Result<Zeroizing<Vec<u8>>> {
    if history.entries().len() > usize::from(MAX_LIMIT) || history.bytes() > MAX_TOTAL_BYTES {
        return Err(Error::TooLarge);
    }
    let mut bytes = Zeroizing::new(Vec::new());
    bytes
        .try_reserve_exact(INNER.len() + 2 + history.entries().len() * 12 + history.bytes())
        .map_err(|_| Error::TooLarge)?;
    bytes.extend_from_slice(INNER);
    bytes.extend_from_slice(&(history.entries().len() as u16).to_le_bytes());
    for entry in history.entries() {
        bytes.extend_from_slice(&entry.id().value().to_le_bytes());
        bytes.extend_from_slice(&(entry.text().len() as u32).to_le_bytes());
        bytes.extend_from_slice(entry.text().as_bytes());
    }
    Ok(bytes)
}

fn decode(data: &[u8]) -> Result<History> {
    fn read<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N]> {
        let chunk = bytes.split_off(..N).ok_or(Error::Corrupt)?;
        chunk.try_into().map_err(|_| Error::Corrupt)
    }
    let mut bytes = data.strip_prefix(INNER).ok_or(Error::Corrupt)?;
    let count = u16::from_le_bytes(read(&mut bytes)?);
    if count > MAX_LIMIT {
        return Err(Error::Corrupt);
    }
    let mut rows = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let id = u64::from_le_bytes(read(&mut bytes)?);
        let n = u32::from_le_bytes(read(&mut bytes)?) as usize;
        if n == 0 || n > MAX_ENTRY_BYTES {
            return Err(Error::Corrupt);
        }
        let raw = bytes.split_off(..n).ok_or(Error::Corrupt)?;
        let text = str::from_utf8(raw).map_err(|_| Error::Corrupt)?;
        rows.push((id, text));
    }
    if !bytes.is_empty() {
        return Err(Error::Corrupt);
    }
    History::restore(rows).map_err(|_| Error::Corrupt)
}

#[cfg(windows)]
fn crypt(data: &[u8], seal: bool) -> Result<Zeroizing<Vec<u8>>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    use zeroize::Zeroize;
    if data.len() > MAX_FILE || data.is_empty() {
        return Err(Error::Corrupt);
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let domain = CRYPT_INTEGER_BLOB {
        cbData: MAGIC.len() as u32,
        pbData: MAGIC.as_ptr().cast_mut(),
    };
    struct Local(CRYPT_INTEGER_BLOB);
    impl Drop for Local {
        fn drop(&mut self) {
            if !self.0.pbData.is_null() {
                // SAFETY: Owned DPAPI allocation, exactly cbData bytes long.
                unsafe {
                    std::slice::from_raw_parts_mut(self.0.pbData, self.0.cbData as usize).zeroize();
                    LocalFree(self.0.pbData.cast());
                }
            }
        }
    }
    let mut output = Local(CRYPT_INTEGER_BLOB::default());
    // SAFETY: Both input blobs are borrowed for this call. No UI prompt,
    // machine scope, user description or external key is permitted.
    let ok = unsafe {
        if seal {
            CryptProtectData(
                &input,
                null(),
                &domain,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output.0,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &domain,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output.0,
            )
        }
    };
    if ok == 0 || output.0.pbData.is_null() || !(1..=MAX_FILE).contains(&(output.0.cbData as usize))
    {
        return Err(if seal { Error::Storage } else { Error::Corrupt });
    }
    // SAFETY: Live allocation validated above, copied before the guard drops.
    let view = unsafe { std::slice::from_raw_parts(output.0.pbData, output.0.cbData as usize) };
    Ok(Zeroizing::new(view.to_vec()))
}
#[cfg(not(windows))]
fn crypt(_: &[u8], _: bool) -> Result<Zeroizing<Vec<u8>>> {
    Err(Error::Unavailable)
}

fn seal(history: &History) -> Result<Vec<u8>> {
    let data = crypt(&encode(history)?, true)?;
    let size = MAGIC.len() + 4 + data.len();
    if size > MAX_FILE {
        return Err(Error::TooLarge);
    }
    let mut envelope = Vec::with_capacity(size);
    envelope.extend_from_slice(MAGIC);
    envelope.extend_from_slice(&(data.len() as u32).to_le_bytes());
    envelope.extend_from_slice(&data);
    Ok(envelope)
}
fn unseal(bytes: &[u8]) -> Result<History> {
    let body = bytes.strip_prefix(MAGIC).ok_or(Error::Corrupt)?;
    let (size, data) = body.split_first_chunk::<4>().ok_or(Error::Corrupt)?;
    if u32::from_le_bytes(*size) as usize != data.len() {
        return Err(Error::Corrupt);
    }
    decode(&crypt(data, false)?)
}

#[derive(Eq, PartialEq)]
enum Stamp {
    Missing,
    Exact {
        digest: [u8; 32],
        #[cfg(windows)]
        identity: FileIdentity,
    },
    Oversized {
        bytes: u64,
        changed: SystemTime,
        #[cfg(windows)]
        identity: FileIdentity,
    },
}
struct FileState {
    stamp: Stamp,
    contents: Option<Vec<u8>>,
}

fn plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}

fn check_directory(path: &Path) -> Result<()> {
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return Err(Error::Storage);
    }
    for parent in path.ancestors() {
        match fs::symlink_metadata(parent) {
            Ok(m) if m.is_dir() && plain(&m) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            _ => return Err(Error::Storage),
        }
    }
    Ok(())
}

fn read(path: &Path) -> Result<FileState> {
    check_directory(path.parent().ok_or(Error::Storage)?)?;
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Ok(FileState {
                stamp: Stamp::Missing,
                contents: None,
            });
        }
        Ok(m) if m.is_file() && plain(&m) => {}
        _ => return Err(Error::Storage),
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let mut file = options.open(path).map_err(|_| Error::Storage)?;
    inspect(&mut file, true)
}

// Retain ciphertext for the initial open only. Publication compares locked
// files with the approved version in bounded chunks, without decrypting them.
fn inspect(file: &mut File, keep: bool) -> Result<FileState> {
    let meta = file.metadata().map_err(|_| Error::Storage)?;
    if !meta.is_file() || !plain(&meta) {
        return Err(Error::Storage);
    }
    if meta.len() > MAX_FILE as u64 {
        return Ok(FileState {
            stamp: Stamp::Oversized {
                bytes: meta.len(),
                changed: meta.modified().map_err(|_| Error::Storage)?,
                #[cfg(windows)]
                identity: FileIdentity::read(file).map_err(storage_error)?,
            },
            contents: None,
        });
    }
    let mut remaining = meta.len() as usize;
    let mut contents = keep.then(|| Vec::with_capacity(remaining));
    let mut digest = Sha256::new();
    let mut buffer = [0; 16 * 1024];
    while remaining != 0 {
        let n = remaining.min(buffer.len());
        let chunk = &mut buffer[..n];
        file.read_exact(chunk).map_err(|_| Error::Storage)?;
        digest.update(&*chunk);
        if let Some(data) = &mut contents {
            data.extend_from_slice(chunk);
        }
        remaining -= n;
    }
    if file.metadata().map_err(|_| Error::Storage)?.len() != meta.len() {
        return Err(Error::Changed);
    }
    Ok(FileState {
        stamp: Stamp::Exact {
            digest: digest.finalize().into(),
            #[cfg(windows)]
            identity: FileIdentity::read(file).map_err(storage_error)?,
        },
        contents,
    })
}

#[cfg(windows)]
fn storage_error(error: export::Error) -> Error {
    match error {
        export::Error::Conflict => Error::Changed,
        _ => Error::Storage,
    }
}

#[cfg(windows)]
fn publish_windows(
    path: &Path,
    loaded: &Stamp,
    bytes: &[u8],
    before_lock: impl FnOnce(&Path),
) -> Result<Stamp> {
    let stage =
        Staging::new(path.parent().ok_or(Error::Storage)?, ".part").map_err(storage_error)?;
    {
        let mut writer = stage.writer().map_err(storage_error)?;
        writer
            .write_all(bytes)
            .and_then(|_| writer.sync_all())
            .map_err(|_| Error::Storage)?;
    }
    before_lock(stage.path());
    let mut publication = stage
        .lock(path, *loaded != Stamp::Missing)
        .map_err(storage_error)?;
    if let Some(previous) = publication.existing()
        && inspect(previous, false)?.stamp != *loaded
    {
        return Err(Error::Changed);
    }
    let source = publication.source();
    let digest = Sha256::digest(bytes).into();
    let identity = FileIdentity::read(source).map_err(storage_error)?;
    if inspect(source, false)?.stamp != (Stamp::Exact { digest, identity }) {
        return Err(Error::Changed);
    }
    let committed = publication
        .publish_retained(&std::sync::atomic::AtomicBool::new(false))
        .map_err(storage_error)?;
    Ok(Stamp::Exact {
        digest,
        identity: FileIdentity::read(&committed).unwrap_or(identity),
    })
}

pub(super) struct Store {
    path: PathBuf,
    loaded: Stamp,
    blocked: bool,
}
impl Store {
    pub(super) fn open(directory: PathBuf) -> Result<(Self, History)> {
        let path = directory.join(FILENAME);
        let FileState { stamp, contents } = read(&path)?;
        let history = match &stamp {
            Stamp::Missing => Ok(History::default()),
            Stamp::Oversized { .. } => Err(Error::Corrupt),
            Stamp::Exact { .. } => unseal(contents.as_deref().ok_or(Error::Corrupt)?),
        };
        let blocked = history.is_err();
        Ok((
            Self {
                path,
                loaded: stamp,
                blocked,
            },
            history.unwrap_or_default(),
        ))
    }
    pub(super) fn blocked(&self) -> bool {
        self.blocked
    }
    pub(super) fn save(&mut self, history: &History) -> Result<()> {
        if self.blocked {
            return Err(Error::Corrupt);
        }
        self.publish(seal(history)?)
    }
    /// Called only for an explicit, confirmed clear. A corrupted original
    /// remains completely untouched until a fresh encrypted empty file exists.
    pub(super) fn clear(&mut self) -> Result<()> {
        self.publish(seal(&History::default())?)?;
        self.blocked = false;
        Ok(())
    }
    fn publish(&mut self, bytes: Vec<u8>) -> Result<()> {
        static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = WRITER.lock().unwrap_or_else(|e| e.into_inner());
        let directory = self.path.parent().ok_or(Error::Storage)?;
        check_directory(directory)?;
        fs::create_dir_all(directory).map_err(|_| Error::Storage)?;
        check_directory(directory)?;
        #[cfg(windows)]
        {
            self.loaded = publish_windows(&self.path, &self.loaded, &bytes, |_| {})?;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            self.publish_portable(&bytes)
        }
    }

    #[cfg(not(windows))]
    fn publish_portable(&mut self, bytes: &[u8]) -> Result<()> {
        let directory = self.path.parent().ok_or(Error::Storage)?;
        let mut temp = NamedTempFile::new_in(directory).map_err(|_| Error::Storage)?;
        temp.write_all(bytes)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| Error::Storage)?;
        if read(&self.path)?.stamp != self.loaded {
            return Err(Error::Changed);
        }
        if self.loaded == Stamp::Missing {
            temp.persist_noclobber(&self.path).map_err(|e| {
                if e.error.kind() == ErrorKind::AlreadyExists {
                    Error::Changed
                } else {
                    Error::Storage
                }
            })?;
        } else {
            temp.persist(&self.path).map_err(|_| Error::Storage)?;
        }
        self.loaded = Stamp::Exact {
            digest: Sha256::digest(bytes).into(),
        };
        Ok(())
    }
}

#[cfg(all(windows, test))]
mod publication_tests {
    use super::*;

    #[test]
    fn staged_ciphertext_must_match_the_sealed_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join(FILENAME);
        let bytes = seal(&History::default()).unwrap();
        let result = publish_windows(&target, &Stamp::Missing, &bytes, |part| {
            let mut damaged = bytes.clone();
            let last = damaged.len() - 1;
            damaged[last] ^= 1;
            fs::write(part, damaged).unwrap();
        });
        assert!(matches!(result, Err(Error::Changed)));
        assert_eq!(directory.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn a_replaced_temporary_path_is_neither_published_nor_deleted() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join(FILENAME);
        let other = directory.path().join("other");
        let bytes = seal(&History::default()).unwrap();
        let mut replaced = None;
        let result = publish_windows(&target, &Stamp::Missing, &bytes, |part| {
            fs::rename(part, &other).unwrap();
            fs::write(part, b"external").unwrap();
            replaced = Some(part.to_owned());
        });
        assert!(matches!(result, Err(Error::Changed)));
        assert!(!target.exists());
        assert!(fs::read(other).unwrap() == bytes);
        assert!(fs::read(replaced.unwrap()).unwrap() == b"external");
    }

    #[test]
    fn a_new_target_after_preflight_is_never_overwritten() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join(FILENAME);
        let bytes = seal(&History::default()).unwrap();
        let result = publish_windows(&target, &Stamp::Missing, &bytes, |_| {
            fs::write(&target, b"other").unwrap();
        });
        assert!(matches!(result, Err(Error::Changed)));
        assert!(fs::read(target).unwrap() == b"other");
        assert_eq!(directory.path().read_dir().unwrap().count(), 1);
    }
}
