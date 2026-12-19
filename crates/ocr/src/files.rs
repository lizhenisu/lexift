//! Operate on the dedicated application root and exact catalog names only.
//! Never recurse into installed directories, follow links or remove a foreign file.
use crate::{
    Error, Pack, Resource, Resources, Result, Status, cancelled,
    manifest::{Entry, Manifest},
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path},
    sync::atomic::AtomicBool,
    time::SystemTime,
};

pub(crate) const MARKER: &str = "pending-removal";
pub(crate) const INTENT: &[u8] = b"LexiftNext.OCR/v1+korean-v1\n";
const BUFFER: usize = 65536;

pub(crate) fn io_error(_: io::Error) -> Error {
    Error::Storage
}

fn link(info: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if info.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    info.file_type().is_symlink()
}

/// None means absent. Broken links must never be mistaken for an empty slot.
fn stat(path: &Path, dir: bool) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !link(&meta) && if dir { meta.is_dir() } else { meta.is_file() } => {
            Ok(Some(meta))
        }
        Ok(_) => Err(Error::UnsafePath),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Error::Storage),
    }
}

pub(crate) fn root_ok(root: &Path) -> Result<bool> {
    if !root.is_absolute()
        || root.file_name().is_none()
        || root
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(Error::UnsafePath);
    }
    // A caller supplies a dedicated data directory. Check every existing
    // ancestor before creating any missing component.
    for part in root.ancestors() {
        if !part.as_os_str().is_empty() {
            stat(part, true)?;
        }
    }
    Ok(stat(root, true)?.is_some())
}

pub(crate) fn ensure_root(root: &Path) -> Result<()> {
    if !root_ok(root)? {
        fs::create_dir_all(root).map_err(io_error)?;
        if !root_ok(root)? {
            return Err(Error::Storage);
        }
    }
    Ok(())
}

/// Keep the verified directory entry stable while operating on known
/// children. A junction substituted between metadata and open is refused
/// by the handle-level check. Do not request directory delete access.
pub(crate) fn protect(path: &Path) -> Result<Option<File>> {
    stat(path, true)?.ok_or(Error::Storage)?;
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY,
            FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        let dir = OpenOptions::new()
            // A metadata-only handle would not prevent a directory rename.
            .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(io_error)?;
        let info = dir.metadata().map_err(io_error)?;
        if !info.is_dir() || link(&info) {
            return Err(Error::UnsafePath);
        }
        Ok(Some(dir))
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    Ok(None)
}

pub(crate) fn pending(root: &Path) -> Result<bool> {
    let path = root.join(MARKER);
    let Some(info) = stat(&path, false)? else {
        return Ok(false);
    };
    if info.len() != INTENT.len() as u64 {
        return Err(Error::UnsafePath);
    }
    let mut bytes = [0; INTENT.len()];
    open(&path)?.read_exact(&mut bytes).map_err(io_error)?;
    if bytes != INTENT {
        return Err(Error::UnsafePath);
    }
    Ok(true)
}
pub(crate) fn mark(root: &Path) -> Result<()> {
    ensure_root(root)?;
    let _guard = protect(root)?;
    if pending(root)? {
        return Ok(());
    }
    let mut draft = tempfile::NamedTempFile::new_in(root).map_err(io_error)?;
    draft.write_all(INTENT).map_err(io_error)?;
    draft.as_file().sync_all().map_err(io_error)?;
    draft
        .persist_noclobber(root.join(MARKER))
        .map_err(|_| Error::Storage)?;
    Ok(())
}

pub(crate) fn open(path: &Path) -> Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ and FILE_FLAG_OPEN_REPARSE_POINT. Also deny
        // replacement while the executable payload is being verified.
        opts.share_mode(1).custom_flags(0x0020_0000);
    }
    stat(path, false)?.ok_or(Error::Storage)?;
    let file = opts.open(path).map_err(io_error)?;
    let info = file.metadata().map_err(io_error)?;
    if !info.is_file() || link(&info) {
        return Err(Error::UnsafePath);
    }
    Ok(file)
}

