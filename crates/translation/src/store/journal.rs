//! While credentials rotate, the writer's lock holds only the transition's
//! revisions and exact service references. It never contains credential values.
use super::vault::Vault;
use crate::{Config, Error, Provider, Result, Secret};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Seek, Write},
};

const MAX_JOURNAL: u64 = 32 * 1024;
const MAX_REFS: usize = 192;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transition {
    version: u8,
    before: Option<[u8; 32]>,
    after: [u8; 32],
    created: Vec<String>,
    retired: Vec<String>,
}

fn distinct(a: &Config, b: &Config) -> Vec<String> {
    let retained: HashSet<_> = b.references().collect();
    a.references()
        .filter(|id| !retained.contains(*id))
        .cloned()
        .collect()
}

pub(super) fn scope(dir: &Path) -> Result<String> {
    let dir = dir.canonicalize().map_err(|_| Error::Storage)?;
    #[cfg(windows)]
    let dir = dir.to_string_lossy().to_lowercase();
    #[cfg(windows)]
    let bytes = dir.as_bytes();
    #[cfg(not(windows))]
    let bytes = dir.as_os_str().as_encoded_bytes();
    Ok(format!("{:x}", Sha256::digest(bytes))[..32].to_owned())
}

pub(super) fn valid(id: &str, scope: &str) -> bool {
    let mut parts = id.split('.');
    matches!(parts.next(), Some("translation"))
        && parts
            .next()
            .is_some_and(|v| Provider::ALL.iter().any(|p| p.id() == v))
        && matches!(parts.next(), Some("key" | "header"))
        && parts.next().is_some_and(|v| {
            v.len() == 36
                && v.starts_with(&scope[..12])
                && v.bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        })
        && parts.next().is_none()
}

pub(super) fn clear(lock: &File) -> Result<()> {
    lock.set_len(0)
        .and_then(|_| lock.sync_all())
        .map_err(|_| Error::Cleanup)
}

fn authenticate(vault: &dyn Vault, scope: &str, create: bool) -> Result<Hmac<Sha256>> {
    // Only the first explicit credential edit creates this profile-local MAC
    // key. Missing keys during recovery never trigger a write or a delete.
    let key_id = format!("translation.recovery.{scope}");
    let key = match vault.read(&key_id)? {
        Some(key) if key.expose().len() == 32 => key,
        None if create => {
            let mut bytes = Vec::with_capacity(32);
            bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
            bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
            let key = Secret::new(bytes).map_err(|_| Error::Credentials)?;
            vault.put(&key_id, &key)?;
            key
        }
        _ => return Err(Error::Cleanup),
    };
    let mut mac = Hmac::<Sha256>::new_from_slice(key.expose()).map_err(|_| Error::Cleanup)?;
    mac.update(b"lexift-next.translation.rotation.v1");
    mac.update(scope.as_bytes());
    Ok(mac)
}

pub(super) fn begin(
    lock: &mut File,
    before: &Config,
    after: &Config,
    vault: &dyn Vault,
    scope: &str,
) -> Result<bool> {
    let transition = Transition {
        version: 1,
        before: before.revision,
        after: after.revision.ok_or(Error::InvalidConfig)?,
        created: distinct(after, before),
        retired: distinct(before, after),
    };
    if transition.created.is_empty() && transition.retired.is_empty() {
        return Ok(false);
    }
    for id in &transition.created {
        if vault.read(id)?.is_some() {
            return Err(Error::Conflict);
        }
    }
    let mut data = serde_json::to_vec(&transition).map_err(|_| Error::Storage)?;
    let mut mac = authenticate(vault, scope, true)?;
    mac.update(&data);
    data.extend_from_slice(&mac.finalize().into_bytes());
    if data.len() as u64 > MAX_JOURNAL || lock.metadata().map_err(|_| Error::Storage)?.len() != 0 {
        return Err(Error::Cleanup);
    }
    if lock
        .rewind()
        .and_then(|_| lock.write_all(&data))
        .and_then(|_| lock.sync_all())
        .is_err()
    {
        clear(lock)?;
        return Err(Error::Storage);
    }
    Ok(true)
}

/// Only an exact match against the live configuration determines whether
/// replacement happened. Unknown bytes, unmatched hashes and active references
/// must never cause a delete. Repeating cleanup after an interruption is safe.
pub(super) fn recover(
    lock: &mut File,
    config: &Config,
    vault: &dyn Vault,
    scope: &str,
) -> Result<()> {
    let len = lock.metadata().map_err(|_| Error::Storage)?.len();
    if len == 0 {
        return Ok(());
    }
    if !(33..=MAX_JOURNAL).contains(&len) {
        return Err(Error::Cleanup);
    }
    let mut data = vec![0; len as usize];
    lock.rewind()
        .and_then(|_| lock.read_exact(&mut data))
        .map_err(|_| Error::Cleanup)?;
    let (raw, hash) = data.split_at(data.len() - 32);
    let mut mac = authenticate(vault, scope, false)?;
    mac.update(raw);
    mac.verify_slice(hash).map_err(|_| Error::Cleanup)?;
    let intent: Transition = serde_json::from_slice(raw).map_err(|_| Error::Cleanup)?;
    if intent.version != 1
        || intent.created.len() + intent.retired.len() > MAX_REFS
        || intent.before == Some(intent.after)
    {
        return Err(Error::Cleanup);
    }
    let (remove, keep) = if config.revision == intent.before {
        (intent.created, intent.retired)
    } else if config.revision == Some(intent.after) {
        (intent.retired, intent.created)
    } else {
        return Err(Error::Conflict);
    };
    let protected: HashSet<_> = config.references().collect();
    let mut seen = HashSet::new();
    for id in remove.iter().chain(&keep) {
        if !valid(id, scope) || !seen.insert(id) {
            return Err(Error::Cleanup);
        }
    }
    if remove.iter().any(|id| protected.contains(id))
        || keep.iter().any(|id| !protected.contains(id))
    {
        return Err(Error::Cleanup);
    }
    for id in remove {
        vault.remove(&id).map_err(|_| Error::Cleanup)?;
    }
    clear(lock)
}
