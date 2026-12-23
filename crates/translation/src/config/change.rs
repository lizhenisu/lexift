use super::*;
use crate::validation::{MAX_CATALOG, MAX_MODELS};
use std::collections::HashSet;

impl Config {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.version > 1 {
            return Err(Error::FutureVersion);
        }
        if self.version != 1 || self.catalog.len() > MAX_CATALOG {
            return Err(Error::InvalidConfig);
        }
        validate_prompt(&self.prompt)?;
        let mut seen = HashSet::new();
        for provider in Provider::ALL {
            let service = self.service(provider);
            if service.provider != provider {
                return Err(Error::InvalidConfig);
            }
            self.draft(provider).validate()?;
            if let Some(key) = &service.key {
                verify_ref(key, provider, "key", &mut seen)?;
            }
            if let Some(id) = &service.selected
                && self.model(provider, id).is_none()
            {
                return Err(Error::InvalidConfig);
            }
            for profile in &service.profiles {
                for header in &profile.headers {
                    verify_ref(&header.reference, provider, "header", &mut seen)?;
                }
            }
        }
        let mut models = HashSet::new();
        for item in &self.catalog {
            if item.provider == Provider::DeepL
                || item.model.lm_identity.is_some()
                    && (item.provider != Provider::LmStudio
                        || item.available
                            && self.service(item.provider).protocol == Protocol::Native)
                || !models.insert((item.provider, &item.model.id))
                || item.endpoint.len() > 2100
                || item.available && item.endpoint != self.service(item.provider).endpoint()
            {
                return Err(Error::InvalidConfig);
            }
            item.model.validate()?;
            item.parameters.validate_range(item.provider, &item.model)?;
        }
        Ok(())
    }

    pub(crate) fn references(&self) -> impl Iterator<Item = &String> {
        self.services.iter().flat_map(|svc| {
            svc.key.iter().chain(
                svc.profiles
                    .iter()
                    .flat_map(|profile| profile.headers.iter().map(|field| &field.reference)),
            )
        })
    }

    pub(crate) fn changed(
        &self,
        change: &Change,
        writes: &mut Vec<(String, Arc<Secret>)>,
        scope: &str,
    ) -> Result<Self> {
        let mut next = self.clone();
        match change {
            Change::Languages(source, target) => {
                next.source = *source;
                next.target = *target;
            }
            Change::Enabled(provider, value) => next.services[*provider as usize].enabled = *value,
            Change::Prompt(value) => {
                validate_prompt(value)?;
                next.prompt.clone_from(value);
            }
            Change::Environment(enabled) => next.use_deepseek_environment = *enabled,
            Change::Connection(draft) => {
                draft.validate()?;
                let provider = draft.provider;
                let service = &mut next.services[provider as usize];
                service.protocol = draft.protocol;
                for (profile, edit) in service.profiles.iter_mut().zip(&draft.profiles) {
                    profile.base_url = edit.base_url.trim_end_matches('/').to_owned();
                    profile.authentication = edit.authentication;
                    let mut fields = Vec::new();
                    for header in &edit.headers {
                        let reference = if let Some(secret) = &header.value {
                            let id = new_ref(provider, "header", scope);
                            writes.push((id.clone(), secret.clone()));
                            id
                        } else {
                            profile
                                .headers
                                .iter()
                                .find(|h| h.name.eq_ignore_ascii_case(&header.name))
                                .ok_or(Error::InvalidHeader)?
                                .reference
                                .clone()
                        };
                        fields.push(Header {
                            name: header.name.clone(),
                            reference,
                        });
                    }
                    profile.headers = fields;
                }
                if service.endpoint() != self.service(provider).endpoint() {
                    for item in next
                        .catalog
                        .iter_mut()
                        .filter(|item| item.provider == provider)
                    {
                        item.available = false;
                    }
                }
            }
            Change::SetKey(provider, secret) => {
                if crate::validation::check_secret(secret)?
                    .chars()
                    .any(char::is_whitespace)
                {
                    return Err(Error::InvalidSecret);
                }
                let id = new_ref(*provider, "key", scope);
                next.services[*provider as usize].key = Some(id.clone());
                writes.push((id, secret.clone()));
            }
            Change::DeleteKey(provider) => next.services[*provider as usize].key = None,
            Change::Catalog(discovery) => next.merge(discovery)?,
            Change::ModelEnabled(provider, id, enabled) => {
                let item = next.lookup(*provider, id)?;
                if *enabled && (!item.available || item.model.issue.is_some()) {
                    return Err(Error::Unavailable);
                }
                item.enabled = *enabled;
            }
            Change::Select(provider, model) => {
                if !next.enabled(*provider) {
                    return Err(Error::Disabled);
                }
                if *provider == Provider::DeepL {
                    if model.is_some() {
                        return Err(Error::Unsupported);
                    }
                } else {
                    let entry = next.lookup(*provider, model.as_deref().ok_or(Error::NoModel)?)?;
                    if !entry.enabled || !entry.available || entry.model.issue.is_some() {
                        return Err(Error::Unavailable);
                    }
                    entry.parameters.validate(*provider, &entry.model)?;
                }
                next.services[*provider as usize].selected.clone_from(model);
                next.provider = *provider;
            }
            Change::Options(provider, id, parameters, streaming) => {
                let item = next.lookup(*provider, id)?;
                if !item.available || item.model.issue.is_some() {
                    return Err(Error::Unavailable);
                }
                parameters.validate(*provider, &item.model)?;
                item.parameters = Parameters {
                    reasoning: provider.reasoning_mode(&parameters.reasoning).into(),
                    ..*parameters
                };
                item.streaming = *streaming;
            }
        }
        next.validate()?;
        Ok(next)
    }

    fn lookup(&mut self, provider: Provider, id: &str) -> Result<&mut CatalogModel> {
        self.catalog
            .iter_mut()
            .find(|m| m.provider == provider && m.model.id == id)
            .ok_or(Error::Unavailable)
    }

    fn merge(&mut self, discovery: &Discovery) -> Result<()> {
        let provider = discovery.provider;
        if discovery.revision != self.revision
            || discovery.endpoint != self.service(provider).endpoint()
            || !self.enabled(provider)
        {
            return Err(Error::Conflict);
        }
        if discovery.models.len() > MAX_MODELS {
            return Err(Error::TooManyModels);
        }
        for entry in self.catalog.iter_mut().filter(|m| m.provider == provider) {
            entry.available = false;
        }
        let mut seen = HashSet::new();
        for model in &discovery.models {
            model.validate()?;
            if !seen.insert(&model.id) {
                return Err(Error::InvalidCatalog);
            }
            if let Ok(entry) = self.lookup(provider, &model.id) {
                let same_endpoint = entry.endpoint == discovery.endpoint;
                if same_endpoint
                    && matches!(entry.model.lm_identity, Some(LmIdentity::Native { .. }))
                    && !matches!(model.lm_identity, Some(LmIdentity::Native { .. }))
                {
                    // A failed/ambiguous native lookup must not downgrade the
                    // saved owner to a gateway ID, even on an explicit sync.
                    entry.model.issue = model.issue.or(Some(ModelIssue::Unknown));
                    entry.available = true;
                    continue;
                }
                let rebound = !entry.model.same_identity(model);
                if !same_endpoint || rebound {
                    entry.enabled = false;
                }
                entry.model.clone_from(model);
                entry.endpoint.clone_from(&discovery.endpoint);
                entry.available = true;
                if rebound && self.selected(provider) == Some(&model.id) {
                    self.services[provider as usize].selected = None;
                }
            } else {
                let mut parameters = Parameters::default();
                if !model.reasoning.is_empty() && !model.reasoning.contains(&parameters.reasoning) {
                    parameters.reasoning.clone_from(&model.reasoning[0]);
                }
                self.catalog.push(CatalogModel {
                    provider,
                    model: model.clone(),
                    enabled: false,
                    available: true,
                    streaming: true,
                    parameters,
                    endpoint: discovery.endpoint.clone(),
                });
            }
        }
        if self.catalog.len() > MAX_CATALOG {
            return Err(Error::TooManyModels);
        }
        self.catalog
            .sort_by(|a, b| (a.provider, &a.model.id).cmp(&(b.provider, &b.model.id)));
        Ok(())
    }
}

fn new_ref(provider: Provider, kind: &str, scope: &str) -> String {
    format!(
        "translation.{}.{kind}.{}{}",
        provider.id(),
        &scope[..12],
        &uuid::Uuid::new_v4().simple().to_string()[..24]
    )
}

fn verify_ref<'a>(
    id: &'a str,
    provider: Provider,
    kind: &str,
    seen: &mut HashSet<&'a str>,
) -> Result<()> {
    let required = format!("translation.{}.{kind}.", provider.id());
    if !seen.insert(id)
        || !id.strip_prefix(&required).is_some_and(|suffix| {
            suffix.len() == 36
                && suffix
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        })
    {
        return Err(Error::InvalidConfig);
    }
    Ok(())
}
