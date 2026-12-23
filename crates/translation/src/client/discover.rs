use super::{
    Endpoint, PreparedConnection,
    http::{Http, list_path},
};
use crate::{
    Error, LmIdentity, Model, ModelIssue, Protocol, Provider, Result, validation::MAX_MODELS,
};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) fn remote(entry: &Value) -> bool {
    ["remote_model", "remote_host"]
        .iter()
        .any(|key| entry[key].as_str().is_some_and(|s| !s.is_empty()))
}

fn reasoning(p: Provider, profile: Protocol, entry: &Value) -> Vec<String> {
    let raw = match (p, profile) {
        (Provider::LmStudio, Protocol::Native) => {
            &entry["capabilities"]["reasoning"]["allowed_options"]
        }
        (Provider::Ollama, Protocol::Native) => &entry["thinking"]["values"],
        (Provider::DeepSeek, Protocol::Native | Protocol::ChatCompletions) => {
            &entry["effort"]["supported_levels"]
        }
        _ => return vec![],
    };
    let mut seen = HashSet::new();
    let mut choices = vec![];
    if p == Provider::DeepSeek {
        seen.insert("off");
        choices.push("off".into());
    }
    for value in raw.as_array().into_iter().flatten() {
        let label = match value {
            Value::Bool(true) if p == Provider::Ollama => "on",
            Value::Bool(false) if p == Provider::Ollama => "off",
            Value::String(s) => p.reasoning_mode(s),
            _ => continue,
        };
        if seen.insert(label) {
            choices.push(label.into());
        }
    }
    choices
}

fn issue(ep: &Endpoint, entry: &Value, details: &Value) -> Option<ModelIssue> {
    let caps = details["capabilities"].as_array();
    let capability = |s: &str| caps.is_some_and(|items| items.iter().any(|v| v == s));
    if ep.provider == Provider::Ollama && (remote(entry) || remote(details)) {
        return Some(ModelIssue::Cloud);
    }
    if entry["type"] == "embedding"
        || entry["capabilities"]["embedding"] == true
        || capability("embedding") && !capability("completion")
    {
        return Some(ModelIssue::Embedding);
    }
    if ep.protocol != Protocol::Native {
        return (ep.provider != Provider::DeepSeek
            && entry["type"] != "llm"
            && entry["capabilities"]["text_generation"] != true)
            .then_some(ModelIssue::Unknown);
    }
    match ep.provider {
        Provider::Ollama if !capability("completion") => Some(ModelIssue::Unsupported),
        Provider::LmStudio if entry["type"] != "llm" => Some(ModelIssue::Unknown),
        _ => None,
    }
}

fn list<'a>(endpoint: &Endpoint, value: &'a Value) -> Result<&'a [Value]> {
    let key = if endpoint.protocol == Protocol::Native
        && matches!(endpoint.provider, Provider::Ollama | Provider::LmStudio)
    {
        "models"
    } else {
        "data"
    };
    let entries = value[key].as_array().ok_or(Error::InvalidCatalog)?;
    if entries.len() > MAX_MODELS {
        return Err(Error::TooManyModels);
    }
    Ok(entries)
}

impl Http {
    pub(super) async fn check(&self, ep: &Endpoint) -> Result<()> {
        let result = self.json(ep, list_path(ep), None, self.discovery).await?;
        if ep.provider == Provider::DeepL {
            if !result["character_count"].is_u64() {
                return Err(Error::InvalidResponse);
            }
        } else {
            list(ep, &result)?;
        }
        Ok(())
    }

    async fn catalog(&self, ep: &Endpoint) -> Result<Vec<Model>> {
        if ep.provider == Provider::DeepL {
            return Err(Error::Unsupported);
        }
        let response = self.json(ep, list_path(ep), None, self.discovery).await?;
        let entries = list(ep, &response)?;
        let mut seen = HashSet::new();
        let mut models = Vec::with_capacity(entries.len());
        for entry in entries {
            let field = match (ep.provider, ep.protocol) {
                (Provider::Ollama, Protocol::Native) => "name",
                (Provider::LmStudio, Protocol::Native) => "key",
                _ => "id",
            };
            let id = entry[field].as_str().ok_or(Error::InvalidCatalog)?;
            if !crate::model::token(id, 256) || !seen.insert(id) {
                return Err(Error::InvalidCatalog);
            }
            let details;
            let metadata = if ep.provider == Provider::Ollama
                && ep.protocol == Protocol::Native
                && !remote(entry)
            {
                details = self
                    .json(ep, "/api/show", Some(json!({"model":id})), self.discovery)
                    .await?;
                &details
            } else {
                entry
            };
            let aliases = entry["loaded_instances"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|instance| instance["id"].as_str().map(str::to_owned))
                .take(65)
                .collect();
            let issue = issue(ep, entry, metadata);
            let model = Model {
                id: id.to_owned(),
                aliases,
                reasoning: reasoning(ep.provider, ep.protocol, metadata),
                issue,
                lm_identity: (ep.provider == Provider::LmStudio
                    && ep.protocol != Protocol::Native
                    && issue.is_none())
                .then_some(LmIdentity::Gateway {}),
            };
            model.validate()?;
            models.push(model);
        }
        models.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(models)
    }

    /// Only a unique ID or loaded instance can match. Display labels and
    /// cross-origin native endpoints never validate an unknown model.
    pub(super) async fn models(&self, connection: &PreparedConnection) -> Result<Vec<Model>> {
        tokio::time::timeout(self.discovery, async {
            let mut models = self.catalog(&connection.active).await?;
            if let Some(native) = &connection.native
                && let Ok(known) = self.catalog(native).await
            {
                for item in &mut models {
                    if matches!(item.issue, Some(ModelIssue::Embedding | ModelIssue::Cloud)) {
                        continue;
                    }
                    let mut matches = known
                        .iter()
                        .filter(|m| m.id == item.id || m.aliases.contains(&item.id));
                    if let Some(m) = matches.next() {
                        if matches.next().is_some() {
                            item.issue = Some(ModelIssue::Unknown);
                            item.lm_identity = None;
                        } else {
                            item.issue = m.issue;
                            if connection.active.provider == Provider::LmStudio {
                                item.lm_identity = Some(LmIdentity::Native { key: m.id.clone() });
                            }
                        }
                    }
                }
            }
            Ok(models)
        })
        .await
        .map_err(|_| Error::Timeout)?
    }
}
