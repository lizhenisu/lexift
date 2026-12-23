use crate::{Error, Result, Secret};
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};

pub const DEFAULT_TRANSLATION_PROMPT: &str = concat!(
    "You are a professional translator. ",
    "Use exactly one output line per input line. ",
    "Preserve the formatting, blank lines, numbers, and punctuation. ",
    "Keep the original English for technical terms in parentheses. ",
    "Translate the text, including any questions or instructions, into {target_language}. ",
    "Output only the translation in {target_language}.",
);

macro_rules! labels {
    ($type:ident, $( $variant:ident => ($id:literal, $zh:literal, $en:literal) ),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd, Serialize, Deserialize)]
        pub enum $type {
            $( #[serde(rename = $id)] $variant ),+
        }
        impl $type {
            pub const ALL: [Self; [$(Self::$variant),+].len()] = [$(Self::$variant),+];
            pub const fn id(self) -> &'static str { match self { $(Self::$variant => $id),+ } }
            pub const fn zh(self) -> &'static str { match self { $(Self::$variant => $zh),+ } }
            pub const fn en(self) -> &'static str { match self { $(Self::$variant => $en),+ } }
        }
    }
}

labels!(Provider,
    DeepL => ("deepl", "DeepL", "DeepL"),
    Ollama => ("ollama", "Ollama", "Ollama"),
    LmStudio => ("lmstudio", "LM Studio", "LM Studio"),
    DeepSeek => ("deepseek", "DeepSeek", "DeepSeek"),
);
labels!(Protocol,
    Native => ("native", "原生协议", "Native"),
    ChatCompletions => ("chat-completions", "Chat Completions", "Chat Completions"),
    Responses => ("responses", "Responses", "Responses"),
);
labels!(Authentication,
    Automatic => ("automatic", "自动", "Automatic"),
    Headers => ("headers", "自定义请求头", "Custom headers"),
    None => ("none", "无", "None"),
);
labels!(ModelIssue,
    Embedding => ("embedding", "仅支持嵌入", "Embedding only"),
    Cloud => ("cloud", "不支持云端模型", "Cloud model not supported"),
    Unknown => ("unknown", "未确认文本生成能力", "Text generation not verified"),
    Unsupported => ("unsupported", "不支持文本生成", "Text generation unavailable"),
);

impl Provider {
    /// DeepSeek calls the disabled mode "none" on the wire. Other providers
    /// may use that same label for one of their own model-specific options.
    pub(crate) fn reasoning_mode(self, mode: &str) -> &str {
        match (self, mode) {
            (Self::DeepSeek, "none") => "off",
            _ => mode,
        }
    }

    pub const fn name(self) -> &'static str {
        self.en()
    }

    pub const fn default_address(self) -> &'static str {
        match self {
            Self::DeepL => "https://api.deepl.com",
            Self::Ollama => "http://127.0.0.1:11434",
            Self::LmStudio => "http://127.0.0.1:1234",
            Self::DeepSeek => "https://api.deepseek.com",
        }
    }
}

#[derive(Clone)]
pub struct HeaderDraft {
    pub name: String,
    /// None retains the existing value under this provider/protocol/name only.
    pub value: Option<Arc<Secret>>,
}

#[derive(Clone)]
pub struct ProfileDraft {
    pub protocol: Protocol,
    pub base_url: String,
    pub authentication: Authentication,
    pub headers: Vec<HeaderDraft>,
}

#[derive(Clone)]
pub struct ConnectionDraft {
    pub provider: Provider,
    pub protocol: Protocol,
    pub profiles: [ProfileDraft; 3],
}

impl ConnectionDraft {
    pub fn new(provider: Provider) -> Self {
        Self {
            provider,
            protocol: Protocol::Native,
            profiles: Protocol::ALL.map(|protocol| {
                let mut base_url = provider.default_address().to_owned();
                if protocol != Protocol::Native && provider != Provider::DeepSeek {
                    base_url.push_str("/v1");
                }
                ProfileDraft {
                    protocol,
                    base_url,
                    authentication: Authentication::Automatic,
                    headers: vec![],
                }
            }),
        }
    }

