//! Opt-in, sealed local process only. The launcher checks the host binary,
//! model manifest, loopback ownership and test output directory first.
use lexift_translation::{
    Cancel, Change, Client, Config, Error, Parameters, Protocol, Provider, Result,
    SourceLanguage as FromLang, Store,
};
use serde_json::{Value, json};
use std::{fs::File, path::Path, time::Instant};

#[path = "local_model/corpus.rs"]
mod corpus;
use corpus::{SAMPLES, Sample};
#[path = "local_model/experiment.rs"]
mod experiment;

// Frozen Slint release default. This is a prompt comparison using the
// same transport, model and corpus, not a run of the historical executable.
const LEGACY_PROMPT: &str = "You are a professional translator. Translate the input text to {target_language}.\n\nRules:\n\n- Output ONLY the translation, no explanation, no quotes.\n\n- Preserve original formatting, line breaks, and punctuation.\n\n- For technical terms, keep the English original in parentheses.";

const MODEL: &str = "qwen2.5:1.5b";
const P: Provider = Provider::Ollama;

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
    automatic: Option<&mut Vec<Value>>,
) -> Result<()> {
    let mut config = setup(store, client, address, protocol)?;
    if !store.is_isolated() || config.prompt != lexift_translation::DEFAULT_TRANSLATION_PROMPT {
        return Err(Error::InvalidConfig);
    }
    if let Some(value) = prompt {
        config = store.save(&config, &Change::Prompt(value.into()))?;
    }
    if config.prompt != prompt.unwrap_or(lexift_translation::DEFAULT_TRANSLATION_PROMPT) {
        return Err(Error::InvalidPrompt);
    }
    let extended = automatic.is_some();
    if let Some(defaults) = automatic {
        // No Change::Options yet: both independent passes use freshly
        // discovered streaming and sampling settings. Never select a winner.
        let mut series = experiment::Series::new(store, client, true, true);
        for _ in 0..2 {
            series.pass(&config, defaults)?;
        }
    }
    let mut fixed = experiment::Series::new(store, client, extended, false);
    let parameters = Parameters {
        temperature: Some(0),
        ..Parameters::default()
    };
    for streaming in [false, true] {
        config = store.save(
            &config,
            &Change::Options(P, MODEL.into(), parameters.clone(), streaming),
        )?;
        fixed.pass(&config, rows)?;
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
    let extended = match std::env::var("LEXIFT_TRANSLATION_EXPERIMENT") {
        Ok(version) if version == experiment::VERSION => true,
        Err(std::env::VarError::NotPresent) => false,
        _ => panic!("unknown local translation experiment"),
    };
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
    let profiles = if extended {
        experiment::PROFILES
    } else {
        &experiment::PROFILES[..2]
    };
    for &(case, prompt) in profiles {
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
            let mut defaults = Vec::new();
            let mut outcome = probe(
                &store,
                &client,
                &address,
                protocol,
                prompt,
                &mut rows,
                extended.then_some(&mut defaults),
            );
            // Preserve the first transport error and any partial rows even
            // when setup failed before the candidate could be installed.
            let mut observed = None;
            if extended {
                observed = store
                    .load()
                    .ok()
                    .filter(|cfg| {
                        cfg.prompt
                            == prompt.unwrap_or(lexift_translation::DEFAULT_TRANSLATION_PROMPT)
                    })
                    .map(|cfg| experiment::digest(&cfg.prompt));
                if outcome.is_ok() && observed.is_none() {
                    outcome = Err(Error::InvalidPrompt);
                }
            }
            ok &= outcome.is_ok();
            let mut report = json!({"model":MODEL,"protocol":label,"success":outcome.is_ok(),
            "error":outcome.err().map(|e|format!("{e:?}")),"samples":rows});
            if extended {
                report["experiment"] = json!({"version":experiment::VERSION, "profile":case,
                    "prompt_sha256":observed, "automatic":defaults});
            }
            serde_json::to_writer_pretty(file, &report).unwrap();
        }
    }
    assert!(ok, "local protocol or cancellation failure");
}
