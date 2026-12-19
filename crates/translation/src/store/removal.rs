//! Credential retirement for an explicit removal of this profile. The caller
//! owns the application instance guard and the reversible file transaction.
use super::{Store, journal, vault::Vault};
use crate::{Error, Result, Secret};
use std::{collections::HashSet, io::ErrorKind, path::PathBuf, sync::Arc};

/// No credential values cross the feature boundary. The only public metadata
/// is the ordinary configuration revision used to guard file replacement.
pub struct ProfileRemoval {
    root: PathBuf,
    scope: String,
    revision: Option<[u8; 32]>,
    references: Vec<(String, Option<Secret>)>,
    vault: Arc<dyn Vault>,
}

impl Store {
    /// Validate before staging any changes. Resume an authenticated, interrupted
    /// credential rotation by the same rules used on normal startup.
    pub fn prepare_removal(&self) -> Result<ProfileRemoval> {
        let config = self.load()?;
        let scope = journal::scope(&self.dir)?;
        let mut unique = HashSet::new();
        let mut references = Vec::new();
        for id in config.references() {
            if !journal::valid(id, &scope) {
                return Err(Error::InvalidConfig);
            }
            if unique.insert(id) {
                references.push(id.clone());
            }
        }
        references.push(format!("translation.recovery.{scope}"));
        let references = references
            .into_iter()
            .map(|id| {
                let snapshot = self.vault.read(&id)?;
                Ok((id, snapshot))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(ProfileRemoval {
            root: self.dir.clone(),
            scope,
            revision: config.revision,
            references,
            vault: self.vault.clone(),
        })
    }
}

impl ProfileRemoval {
    pub fn revision(&self) -> Option<[u8; 32]> {
        self.revision
    }

    fn staged(&self) -> Result<()> {
        if journal::scope(&self.root)? != self.scope {
            return Err(Error::Conflict);
        }
        for file in ["translation.toml", "translation.lock"] {
            match self.root.join(file).symlink_metadata() {
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                _ => return Err(Error::Conflict),
            }
        }
        Ok(())
    }

    /// Run the installer's final commit after the validated settings and the
    /// cleared journal have moved out of view. Recover removed entries on any
    /// ordinary error. Never overwrite a newer credential during rollback.
    pub fn commit<E: From<Error>>(
        self,
        finalize: impl FnOnce() -> std::result::Result<(), E>,
    ) -> std::result::Result<(), E> {
        self.staged()?;
        let mut removed: Vec<(&str, Secret)> = Vec::new();
        let result = (|| {
            for (id, snapshot) in &self.references {
                let current = self.vault.read(id)?;
                if current.as_ref().map(Secret::expose) != snapshot.as_ref().map(Secret::expose) {
                    return Err(Error::Conflict.into());
                }
                if let Some(value) = current {
                    self.vault.remove(id)?;
                    removed.push((id, value));
                }
            }
            self.staged()?;
            finalize()
        })();
        if result.is_err() {
            let mut failed = false;
            for (id, value) in removed.iter().rev() {
                let restored = match self.vault.read(id) {
                    Ok(None) => self.vault.put(id, value).is_ok(),
                    Ok(Some(current)) => current.expose() == value.expose(),
                    Err(_) => false,
                };
                failed |= !restored;
            }
            if failed {
                return Err(Error::Cleanup.into());
            }
        }
        result
    }
}
