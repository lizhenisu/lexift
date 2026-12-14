//! Versioned file destinations and two-step, same-directory publication.
use crate::{
    Error, Image, ImageFormat, MAX_ENCODED_BYTES, Result, check, encode, screenshot_save_filename,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::SystemTime,
};
const CHUNK: usize = 64 * 1024;
static TEMP_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: SystemTime,
    digest: [u8; 32],
}

fn read_checked(
    file: &mut File,
    mut pixels: Option<&mut Vec<u8>>,
    cancel: &AtomicBool,
) -> Result<Stamp> {
    check(cancel)?;
    let before = file.metadata().map_err(|_| Error::Read)?;
    if !before.is_file() {
        return Err(Error::InvalidSource);
    }
    if before.len() > MAX_ENCODED_BYTES as u64 {
        return Err(Error::TooLarge);
    }
    if let Some(out) = &mut pixels {
        out.try_reserve_exact(before.len() as usize)
            .map_err(|_| Error::OutOfMemory)?;
    }
    let mut hasher = Sha256::new();
    let mut buf = vec![0; CHUNK];
    let mut size = 0;
    loop {
        check(cancel)?;
        let n = file.read(&mut buf).map_err(|_| Error::Read)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > before.len() {
            return Err(Error::Conflict);
        }
        hasher.update(&buf[..n]);
        if let Some(out) = &mut pixels {
            out.extend_from_slice(&buf[..n]);
        }
    }
    let after = file.metadata().map_err(|_| Error::Read)?;
    let modified = before.modified().map_err(|_| Error::Read)?;
    if size != before.len() || size != after.len() || after.modified().ok() != Some(modified) {
        return Err(Error::Conflict);
    }
    Ok(Stamp {
        size,
        modified,
        digest: hasher.finalize().into(),
    })
}
fn current(path: &Path, cancel: &AtomicBool) -> Result<Option<Stamp>> {
    check(cancel)?;
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => Err(Error::Conflict),
        Ok(_) => read_checked(
            &mut File::open(path).map_err(|_| Error::Read)?,
            None,
            cancel,
        )
        .map(Some),
        Err(_) => Err(Error::Read),
    }
}

fn normalized(path: &Path, format: ImageFormat) -> Result<PathBuf> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::InvalidName)?;
    let name = screenshot_save_filename(name, format).ok_or(Error::InvalidName)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let folder = parent.canonicalize().map_err(|_| Error::Write)?;
    if !folder.is_dir() {
        return Err(Error::Write);
    }
    Ok(folder.join(name))
}

pub(crate) fn load(path: &Path, cancel: &AtomicBool) -> Result<(Image, Option<SaveTarget>)> {
    check(cancel)?;
    if !fs::metadata(path).is_ok_and(|meta| meta.is_file()) {
        return Err(Error::Read);
    }
    let mut file = File::open(path).map_err(|_| Error::Read)?;
    let mut bytes = Vec::new();
    let version = read_checked(&mut file, Some(&mut bytes), cancel)?;
    let (image, format) = crate::codec::decode_format(&bytes, cancel)?;
    // A renamed file can still be opened, but it needs Save As to avoid
    // publishing an encoding that does not match its extension.
    let target = path
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|name| ImageFormat::from_name(name) == Some(format))
        .and_then(|_| normalized(path, format).ok())
        .filter(|p| p.file_name() == path.file_name())
        .filter(|p| fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_file()))
        .map(|path| SaveTarget {
            path,
            format,
            expected: Some(version),
        });
    Ok((image, target))
}

