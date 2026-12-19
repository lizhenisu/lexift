mod file;
mod journal;
mod removal;
pub use removal::ProfileRemoval;
#[cfg(test)]
mod tests;
mod vault;

use crate::{
    client::Endpoint,
    validation::{base_url, check_secret, loopback},
    *,
};
use lexift_platform::CredentialStore;
use std::{path::PathBuf, sync::Arc};
use vault::{Isolated, Rotation, Vault};
use zeroize::Zeroizing;

/// A store owns the profile directory and one vault. Cloning an isolated
/// store shares its short-lived credentials; recreating it cannot recover them.
#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
    vault: Arc<dyn Vault>,
    isolated: bool,
    deepl_fixture: Option<u16>,
}

impl Store {
    pub(crate) fn deepl_origin(value: &Secret) -> &'static str {
        if value.expose().ends_with(b":fx") {
            "https://api-free.deepl.com"
        } else {
            "https://api.deepl.com"
        }
    }
    pub fn system(dir: PathBuf) -> Self {
        Self {
            dir,
            vault: Arc::new(CredentialStore::system()),
            isolated: false,
            deepl_fixture: None,
        }
    }

    pub fn isolated(dir: PathBuf) -> Self {
        Self {
            dir,
            vault: Arc::new(Isolated::default()),
            isolated: true,
            deepl_fixture: None,
        }
    }

    pub fn is_isolated(&self) -> bool {
        self.isolated
    }

    pub fn with_deepl_fixture(mut self, port: u16) -> Result<Self> {
        if !self.isolated || port == 0 {
            return Err(Error::Restricted);
        }
        self.deepl_fixture = Some(port);
        Ok(self)
    }

    pub fn load(&self) -> Result<Config> {
        if self.dir.as_os_str().is_empty() {
            return Err(Error::Storage);
        }
        let pending = std::fs::symlink_metadata(self.dir.join("translation.lock"))
            .is_ok_and(|m| m.is_file() && m.len() > 0);
        let mut lock = if pending {
            Some(file::lock(&self.dir)?)
        } else {
            None
        };
        let config = file::parse(file::contents(&self.dir.join("translation.toml"))?.as_deref())?;
        if pending || config.references().next().is_some() {
            let scope = journal::scope(&self.dir)?;
            if !config.references().all(|id| journal::valid(id, &scope)) {
                return Err(Error::InvalidConfig);
            }
            if let Some(lock) = &mut lock {
                journal::recover(lock, &config, self.vault.as_ref(), &scope)?;
            }
        }
        Ok(config)
    }

    /// Applies one change to the last loaded snapshot. No settings writes
    /// before the complete draft and all references have been checked.
    pub fn save(&self, config: &Config, change: &Change) -> Result<Config> {
        let mut guard = file::lock(&self.dir)?;
        let path = self.dir.join("translation.toml");
        let raw = file::contents(&path)?;
        let current = file::parse(raw.as_deref())?;
        if current != *config {
            return Err(Error::Conflict);
        }
        let scope = journal::scope(&self.dir)?;
        if !current.references().all(|id| journal::valid(id, &scope)) {
            return Err(Error::InvalidConfig);
        }
        journal::recover(&mut guard, &current, self.vault.as_ref(), &scope)?;
        let mut writes = vec![];
        let mut next = current.changed(change, &mut writes, &scope)?;
        if !writes.is_empty() {
            let service = match change {
                Change::SetKey(provider, _) => *provider,
                Change::Connection(draft) => draft.provider,
                _ => return Err(Error::InvalidConfig),
            };
            if !current.enabled(service) {
                return Err(Error::Disabled);
            }
        }
        if next == current {
            return Ok(current);
        }
        let serialized = file::encode(&next)?;
        next.revision = Some(file::revision(&serialized));
        let journaled = journal::begin(&mut guard, &current, &next, self.vault.as_ref(), &scope)?;
        let mut txn = Rotation::new(self.vault.as_ref());
        let commit = txn
            .stage(&current, &next, writes)
            .and_then(|_| file::replace(&path, raw.as_deref(), &serialized));
        if let Err(error) = commit {
            txn.discard()?;
            if journaled {
                journal::clear(&guard)?;
            }
            return Err(error);
        }
        let result = txn.finish(|| {
            file::replace(
                &path,
                Some(&serialized),
                raw.as_deref().ok_or(Error::Cleanup)?,
            )
        });
        if journaled && !matches!(result, Err(Error::Cleanup)) {
            journal::clear(&guard)?;
        }
        result?;
        Ok(next)
    }

    fn assert_current(&self, config: &Config) -> Result<()> {
        if &self.load()? != config {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    /// Return the exact saved value only. Environment values can never be
    /// viewed, copied or deleted through the credential editing flow.
    pub fn secret(&self, config: &Config, provider: Provider) -> Result<Option<Secret>> {
        self.assert_current(config)?;
        let Some(id) = config.service(provider).key.as_deref() else {
            return Ok(None);
        };
        let result = self.vault.read(id)?;
        self.assert_current(config)?;
        Ok(result)
    }

    fn automatic_key(&self, config: &Config, p: Provider) -> Result<Option<Arc<Secret>>> {
        if let Some(id) = config.service(p).key.as_deref() {
            let value = self.vault.read(id)?.ok_or(Error::MissingKey)?;
            check_secret(&value)?;
            return Ok(Some(Arc::new(value)));
        }
        if p == Provider::DeepSeek && config.use_deepseek_environment && !self.isolated {
            // Explicit opt-in only. Never inspect a .env file or legacy variable.
            let mut value =
                Zeroizing::new(std::env::var(DEEPSEEK_KEY_ENV).map_err(|_| Error::MissingKey)?);
            let secret = Secret::new(std::mem::take(&mut *value).into_bytes())
                .map_err(|_| Error::InvalidSecret)?;
            if check_secret(&secret)?.chars().any(char::is_whitespace) {
                return Err(Error::InvalidSecret);
            }
            return Ok(Some(Arc::new(secret)));
        }
        if matches!(p, Provider::DeepL | Provider::DeepSeek) {
            return Err(Error::MissingKey);
        }
        Ok(None)
    }

    fn bind(&self, config: &Config, p: Provider, profile: &ProfileDraft) -> Result<Endpoint> {
        let mut url = base_url(&profile.base_url)?;
        if self.isolated && p != Provider::DeepL && !loopback(&url) {
            return Err(Error::Restricted);
        }
        let key = if profile.authentication == Authentication::Automatic {
            self.automatic_key(config, p)?
        } else {
            None
        };
        if p == Provider::DeepL {
            url = match (self.isolated, self.deepl_fixture) {
                (true, Some(port)) => base_url(&format!("http://127.0.0.1:{port}"))?,
                (true, None) => return Err(Error::Restricted),
                _ => base_url(Self::deepl_origin(key.as_deref().ok_or(Error::MissingKey)?))?,
            };
        }
        let stored = &config.service(p).profiles[profile.protocol as usize];
        let mut headers = Vec::new();
        for field in &profile.headers {
            let value = match &field.value {
                Some(value) => value.clone(),
                None => {
                    let entry = stored
                        .headers
                        .iter()
                        .find(|h| h.name.eq_ignore_ascii_case(&field.name))
                        .ok_or(Error::InvalidHeader)?;
                    Arc::new(
                        self.vault
                            .read(&entry.reference)?
                            .ok_or(Error::Credentials)?,
                    )
                }
            };
            check_secret(&value)?;
            headers.push((field.name.clone(), value));
        }
        if url.scheme() == "http"
            && !loopback(&url)
            && url.host_str() != Some("localhost")
            && (key.is_some() || !headers.is_empty())
        {
            return Err(Error::Insecure);
        }
        Ok(Endpoint {
            provider: p,
            protocol: profile.protocol,
            base: url.as_str().trim_end_matches('/').to_owned(),
            key,
            headers,
            isolated: self.isolated,
        })
    }

    /// Freeze only effective credentials for this request. Never pass custom
    /// headers or access tokens to a different origin for model matching.
    pub fn prepare_connection(
        &self,
        config: &Config,
        draft: &ConnectionDraft,
    ) -> Result<PreparedConnection> {
        self.assert_current(config)?;
        draft.validate()?;
        let provider = draft.provider;
        if !config.enabled(provider) {
            return Err(Error::Disabled);
        }
        let active = self.bind(config, provider, draft.current())?;
        let mut native = None;
        if draft.protocol != Protocol::Native
            && matches!(provider, Provider::Ollama | Provider::LmStudio)
        {
            let profile = &draft.profiles[Protocol::Native as usize];
            if base_url(&profile.base_url)?.origin() == base_url(&active.base)?.origin() {
                native = Some(self.bind(config, provider, profile)?);
            }
        }
        self.assert_current(config)?;
        Ok(PreparedConnection {
            active,
            native,
            revision: config.revision,
            endpoint: format!(
                "{}:{}",
                draft.protocol.id(),
                draft.current().base_url.trim_end_matches('/')
            ),
        })
    }

    pub fn prepare(&self, config: &Config) -> Result<Prepared> {
        let provider = config.provider;
        if !config.enabled(provider) {
            return Err(Error::Disabled);
        }
        let selection = if provider == Provider::DeepL {
            None
        } else {
            let id = config.selected(provider).ok_or(Error::NoModel)?;
            let model = config.model(provider, id).ok_or(Error::Unavailable)?;
            if !model.enabled
                || !model.available
                || model.model.issue.is_some()
                || model.endpoint != config.service(provider).endpoint()
            {
                return Err(Error::Unavailable);
            }
            model.parameters.validate(provider, &model.model)?;
            Some(model.clone())
        };
        let connection = self.prepare_connection(config, &config.draft(provider))?;
        Ok(Prepared {
            connection,
            selection,
            prompt: config.prompt.clone(),
        })
    }
}
