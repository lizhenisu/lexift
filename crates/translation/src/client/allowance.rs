//! Opt-in validation of the ordinary translation path, compiled only into
//! the Windows unit test target. No application profile, ambient API keys,
//! user text, configurable endpoints, or saved translations are used.
use super::*;
use serde_json::{Value, json};
use std::sync::Mutex;

mod session;
mod tests;

const FLASH: &str = "deepseek-flash";
const SAMPLES: [&str; 2] = [
    "Train 17 arrives at platform 4.\nGate 9 is closed.",
    "请保存 12 个文件。\n版本 42 已就绪。",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Service {
    Free,
    Pro,
    Flash,
}

impl Service {
    fn provider(self) -> Provider {
        match self {
            Self::Free | Self::Pro => Provider::DeepL,
            Self::Flash => Provider::DeepSeek,
        }
    }

    fn base(self) -> &'static str {
        match self {
            Self::Free => "https://api-free.deepl.com",
            Self::Pro => "https://api.deepl.com",
            Self::Flash => "https://api.deepseek.com",
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Used {
    lists: usize,
    posts: usize,
    characters: usize,
}

pub(super) struct Budget {
    service: Service,
    calls: usize,
    tokens: usize,
    used: Mutex<Used>,
}

fn require(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(Error::Restricted)
}

impl Budget {
    fn parse(text: &str) -> Result<Self> {
        let mut words = text.split_ascii_whitespace();
        let service = match words.next() {
            Some("DeepLFree" | "DeepLAuto") => Service::Free,
            Some("DeepLPro") => Service::Pro,
            Some("DeepSeekFlash") => Service::Flash,
            _ => return Err(Error::Restricted),
        };
        let mut count = || {
            words
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or(Error::Restricted)
        };
        let (calls, lists, characters, tokens) = (count()?, count()?, count()?, count()?);
        require(words.next().is_none() && (1..=SAMPLES.len()).contains(&calls))?;
        if service == Service::Flash {
            require(lists == calls && characters == 0 && (1..=256).contains(&tokens))?;
        } else {
            let needed = SAMPLES[..calls]
                .iter()
                .map(|s| s.chars().count())
                .sum::<usize>();
            require(lists == 0 && tokens == 0 && (needed..=200).contains(&characters))?;
        }
        Ok(Self {
            service,
            calls,
            tokens,
            used: Mutex::default(),
        })
    }

    /// Called before the HTTP builder adds any authorization header. Charge
    /// once, including transport failures, and never credit unused responses.
    pub(super) fn reserve(
        &self,
        ep: &Endpoint,
        url: &str,
        mut body: Option<Value>,
    ) -> Result<Option<Value>> {
        let base = self.service.base();
        require(
            ep.provider == self.service.provider()
                && ep.protocol == Protocol::Native
                && ep.base == base
                && ep.headers.is_empty()
                && ep.key.is_some()
                && !ep.isolated,
        )?;
        let mut used = self.used.lock().map_err(|_| Error::Restricted)?;
        require(used.posts < self.calls)?;
        let i = used.posts;
        match self.service {
            Service::Pro | Service::Free => {
                let (source, target) = languages(i);
                require(
                    url == format!("{base}/v2/translate")
                        && body.as_ref()
                            == Some(&json!({
                                "text":[SAMPLES[i]], "source_lang":source.deepl_code(), "target_lang":target.deepl_code()
                            })),
                )?;
            }
            Service::Flash if body.is_none() => {
                require(url == format!("{base}/models") && used.lists == i)?;
                used.lists += 1;
                return Ok(None);
            }
            Service::Flash => {
                let payload = body.as_mut().ok_or(Error::Restricted)?;
                let (source, target) = languages(i);
                let mut system =
                    DEFAULT_TRANSLATION_PROMPT.replace("{target_language}", target.en());
                system.push_str(&format!("\n\nSource language: {}.", source.en()));
                require(
                    used.lists == i + 1
                        && url == format!("{base}/chat/completions")
                        && payload
                            == &json!({
                                "model":FLASH, "stream":true, "reasoning_effort":"none",
                                "messages":[{"role":"system","content":system},{"role":"user","content":SAMPLES[i]}]
                            }),
                )?;
                payload["max_tokens"] = json!(self.tokens);
            }
        }
        used.posts += 1;
        used.characters += SAMPLES[i].chars().count();
        Ok(body)
    }
}

fn languages(index: usize) -> (SourceLanguage, TargetLanguage) {
    if index == 0 {
        (SourceLanguage::English, TargetLanguage::SimplifiedChinese)
    } else {
        (SourceLanguage::Chinese, TargetLanguage::EnglishUs)
    }
}

fn endpoint(service: Service, key: Arc<Secret>) -> Endpoint {
    Endpoint {
        provider: service.provider(),
        protocol: Protocol::Native,
        base: service.base().into(),
        key: Some(key),
        headers: vec![],
        isolated: false,
    }
}

fn prepare(service: Service, key: Arc<Secret>) -> Prepared {
    let selection = (service == Service::Flash).then(|| CatalogModel {
        provider: Provider::DeepSeek,
        model: Model {
            id: FLASH.to_owned(),
            aliases: vec![],
            reasoning: vec!["off".into()],
            issue: None,
            lm_identity: None,
        },
        enabled: true,
        available: true,
        parameters: Parameters::default(),
        streaming: true,
        endpoint: service.base().into(),
    });
    Prepared {
        connection: PreparedConnection {
            active: endpoint(service, key),
            native: None,
            endpoint: service.base().into(),
            revision: None,
        },
        selection,
        prompt: DEFAULT_TRANSLATION_PROMPT.into(),
    }
}

fn quality(i: usize, answer: &str) -> bool {
    let mut lines = answer.trim().lines();
    let (Some(a), Some(b), None) = (lines.next(), lines.next(), lines.next()) else {
        return false;
    };
    let has = |line: &str, alternatives: &[&str]| alternatives.iter().any(|s| line.contains(s));
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    if digits(answer) != digits(SAMPLES[i]) {
        return false;
    }
    if i == 0 {
        a.contains("17")
            && a.contains('4')
            && has(a, &["列车", "火车"])
            && has(a, &["到达", "抵达", "到站"])
            && has(a, &["站台", "月台"])
            && b.contains('9')
            && has(b, &["门", "口", "通道"])
            && has(b, &["关", "封闭", "停用", "暂停使用"])
    } else {
        let (a, b) = (a.to_lowercase(), b.to_lowercase());
        a.contains("12")
            && a.contains("save")
            && a.contains("file")
            && b.contains("42")
            && b.contains("version")
            && b.contains("ready")
    }
}

fn run() -> Result<()> {
    let (budget, key) = session::authorized()?;
    let key = Arc::new(key);
    let budget = Arc::new(budget);
    let mut client = Client::new()?;
    client.acceptance = Some(budget.clone());
    let mut failures = 0;
    for (i, &text) in SAMPLES.iter().take(budget.calls).enumerate() {
        let (source, target) = languages(i);
        let start = Instant::now();
        let mut events = 0;
        let response = client.translate(
            prepare(budget.service, key.clone()),
            Request {
                text: text.into(),
                source,
                target,
            },
            &Cancel::new(),
            |_| events += 1,
        );
        let used = *budget.used.lock().map_err(|_| Error::Restricted)?;
        println!(
            "Sample {} calls {} lists {} scalars {} progress {} ms {}",
            i + 1,
            used.posts,
            used.lists,
            used.characters,
            events,
            start.elapsed().as_millis()
        );
        let result = response?;
        let matched = quality(i, &result.text);
        println!(
            "Format and anchors {}",
            if matched { "passed" } else { "failed" }
        );
        if !matched {
            failures += 1;
        }
    }
    if failures > 0 {
        return Err(Error::InvalidResponse);
    }
    Ok(())
}

#[test]
#[ignore = "requires explicit provider and budget consent plus a dedicated session entry"]
fn approved_online_translation() {
    if let Err(error) = run() {
        panic!("Translation verification stopped: {error:?}");
    }
}