pub(crate) fn matches(blob: &mut File, entry: &Entry, cancel: &AtomicBool) -> Result<()> {
    if blob.metadata().map_err(io_error)?.len() != entry.bytes {
        return Err(Error::Integrity);
    }
    let mut hash = Sha256::new();
    let mut buffer = [0; BUFFER];
    let mut count = 0;
    loop {
        cancelled(cancel)?;
        let n = blob.read(&mut buffer).map_err(io_error)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > entry.bytes {
            return Err(Error::Integrity);
        }
        hash.update(&buffer[..n]);
    }
    if count != entry.bytes || format!("{:x}", hash.finalize()) != entry.sha256 {
        return Err(Error::Integrity);
    }
    Ok(())
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) fn model(root: &Path, pack: Pack, name: &str, cancel: &AtomicBool) -> Result<Vec<u8>> {
    let m = pack.manifest();
    let entry = m.entry(name)?;
    let folder = root.join(pack.version());
    stat(&folder, true)?.ok_or(Error::Storage)?;
    let mut f = open(&folder.join(name))?;
    if f.metadata().map_err(io_error)?.len() != entry.bytes {
        return Err(Error::Integrity);
    }
    let mut body = Vec::with_capacity(entry.bytes as usize);
    let mut buffer = [0; BUFFER];
    while body.len() < entry.bytes as usize {
        cancelled(cancel)?;
        let n = f.read(&mut buffer).map_err(io_error)?;
        if n == 0 || n + body.len() > entry.bytes as usize {
            return Err(Error::Integrity);
        }
        body.extend_from_slice(&buffer[..n]);
    }
    if format!("{:x}", Sha256::digest(&body)) != entry.sha256 {
        return Err(Error::Integrity);
    }
    Ok(body)
}

/// Refuse unknown content even when the expected payload itself validates.
/// A fresh install cannot activate or delete a different bundle's files.
pub(crate) fn owned(folder: &Path, manifest: &Manifest) -> Result<bool> {
    if stat(folder, true)?.is_none() {
        return Ok(false);
    }
    for item in fs::read_dir(folder).map_err(io_error)? {
        let entry = item.map_err(io_error)?;
        let name = entry.file_name();
        if !manifest
            .files
            .iter()
            .any(|e| name == std::ffi::OsStr::new(&e.name))
        {
            return Err(Error::UnsafePath);
        }
        stat(&entry.path(), false)?.ok_or(Error::Storage)?;
    }
    Ok(true)
}

pub(crate) fn erase(folder: &Path, m: &Manifest) -> Result<()> {
    let _parent = protect(folder.parent().ok_or(Error::UnsafePath)?)?;
    if !owned(folder, m)? {
        return Ok(());
    }
    let checked = protect(folder)?;
    for e in &m.files {
        let path = folder.join(&e.name);
        if stat(&path, false)?.is_some() {
            fs::remove_file(path).map_err(io_error)?;
        }
    }
    drop(checked);
    fs::remove_dir(folder).map_err(io_error)
}

pub(crate) fn cleanup(root: &Path) -> Result<()> {
    if !root_ok(root)? || !pending(root)? {
        return Ok(());
    }
    let _guard = protect(root)?;
    for pack in [Pack::Base, Pack::Korean] {
        owned(&root.join(pack.version()), pack.manifest())?;
    }
    for pack in [Pack::Base, Pack::Korean] {
        erase(&root.join(pack.version()), pack.manifest())?;
    }
    if !pending(root)? {
        return Err(Error::Storage);
    }
    fs::remove_file(root.join(MARKER)).map_err(io_error)
}

#[derive(PartialEq, Eq)]
struct Signature {
    bytes: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
}

