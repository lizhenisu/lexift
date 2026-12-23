use crate::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
mod change;

#[derive(Clone)]
pub enum Change {
    Languages(SourceLanguage, TargetLanguage),
    Enabled(Provider, bool),
    Connection(ConnectionDraft),
    SetKey(Provider, Arc<Secret>),
    DeleteKey(Provider),
    Environment(bool),
    Catalog(Discovery),
    ModelEnabled(Provider, String, bool),
    Select(Provider, Option<String>),
    Options(Provider, String, Parameters, bool),
    Prompt(String),
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Header {
    pub name: String,
    pub reference: String,
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Profile {
    pub protocol: Protocol,
    pub base_url: String,
    pub authentication: Authentication,
    pub headers: Vec<Header>,
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Service {
    pub provider: Provider,
    pub enabled: bool,
    pub protocol: Protocol,
    pub profiles: [Profile; 3],
    pub key: Option<String>,
    pub selected: Option<String>,
}

impl Service {
    fn new(provider: Provider) -> Self {
        let draft = ConnectionDraft::new(provider);
        Self {
            provider,
            enabled: true,
            protocol: draft.protocol,
            profiles: draft.profiles.map(|p| Profile {
                protocol: p.protocol,
                base_url: p.base_url,
                authentication: p.authentication,
                headers: Vec::new(),
            }),
            key: None,
            selected: None,
        }
    }

    pub(crate) fn endpoint(&self) -> String {
        format!(
            "{}:{}",
            self.protocol.id(),
            self.profiles[self.protocol as usize].base_url
        )
    }
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub source: SourceLanguage,
    pub target: TargetLanguage,
    pub provider: Provider,
    pub prompt: String,
    pub use_deepseek_environment: bool,
    pub(crate) version: u32,
    pub(crate) services: [Service; 4],
    pub(crate) catalog: Vec<CatalogModel>,
    #[serde(skip)]
    pub(crate) revision: Option<[u8; 32]>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            source: SourceLanguage::Auto,
            target: TargetLanguage::SimplifiedChinese,
            provider: Provider::DeepL,
            prompt: DEFAULT_TRANSLATION_PROMPT.into(),
            use_deepseek_environment: false,
            services: Provider::ALL.map(Service::new),
            catalog: Vec::new(),
            revision: None,
        }
    }
}

/// The settings that were visible when a translation was submitted. Only
/// the provider and an opaque file revision are retained, never credentials,
/// header values, the model list or the prompt.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ServiceBinding {
    provider: Provider,
    revision: Option<[u8; 32]>,
}

impl std::fmt::Debug for ServiceBinding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceBinding")
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

impl ServiceBinding {
    pub fn provider(self) -> Provider {
        self.provider
    }

    /// Resolve on the worker. Never silently adopt a new provider, model,
    /// endpoint or credential when an old document submits work.
    pub fn prepare(self, store: &Store) -> Result<Prepared> {
        let current = store.load()?;
        if current.binding() != self {
            return Err(Error::Conflict);
        }
        // Store rechecks this revision on both sides of credential access.
        store.prepare(&current)
    }
}

impl Config {
    pub fn binding(&self) -> ServiceBinding {
        ServiceBinding {
            provider: self.provider,
            revision: self.revision,
        }
    }

    pub(crate) fn service(&self, provider: Provider) -> &Service {
        &self.services[provider as usize]
    }
    pub fn enabled(&self, provider: Provider) -> bool {
        self.service(provider).enabled
    }
    pub fn has_key(&self, provider: Provider) -> bool {
        self.service(provider).key.is_some()
    }
    pub fn selected(&self, provider: Provider) -> Option<&str> {
        self.service(provider).selected.as_deref()
    }
    pub fn models(&self, provider: Provider) -> impl Iterator<Item = &CatalogModel> {
        self.catalog
            .iter()
            .filter(move |entry| entry.provider == provider)
    }
    pub fn model(&self, provider: Provider, id: &str) -> Option<&CatalogModel> {
        self.models(provider).find(|entry| entry.model.id == id)
    }
    pub fn is_ready(&self, provider: Provider) -> bool {
        if !self.enabled(provider) {
            return false;
        }
        if provider == Provider::DeepL {
            return self.has_key(provider);
        }
        let service = self.service(provider);
        if provider == Provider::DeepSeek
            && !self.has_key(provider)
            && !self.use_deepseek_environment
            && service.profiles[service.protocol as usize].authentication
                == Authentication::Automatic
        {
            return false;
        }
        self.selected(provider)
            .and_then(|id| self.model(provider, id))
            .is_some_and(|entry| {
                entry.enabled
                    && entry.available
                    && entry.model.issue.is_none()
                    && entry.endpoint == service.endpoint()
                    && entry.parameters.validate(provider, &entry.model).is_ok()
            })
    }
    pub fn draft(&self, provider: Provider) -> ConnectionDraft {
        let service = self.service(provider);
        ConnectionDraft {
            provider,
            protocol: service.protocol,
            profiles: service.profiles.each_ref().map(|p| ProfileDraft {
                protocol: p.protocol,
                base_url: p.base_url.clone(),
                authentication: p.authentication,
                headers: p
                    .headers
                    .iter()
                    .map(|h| HeaderDraft {
                        name: h.name.clone(),
                        value: None,
                    })
                    .collect(),
            }),
        }
    }
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod binding_tests {
    use super::*;

    #[test]
    fn queued_request_rejects_even_a_same_provider_revision_before_preparation() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::isolated(directory.path().to_owned());
        let initial = store.load().unwrap();
        let submitted = initial.binding();
        assert_eq!(submitted.prepare(&store).err(), Some(Error::MissingKey));
        let updated = store
            .save(&initial, &Change::Prompt("Use {target_language}.".into()))
            .unwrap();
        assert_eq!(submitted.provider(), updated.binding().provider());
        assert_ne!(submitted, updated.binding());
        assert_eq!(submitted.prepare(&store).err(), Some(Error::Conflict));
        assert_eq!(
            updated.binding().prepare(&store).err(),
            Some(Error::MissingKey)
        );
        // A stale provider cannot match simply because it has the same revision.
        let mut different = updated.clone();
        different.provider = Provider::Ollama;
        assert_eq!(
            different.binding().prepare(&store).err(),
            Some(Error::Conflict)
        );
    }
}
