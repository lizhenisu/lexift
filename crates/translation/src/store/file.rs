use crate::{Config, Error, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

const MAX_BYTES: usize = 2 * 1024 * 1024;

pub(super) fn revision(raw: &[u8]) -> [u8; 32] {
    Sha256::digest(raw).into()
}

pub(super) fn contents(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_BYTES as u64 => (),
        Ok(_) => return Err(Error::InvalidConfig),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Error::Storage),
    }
    let mut raw = Vec::new();
    File::open(path)
        .map_err(|_| Error::Storage)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| Error::Storage)?;
    if raw.is_empty() || raw.len() > MAX_BYTES {
        return Err(Error::InvalidConfig);
    }
    Ok(Some(raw))
}

pub(super) fn parse(raw: Option<&[u8]>) -> Result<Config> {
    let Some(raw) = raw else {
        return Ok(Config::default());
    };
    let text = std::str::from_utf8(raw).map_err(|_| Error::InvalidConfig)?;
    let value: toml::Table = toml::from_str(text).map_err(|_| Error::InvalidConfig)?;
    if value
        .get("version")
        .and_then(toml::Value::as_integer)
        .is_some_and(|v| v > 1)
    {
        return Err(Error::FutureVersion);
    }
    let mut config: Config = value.try_into().map_err(|_| Error::InvalidConfig)?;
    config.validate().map_err(|_| Error::InvalidConfig)?;
    config.revision = Some(revision(raw));
    Ok(config)
}

pub(super) fn encode(config: &Config) -> Result<Vec<u8>> {
    let raw = toml::to_string(config)
        .map_err(|_| Error::InvalidConfig)?
        .into_bytes();
    if raw.len() > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    Ok(raw)
}

pub(super) fn replace(path: &Path, expected: Option<&[u8]>, raw: &[u8]) -> Result<()> {
    let mut temp =
        NamedTempFile::new_in(path.parent().ok_or(Error::Storage)?).map_err(|_| Error::Storage)?;
    temp.write_all(raw).map_err(|_| Error::Storage)?;
    temp.as_file().sync_all().map_err(|_| Error::Storage)?;
    if contents(path)?.as_deref() != expected {
        return Err(Error::Conflict);
    }
    if expected.is_some() {
        temp.persist(path).map_err(|_| Error::Storage)?;
    } else {
        temp.persist_noclobber(path).map_err(|error| {
            if error.error.kind() == ErrorKind::AlreadyExists {
                Error::Conflict
            } else {
                Error::Storage
            }
        })?;
    }
    Ok(())
}

pub(super) fn lock(dir: &Path) -> Result<File> {
    if dir.as_os_str().is_empty() {
        return Err(Error::Storage);
    }
    fs::create_dir_all(dir).map_err(|_| Error::Storage)?;
    let path = dir.join("translation.lock");
    if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
        return Err(Error::Storage);
    }
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| Error::Storage)?;
    file.try_lock().map_err(|_| Error::Busy)?;
    Ok(file)
}
