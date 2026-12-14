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

impl Config {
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
