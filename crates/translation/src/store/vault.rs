use crate::{Error, Result, Secret, config::Config};
use lexift_platform::{CredentialStore, ServiceKey};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

pub(super) trait Vault: Send + Sync {
    fn read(&self, id: &str) -> Result<Option<Secret>>;
    fn put(&self, id: &str, value: &Secret) -> Result<()>;
    fn remove(&self, id: &str) -> Result<()>;
}

fn key(id: &str) -> Result<ServiceKey> {
    if !id.starts_with("translation.") {
        return Err(Error::InvalidConfig);
    }
    ServiceKey::new(id).map_err(|_| Error::InvalidConfig)
}

impl Vault for CredentialStore {
    fn read(&self, id: &str) -> Result<Option<Secret>> {
        self.read(&key(id)?).map_err(|_| Error::Credentials)
    }
    fn put(&self, id: &str, value: &Secret) -> Result<()> {
        self.write(&key(id)?, value).map_err(|_| Error::Credentials)
    }
    fn remove(&self, id: &str) -> Result<()> {
        self.delete(&key(id)?)
            .map(|_| ())
            .map_err(|_| Error::Credentials)
    }
}

#[derive(Default)]
pub(super) struct Isolated(Mutex<HashMap<String, Secret>>);

impl Vault for Isolated {
    fn read(&self, id: &str) -> Result<Option<Secret>> {
        let values = self.0.lock().map_err(|_| Error::Credentials)?;
        values
            .get(id)
            .map(|secret| Secret::new(secret.expose().to_vec()).map_err(|_| Error::Credentials))
            .transpose()
    }
    fn put(&self, id: &str, value: &Secret) -> Result<()> {
        let mut values = self.0.lock().map_err(|_| Error::Credentials)?;
        if values.len() >= 384 && !values.contains_key(id) {
            return Err(Error::Credentials);
        }
        values.insert(
            id.to_owned(),
            Secret::new(value.expose().to_vec()).map_err(|_| Error::Credentials)?,
        );
        Ok(())
    }
    fn remove(&self, id: &str) -> Result<()> {
        self.0.lock().map_err(|_| Error::Credentials)?.remove(id);
        Ok(())
    }
}

/// Stage unique credential references before the atomic file replacement.
/// A failed replacement never retires the references in the original file.
pub(super) struct Rotation<'a> {
    vault: &'a dyn Vault,
    staged: Vec<String>,
    retired: Vec<(String, Option<Secret>)>,
}

impl<'a> Rotation<'a> {
    pub(super) fn new(vault: &'a dyn Vault) -> Self {
        Self {
            vault,
            staged: vec![],
            retired: vec![],
        }
    }

    pub(super) fn stage(
        &mut self,
        before: &Config,
        after: &Config,
        writes: Vec<(String, Arc<Secret>)>,
    ) -> Result<()> {
        let active: HashSet<_> = after.references().collect();
        for id in before.references().filter(|id| !active.contains(id)) {
            self.retired.push((id.clone(), self.vault.read(id)?));
        }
        for (id, value) in writes {
            if self.vault.read(&id)?.is_some() {
                return Err(Error::Conflict);
            }
            self.staged.push(id.clone());
            self.vault.put(&id, &value)?;
        }
        Ok(())
    }

    pub(super) fn discard(&mut self) -> Result<()> {
        let mut result = Ok(());
        for id in self.staged.drain(..).rev() {
            if self.vault.remove(&id).is_err() {
                result = Err(Error::Cleanup);
            }
        }
        result
    }

    /// On cleanup failure restore any earlier retired credentials before
    /// restoring TOML. Never remove the new credentials while TOML names them.
    pub(super) fn finish(&mut self, restore: impl FnOnce() -> Result<()>) -> Result<()> {
        for (index, (id, value)) in self.retired.iter().enumerate() {
            if value.is_none() {
                continue;
            }
            if self.vault.remove(id).is_err() {
                for (old, secret) in &self.retired[..=index] {
                    if let Some(secret) = secret {
                        self.vault.put(old, secret).map_err(|_| Error::Cleanup)?;
                    }
                }
                restore().map_err(|_| Error::Cleanup)?;
                self.discard()?;
                return Err(Error::Credentials);
            }
        }
        Ok(())
    }
}
