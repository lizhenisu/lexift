use crate::{Config, Error, Provider, Result};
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
    normalize_legacy_deepseek(&mut config)?;
    config.validate().map_err(|_| Error::InvalidConfig)?;
    // Older compatibility catalogs have no evidence of the owner of an
    // instance ID. Never infer it from the ID, aliases or display label.
    let lm = crate::Provider::LmStudio;
    if config.service(lm).protocol != crate::Protocol::Native {
        for entry in &mut config.catalog {
            if entry.provider == lm
                && entry.model.lm_identity.is_none()
                && entry.model.issue.is_none()
            {
                entry.available = false;
            }
        }
    }
    config.revision = Some(revision(raw));
    Ok(config)
}

// Version 1 discovery exposed both "off" and the equivalent wire value
// "none". Normalize the in-memory snapshot only. The revision must still
// identify the original bytes until the user saves an actual change.
fn normalize_legacy_deepseek(config: &mut Config) -> Result<()> {
    for entry in &mut config.catalog {
        if entry.provider != Provider::DeepSeek
            || (entry.parameters.reasoning != "none"
                && !entry.model.reasoning.iter().any(|mode| mode == "none"))
        {
            continue;
        }
        // Never let de-duplication make a malformed model pass validation.
        entry.model.validate().map_err(|_| Error::InvalidConfig)?;
        let mut has_off = false;
        entry.model.reasoning.retain_mut(|mode| {
            if entry.provider.reasoning_mode(mode) != "off" {
                return true;
            }
            *mode = "off".into();
            !std::mem::replace(&mut has_off, true)
        });
        let p = &mut entry.parameters;
        if p.reasoning == "none" {
            p.reasoning = "off".into();
            // Only the old thinking range could have been saved here.
            // Preserve supported overrides and reject other invalid values.
            if p.temperature.is_none()
                && matches!(p.top_p, Some(95..=100))
                && p.top_p_min_for(entry.provider, &entry.model).is_none()
            {
                p.top_p = None;
            }
        }
    }
    Ok(())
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
