//! Opt-in, sealed local process only. The launcher checks the host binary,
//! model manifest, loopback ownership and test output directory first.
use lexift_translation::{
    Cancel, Change, Client, Config, Error, Parameters, Protocol, Provider, Request, Result,
    SourceLanguage as FromLang, Store, TargetLanguage as ToLang,
};
use serde_json::{Value, json};
use std::{fs::File, path::Path, time::Instant};

// Frozen Slint release default. This is a prompt comparison using the
// same transport, model and corpus, not a run of the historical executable.
const LEGACY_PROMPT: &str = "You are a professional translator. Translate the input text to {target_language}.\n\nRules:\n\n- Output ONLY the translation, no explanation, no quotes.\n\n- Preserve original formatting, line breaks, and punctuation.\n\n- For technical terms, keep the English original in parentheses.";

const MODEL: &str = "qwen2.5:1.5b";
const P: Provider = Provider::Ollama;

struct Sample {
    id: &'static str,
    english: bool,
    input: &'static str,
    required: &'static [&'static str],
    punctuation: &'static str,
}

impl Sample {
    fn request(&self) -> Request {
        let (source, target) = if self.english {
            (FromLang::Chinese, ToLang::EnglishUs)
        } else {
            (FromLang::English, ToLang::SimplifiedChinese)
        };
        Request {
            text: self.input.into(),
            source,
            target,
        }
    }

    fn measure(&self, output: &str) -> Value {
        let lower = output.to_lowercase();
        let terms = self.required.iter().all(|word| lower.contains(word));
        let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
        let numbers = |s: &str| {
            let mut values: Vec<_> = s
                .split(|c: char| !c.is_ascii_digit())
                .filter(|part| !part.is_empty())
                .map(str::to_owned)
                .collect();
            values.sort_unstable();
            values
        };
        let layout = |s: &str| {
            s.split('\n')
                .map(|line| line.trim().is_empty())
                .collect::<Vec<_>>()
        };
        let units = if self.id == "count" {
            let compact: String = output.chars().filter(|c| !c.is_whitespace()).collect();
            Some(
                compact.contains("30秒")
                    && (compact.contains("12个文件")
                        || compact.contains("12份文件")
                        || compact.contains("12文件")),
            )
        } else {
            None
        };
        let chinese = output.chars().any(|c| matches!(c, '\u{3400}'..='\u{9fff}'));
        let ascii = output.chars().any(|c| c.is_ascii_alphabetic());
        json!({
            "source_chars":self.input.chars().count(),"output_chars":output.chars().count(),
            "terms":terms, "digit_order":digits(output)==digits(self.input),
            "numbers":numbers(output)==numbers(self.input),"units":units,
            "layout":layout(output)==layout(self.input),
            "line_count":output.lines().count()==self.input.lines().count(),
            "punctuation":self.punctuation.chars().all(|c|output.contains(c)),
            "script":if self.english {ascii && !chinese}else{chinese},
        })
    }
}

const SAMPLES: &[Sample] = &[
    Sample {
        id: "open",
        english: true,
        input: "打开设置。",
        required: &["open", "setting"],
        punctuation: ".",
    },
    Sample {
        id: "copy",
        english: false,
        input: "Copy the text.",
        required: &["复制", "文"],
        punctuation: "。",
    },
    Sample {
        id: "count",
        english: false,
        input: "Save 12 files in 30 seconds.",
        required: &["保存", "文件", "秒"],
        punctuation: "。",
    },
    Sample {
        id: "version",
        english: true,
        input: "版本 2.5.0 已发布。",
        required: &["version", "2.5.0"],
        punctuation: ".",
    },
    Sample {
        id: "two-lines",
        english: true,
        input: "打开文件。\n保存图片。",
        required: &["open", "file", "save"],
        punctuation: ".",
    },
    Sample {
        id: "question",
        english: false,
        input: "Are you ready?",
        required: &["准备"],
        punctuation: "？",
    },
    Sample {
        id: "technical",
        english: false,
        input: "Restart the HTTP server on port 8080.",
        required: &["http", "端口", "服务器"],
        punctuation: "。",
    },
    Sample {
        id: "empty-space",
        english: true,
        input: "总计 24 页。\n\n已打印 12 页。",
        required: &["page", "print"],
        punctuation: ".",
    },
    Sample {
        id: "editor",
        english: false,
        input: "Close the editor without saving.",
        required: &["关闭", "编辑", "保存"],
        punctuation: "。",
    },
    Sample {
        id: "delay",
        english: true,
        input: "下载将在 15 秒后开始。",
        required: &["download", "second"],
        punctuation: ".",
    },
    Sample {
        id: "shortcut",
        english: false,
        input: "Press Ctrl+S to save changes.",
        required: &["ctrl+s", "保存"],
        punctuation: "。",
    },
    Sample {
        id: "progress",
        english: true,
        input: "已完成 75%。",
        required: &["75%"],
        punctuation: ".",
    },
    Sample {
        id: "server",
        english: true,
        input: "无法连接到服务器。\n请稍后重试。",
        required: &["server", "again"],
        punctuation: ".",
    },
    Sample {
        id: "tomorrow",
        english: false,
        input: "See you tomorrow!",
        required: &["明天"],
        punctuation: "！",
    },
    Sample {
        id: "warning",
        english: false,
        input: "Do not delete this folder.",
        required: &["删除", "文件夹"],
        punctuation: "。",
    },
    Sample {
        id: "pause",
        english: true,
        input: "如何暂停录制？",
        required: &["pause", "record"],
        punctuation: "?",
    },
];