/// Retain the version at the time of an explicit overwrite decision.
/// There is no Debug implementation, so the destination cannot reach a log.
#[derive(Clone)]
pub struct SaveTarget {
    path: PathBuf,
    format: ImageFormat,
    expected: Option<Stamp>,
}
impl SaveTarget {
    pub fn new_file(path: impl AsRef<Path>, format: ImageFormat) -> Result<Self> {
        let path = normalized(path.as_ref(), format)?;
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self {
                path,
                format,
                expected: None,
            }),
            Err(_) => Err(Error::Write),
            Ok(_) => Err(Error::Conflict),
        }
    }
    pub fn confirmed(
        path: impl AsRef<Path>,
        format: ImageFormat,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        check(cancel)?;
        let path = normalized(path.as_ref(), format)?;
        let expected = current(&path, cancel)?;
        Ok(Self {
            path,
            format,
            expected,
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn format(&self) -> ImageFormat {
        self.format
    }
    pub fn is_replace(&self) -> bool {
        self.expected.is_some()
    }
    pub fn prepare(&self, image: &Image, cancel: &AtomicBool) -> Result<PreparedSave> {
        let bytes = encode(image, self.format, cancel)?;
        let (mut file, temp) = Temp::create(self.path.parent().ok_or(Error::Write)?)?;
        let mut hasher = Sha256::new();
        for chunk in bytes.chunks(CHUNK) {
            check(cancel)?;
            file.write_all(chunk).map_err(|_| Error::Write)?;
            hasher.update(chunk);
        }
        file.sync_all().map_err(|_| Error::Write)?;
        drop(file);
        let version = Stamp {
            size: bytes.len() as u64,
            modified: fs::metadata(&temp.path)
                .and_then(|meta| meta.modified())
                .map_err(|_| Error::Write)?,
            digest: hasher.finalize().into(),
        };
        check(cancel)?;
        Ok(PreparedSave {
            temp,
            target: self.clone(),
            version,
        })
    }
    pub fn save(&self, image: &Image, cancel: &AtomicBool) -> Result<SaveTarget> {
        self.prepare(image, cancel)?.publish(cancel)
    }
}
struct Temp {
    path: PathBuf,
    active: bool,
}
impl Temp {
    fn create(parent: &Path) -> Result<(File, Self)> {
        for _ in 0..64 {
            let index = TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(
                ".lexift-next-{}-{index:016x}.part",
                std::process::id()
            ));
            match File::create_new(&path) {
                Ok(file) => return Ok((file, Self { path, active: true })),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(Error::Write),
            }
        }
        Err(Error::Busy)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        if self.active && fs::symlink_metadata(&self.path).is_ok_and(|m| m.file_type().is_file()) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// A prepared file is not visible under its destination name. Dropping it,
/// including on loss of the owning window, discards the temporary output.
pub struct PreparedSave {
    temp: Temp,
    target: SaveTarget,
    version: Stamp,
}
impl PreparedSave {
    pub fn publish(mut self, cancel: &AtomicBool) -> Result<SaveTarget> {
        check(cancel)?;
        if current(&self.temp.path, cancel)?.as_ref() != Some(&self.version) {
            return Err(Error::Conflict);
        }
        let path = &self.target.path;
        if let Some(expected) = self.target.expected.as_ref() {
            // Serialize cooperating writers and refuse an old dialog result
            // after another program has changed the destination.
            let mut file = File::open(path).map_err(|_| Error::Conflict)?;
            file.try_lock().map_err(|_| Error::Busy)?;
            if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
                || read_checked(&mut file, None, cancel)? != *expected
            {
                return Err(Error::Conflict);
            }
            check(cancel)?;
            fs::rename(&self.temp.path, path).map_err(|_| Error::Write)?;
            self.temp.active = false;
        } else {
            // A hard link creates a new directory entry without a destructive
            // check-then-rename race. Unsupported filesystems fail closed.
            check(cancel)?;
            fs::hard_link(&self.temp.path, path).map_err(|e| {
                if e.kind() == ErrorKind::AlreadyExists {
                    Error::Conflict
                } else {
                    Error::Write
                }
            })?;
        }
        self.target.expected = Some(self.version);
        Ok(self.target)
    }
}
