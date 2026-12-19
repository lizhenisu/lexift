//! The cleartext exists only in bounded memory. Both the previous file and
//! the staged file contain ciphertext, never ordinary configuration records.
use crate::{Error, Result};
use lexift_history::clipboard::{History, MAX_ENTRY_BYTES, MAX_LIMIT, MAX_TOTAL_BYTES};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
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
    Exact([u8; 32]),
    Oversized(u64, SystemTime),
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
    let file = File::open(path).map_err(|_| Error::Storage)?;
    let meta = file.metadata().map_err(|_| Error::Storage)?;
    if !meta.is_file() || !plain(&meta) {
        return Err(Error::Storage);
    }
    if meta.len() > MAX_FILE as u64 {
        return Ok(FileState {
            stamp: Stamp::Oversized(meta.len(), meta.modified().map_err(|_| Error::Storage)?),
            contents: None,
        });
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_FILE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Storage)?;
    if bytes.len() as u64 != meta.len() {
        return Err(Error::Changed);
    }
    Ok(FileState {
        stamp: Stamp::Exact(Sha256::digest(&bytes).into()),
        contents: Some(bytes),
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
            Stamp::Oversized(..) => Err(Error::Corrupt),
            Stamp::Exact(_) => unseal(contents.as_deref().ok_or(Error::Corrupt)?),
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
        let mut temp = NamedTempFile::new_in(directory).map_err(|_| Error::Storage)?;
        temp.write_all(&bytes)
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
        self.loaded = Stamp::Exact(Sha256::digest(&bytes).into());
        Ok(())
    }
}