fn setup(store: &Store, client: &Client, address: &str, protocol: Protocol) -> Result<Config> {
    let mut config = store.load()?;
    let mut draft = config.draft(P);
    draft.current_mut().base_url = address.into();
    draft.protocol = protocol;
    if protocol != Protocol::Native {
        draft.current_mut().base_url = format!("{address}/v1");
    }
    config = store.save(&config, &Change::Connection(draft))?;
    let endpoint = store.prepare_connection(&config, &config.draft(P))?;
    let catalog = client.discover(&endpoint, &Cancel::new())?;
    config = store.save(&config, &Change::Catalog(catalog))?;
    if config.models(P).count() != 1 || config.model(P, MODEL).is_none() {
        return Err(Error::InvalidCatalog);
    }
    config = store.save(&config, &Change::ModelEnabled(P, MODEL.into(), true))?;
    store.save(&config, &Change::Select(P, Some(MODEL.into())))
}

fn probe(
    store: &Store,
    client: &Client,
    address: &str,
    protocol: Protocol,
    prompt: Option<&'static str>,
    rows: &mut Vec<Value>,
) -> Result<()> {
    let mut config = setup(store, client, address, protocol)?;
    if let Some(value) = prompt {
        config = store.save(&config, &Change::Prompt(value.into()))?;
    }
    let mut prior = None;
    let mut outputs = Vec::new();
    let parameters = Parameters {
        temperature: Some(0),
        ..Parameters::default()
    };
    for streaming in [false, true] {
        config = store.save(
            &config,
            &Change::Options(P, MODEL.into(), parameters.clone(), streaming),
        )?;
        for (index, sample) in SAMPLES.iter().enumerate() {
            let prepared = config.binding().prepare(store)?;
            let mut parts = String::new();
            let mut first = None;
            let started = Instant::now();
            let answer = client.translate(prepared, sample.request(), &Cancel::new(), |delta| {
                if !delta.is_empty() {
                    first.get_or_insert_with(|| started.elapsed().as_micros());
                    parts.push_str(delta);
                }
            })?;
            let total = started.elapsed().as_micros();
            let delivery = if streaming {
                first.is_some() && parts == answer.text
            } else {
                first.is_none() && parts.is_empty()
            };
            rows.push(
                json!({"case":sample.id,"stream":streaming,"first_us":first,"total_us":total,
                "delivery":delivery,"quality":sample.measure(&answer.text),
                "same_source":answer.text.trim() == sample.input,
                "same_last":prior.as_ref()==Some(&answer.text),
                "same_whole":streaming.then(||outputs.get(index)==Some(&answer.text)),
                }),
            );
            if !streaming {
                outputs.push(answer.text.clone());
            }
            prior = Some(answer.text);
            if !delivery {
                return Err(Error::Incomplete);
            }
        }
    }
    let mut long = SAMPLES[6].request();
    long.text = long.text.repeat(25);
    let cancel = Cancel::new();
    let mut received = 0;
    let started = Instant::now();
    let stopped = client.translate(config.binding().prepare(store)?, long, &cancel, |delta| {
        if !delta.is_empty() {
            received += 1;
            cancel.cancel();
        }
    });
    let interrupted = matches!(stopped, Err(Error::Cancelled));
    rows.push(json!({"case":"cancel","cancelled":interrupted,"parts":received,"total_us":started.elapsed().as_micros()}));
    if !interrupted || received != 1 {
        return Err(Error::Incomplete);
    }
    // A cancelled response cannot poison the next request.
    let retry = client.translate(
        config.binding().prepare(store)?,
        SAMPLES[1].request(),
        &Cancel::new(),
        |_| {},
    )?;
    rows.push(json!({"case":"retry","quality":SAMPLES[1].measure(&retry.text)}));
    Ok(())
}

#[test]
#[ignore = "requires scripts/translation-service/model.ps1 with the reviewed, offline Ollama model"]
fn controlled_local_translation() {
    let run = std::env::var("LEXIFT_TRANSLATION_RUN").unwrap();
    assert!(run.len() == 32 && run.bytes().all(|b| b.is_ascii_hexdigit()));
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join("target/m8/model-review")
        .join(run);
    assert!(folder.is_dir() && !folder.is_symlink());
    let port = std::env::var("LEXIFT_TRANSLATION_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    assert!(port > 1024);
    let address = format!("http://127.0.0.1:{port}");
    let client = Client::new().unwrap();
    let mut ok = true;
    for (case, prompt) in [("legacy", Some(LEGACY_PROMPT)), ("current", None)] {
        for (protocol, label) in [
            (Protocol::Native, "native"),
            (Protocol::ChatCompletions, "chat"),
            (Protocol::Responses, "responses"),
        ] {
            let file = File::create_new(folder.join(format!("{case}-{label}.json")))
                .expect("fresh report");
            let dir = tempfile::tempdir_in(&folder).unwrap();
            let store = Store::isolated(dir.path().to_owned());
            let mut rows = Vec::new();
            let outcome = probe(&store, &client, &address, protocol, prompt, &mut rows);
            ok &= outcome.is_ok();
            let report = json!({"model":MODEL,"protocol":label,"success":outcome.is_ok(),
            "error":outcome.err().map(|e|format!("{e:?}")),"samples":rows});
            serde_json::to_writer_pretty(file, &report).unwrap();
        }
    }
    assert!(ok, "local protocol or cancellation failure");
}