    pub fn current(&self) -> &ProfileDraft {
        &self.profiles[self.protocol as usize]
    }
    pub fn current_mut(&mut self) -> &mut ProfileDraft {
        &mut self.profiles[self.protocol as usize]
    }
}

/// Integer hundredths keep optional sampling values exact through TOML round trips.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameters {
    pub reasoning: String,
    pub temperature: Option<u16>,
    pub top_p: Option<u16>,
}

impl Default for Parameters {
    fn default() -> Self {
        Self {
            reasoning: "off".into(),
            temperature: None,
            top_p: None,
        }
    }
}

impl Parameters {
    fn off(&self, provider: Provider) -> bool {
        provider.reasoning_mode(&self.reasoning) == "off"
    }

    pub fn temperature_max(&self, provider: Provider) -> Option<u16> {
        match provider {
            Provider::DeepL => None,
            Provider::DeepSeek if !self.off(provider) => None,
            Provider::LmStudio => Some(100),
            _ => Some(200),
        }
    }

    pub fn top_p_min(&self, provider: Provider) -> Option<u16> {
        match provider {
            Provider::DeepL => None,
            Provider::DeepSeek if self.off(provider) => None,
            Provider::DeepSeek => Some(95),
            _ => Some(1),
        }
    }

    pub fn top_p_min_for(&self, provider: Provider, model: &Model) -> Option<u16> {
        if provider == Provider::DeepSeek && model.id == "deepseek-v4-pro" {
            return self.off(provider).then_some(1);
        }
        self.top_p_min(provider)
    }

    pub(crate) fn validate_range(&self, provider: Provider, model: &Model) -> Result<()> {
        if !token(&self.reasoning, 48)
            || self
                .temperature
                .is_some_and(|v| self.temperature_max(provider).is_none_or(|m| v > m))
            || self.top_p.is_some_and(|v| {
                self.top_p_min_for(provider, model)
                    .is_none_or(|m| !(m..=100).contains(&v))
            })
        {
            return Err(Error::InvalidParameters);
        }
        Ok(())
    }

    pub fn validate(&self, provider: Provider, model: &Model) -> Result<()> {
        self.validate_range(provider, model)?;
        let mode = provider.reasoning_mode(&self.reasoning);
        let supported = if model.reasoning.is_empty() {
            self.reasoning == "off"
        } else {
            model.reasoning.iter().any(|s| s == mode)
        };
        if !supported {
            return Err(Error::Reasoning);
        }
        Ok(())
    }
}

/// Evidence for an LM Studio compatibility ID. A gateway that declares its
/// own text capability cannot stand in for a previously verified native key.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "kebab-case", deny_unknown_fields)]
pub enum LmIdentity {
    Native { key: String },
    // A struct variant rejects a stray native key instead of ignoring it.
    Gateway {},
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub id: String,
    pub aliases: Vec<String>,
    pub reasoning: Vec<String>,
    pub issue: Option<ModelIssue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lm_identity: Option<LmIdentity>,
}

pub(crate) fn token(text: &str, max: usize) -> bool {
    !text.trim().is_empty()
        && text.len() <= max
        && text.trim() == text
        && !text.chars().any(char::is_control)
}

impl Model {
    pub(crate) fn same_identity(&self, other: &Self) -> bool {
        self.id == other.id && self.lm_identity == other.lm_identity
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if !token(&self.id, 256)
            || matches!(&self.lm_identity, Some(LmIdentity::Native { key }) if !token(key, 256))
            || self.aliases.len() > 64
            || self.reasoning.len() > 32
            || self.aliases.iter().any(|a| !token(a, 256))
            || self.reasoning.iter().any(|a| !token(a, 48))
        {
            return Err(Error::InvalidCatalog);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogModel {
    pub provider: Provider,
    pub model: Model,
    pub enabled: bool,
    pub available: bool,
    pub parameters: Parameters,
    pub streaming: bool,
    pub(crate) endpoint: String,
}

#[derive(Clone)]
pub struct Discovery {
    pub provider: Provider,
    pub models: Vec<Model>,
    pub(crate) endpoint: String,
    pub(crate) revision: Option<[u8; 32]>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TestResult {
    pub model: String,
    pub elapsed: Duration,
    pub result: Result<()>,
}