type Stamp = Vec<Option<Signature>>;
fn signatures(folder: &Path, manifest: &Manifest) -> Result<Stamp> {
    let stamp = |m: Metadata| -> Result<Signature> {
        Ok(Signature {
            bytes: m.len(),
            modified: m.modified().map_err(io_error)?,
            created: m.created().ok(),
        })
    };
    let mut out = Vec::with_capacity(manifest.files.len() + 1);
    out.push(stat(folder, true)?.map(stamp).transpose()?);
    out.resize_with(manifest.files.len() + 1, || None);
    if out[0].is_none() {
        return Ok(out);
    }
    // On Windows the directory scan already supplies metadata. Keep the
    // allowlist check and refuse duplicate or redirected entries in-place.
    for file in fs::read_dir(folder).map_err(io_error)? {
        let file = file.map_err(io_error)?;
        let name = file.file_name();
        let pos = manifest
            .files
            .iter()
            .position(|f| name == std::ffi::OsStr::new(&f.name))
            .ok_or(Error::UnsafePath)?
            + 1;
        let info = file.metadata().map_err(io_error)?;
        if !info.is_file() || link(&info) || out[pos].is_some() {
            return Err(Error::UnsafePath);
        }
        out[pos] = Some(stamp(info)?);
    }
    Ok(out)
}

pub(crate) struct Inspection {
    stamps: [Stamp; 2],
    pub report: Resources,
}

fn resource(kind: Pack, stamp: &Stamp) -> Result<Resource> {
    let installed_bytes = stamp
        .iter()
        .skip(1)
        .flatten()
        .try_fold(0u64, |acc, s| acc.checked_add(s.bytes))
        .ok_or(Error::Integrity)?;
    Ok(Resource {
        version: kind.version(),
        download_bytes: kind.download_bytes(),
        installed_bytes,
        status: if stamp[0].is_some() {
            Status::Damaged
        } else {
            Status::Missing
        },
    })
}

pub(crate) fn verify(folder: &Path, manifest: &Manifest, cancel: &AtomicBool) -> Result<bool> {
    for entry in &manifest.files {
        cancelled(cancel)?;
        if stat(&folder.join(&entry.name), false)?.is_none() {
            return Ok(false);
        }
        let mut file = open(&folder.join(&entry.name))?;
        match matches(&mut file, entry, cancel) {
            Ok(()) => {}
            Err(Error::Integrity) => return Ok(false),
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

fn snapshot(root: &Path) -> Result<[Stamp; 2]> {
    let one = |kind: Pack| {
        let dir = root.join(kind.version());
        signatures(&dir, kind.manifest())
    };
    Ok([one(Pack::Base)?, one(Pack::Korean)?])
}

pub(crate) fn inspect(
    root: &Path,
    cache: &mut Option<Inspection>,
    cancel: &AtomicBool,
) -> Result<(Resources, bool)> {
    cancelled(cancel)?;
    root_ok(root)?;
    let deleted = pending(root)?;
    let stamps = snapshot(root)?;
    if let Some(old) = cache.as_ref()
        && !deleted
        && old.report.base.status != Status::PendingRemoval
        && old.stamps == stamps
    {
        return Ok((old.report, false));
    }
    cache.take();
    let mut report = Resources {
        base: resource(Pack::Base, &stamps[0])?,
        korean: resource(Pack::Korean, &stamps[1])?,
    };
    if deleted {
        report.base.status = Status::PendingRemoval;
        if report.korean.status != Status::Missing {
            report.korean.status = Status::PendingRemoval
        }
    } else {
        for (kind, item) in [
            (Pack::Base, &mut report.base),
            (Pack::Korean, &mut report.korean),
        ] {
            if item.status == Status::Damaged
                && verify(&root.join(kind.version()), kind.manifest(), cancel)?
            {
                item.status = Status::Ready;
            }
        }
        if report.korean.ready() && !report.base.ready() {
            report.korean.status = Status::Damaged;
        }
    }
    if stamps != snapshot(root)? || deleted != pending(root)? {
        return Err(Error::Busy);
    }
    *cache = Some(Inspection { stamps, report });
    Ok((report, true))
}

#[cfg(all(test, windows, target_arch = "x86_64"))]
#[test]
fn directory_lease_prevents_resource_rename_until_release() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("resources");
    let moved = temp.path().join("retired");
    fs::create_dir(&root).unwrap();
    let guard = protect(&root).unwrap();
    assert!(fs::rename(&root, &moved).is_err(), "resource folder moved");
    drop(guard);
    fs::rename(&root, &moved).unwrap();
}
