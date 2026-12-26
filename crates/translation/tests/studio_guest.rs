//! This probe belongs to the air-gapped guest, never the operator desktop.
//! The launcher verifies the runtime, local GGUF, emulator state and listener.
#![cfg(windows)]
use lexift_translation::{
    Cancel, Change, Client, Config, Error, LmIdentity, Parameters, Protocol, Provider, Result,
    Store,
};
use serde_json::{Value, json};
use std::{env, fs::File, io::Write, path::Path, time::Instant};
#[path = "local_model/corpus.rs"]
mod corpus;
use corpus::SAMPLES;

const PROVIDER: Provider = Provider::LmStudio;
const ORIGIN: &str = "http://127.0.0.1:15447";
const IDENTIFIER: &str = "lexift-verified-qwen";
const CASES: usize = 8;

fn identity(run: &str, computer: &str, account: &str) -> bool {
    run.len() == 10
        && run.bytes().all(|b| matches!(b,b'a'..=b'f'|b'0'..=b'9'))
        && computer.eq_ignore_ascii_case(&format!("LX{run}"))
        && account.eq_ignore_ascii_case(&format!("LxGuest-{run}"))
}

fn selected(config: &Config, protocol: Protocol, native: Option<&str>) -> Result<String> {
    let mut choices = config.models(PROVIDER)
        .filter(|m|m.available && m.model.issue.is_none())
        .filter(|m| match protocol {
            Protocol::Native => m.model.aliases.iter().any(|a|a==IDENTIFIER)
                && m.model.lm_identity.is_none(),
            _ => matches!(&m.model.lm_identity,Some(LmIdentity::Native{key}) if Some(key.as_str())==native)
                && (m.model.id == IDENTIFIER || Some(m.model.id.as_str())==native),
        });
    let model = choices.next().ok_or(Error::Unavailable)?;
    if choices.next().is_some() {
        return Err(Error::InvalidCatalog);
    }
    Ok(model.model.id.clone())
}

fn catalog(
    store: &Store,
    client: &Client,
    protocol: Protocol,
    native: Option<&str>,
) -> Result<(Config, String)> {
    let mut config = store.load()?;
    let mut draft = config.draft(PROVIDER);
    draft.protocol = Protocol::Native;
    draft.current_mut().base_url = ORIGIN.into();
    draft.protocol = protocol;
    if protocol != Protocol::Native {
        draft.current_mut().base_url = format!("{ORIGIN}/v1");
    }
    config = store.save(&config, &Change::Connection(draft))?;
    let ep = store.prepare_connection(&config, &config.draft(PROVIDER))?;
    let models = client.discover(&ep, &Cancel::new())?;
    config = store.save(&config, &Change::Catalog(models))?;
    let id = selected(&config, protocol, native)?;
    config = store.save(&config, &Change::ModelEnabled(PROVIDER, id.clone(), true))?;
    config = store.save(&config, &Change::Select(PROVIDER, Some(id.clone())))?;
    if config.selected(PROVIDER) != Some(id.as_str())
        || !config.is_ready(PROVIDER)
        || !store.is_isolated()
        || config.prompt != lexift_translation::DEFAULT_TRANSLATION_PROMPT
    {
        return Err(Error::InvalidConfig);
    }
    Ok((config, id))
}

fn record(file: &mut File, row: Value) -> Result<()> {
    writeln!(file, "{row}")
        .and_then(|_| file.flush())
        .map_err(|_| Error::Storage)
}

fn translations(
    client: &Client,
    store: &Store,
    mut config: Config,
    id: String,
    file: &mut File,
    route: &str,
) -> Result<()> {
    let opts = Parameters {
        temperature: Some(0),
        ..Default::default()
    };
    for stream in [false, true] {
        config = store.save(
            &config,
            &Change::Options(PROVIDER, id.clone(), opts.clone(), stream),
        )?;
        let active = config.model(PROVIDER, &id).ok_or(Error::InvalidCatalog)?;
        if store.load()? != config || active.streaming != stream || active.parameters != opts {
            return Err(Error::InvalidConfig);
        }
        for (index, sample) in SAMPLES[..CASES].iter().enumerate() {
            let prepared = config.binding().prepare(store)?;
            let now = Instant::now();
            let mut partial = String::new();
            let mut delta = 0;
            let result = client.translate(prepared, sample.request(), &Cancel::new(), |part| {
                if !part.is_empty() {
                    delta += 1;
                    partial.push_str(part);
                }
            })?;
            let elapsed = now.elapsed().as_millis();
            let delivered = if stream {
                delta > 0 && partial == result.text
            } else {
                delta == 0
            };
            record(
                file,
                json!({"kind":"sample","route":route,"index":index,"stream":stream,"ms":elapsed,
                "increments":delta,"delivery":delivered,"scores":sample.measure(&result.text)}),
            )?;
            if !delivered {
                return Err(Error::Incomplete);
            }
        }
    }
    let mut request = SAMPLES[6].request();
    request.text = request.text.repeat(8);
    let cancel = Cancel::new();
    let mut received = 0;
    let outcome = client.translate(config.binding().prepare(store)?, request, &cancel, |part| {
        if !part.is_empty() {
            received += 1;
            cancel.cancel();
        }
    });
    let interrupted = matches!(outcome, Err(Error::Cancelled)) && received == 1;
    record(
        file,
        json!({"kind":"cancel","route":route,"interrupted":interrupted}),
    )?;
    if !interrupted {
        return Err(Error::Incomplete);
    }
    let mut retry = String::new();
    let answer = client.translate(
        config.binding().prepare(store)?,
        SAMPLES[1].request(),
        &Cancel::new(),
        |d| retry.push_str(d),
    )?;
    if retry != answer.text || retry.is_empty() {
        return Err(Error::Incomplete);
    }
    record(
        file,
        json!({"kind":"recovery","route":route,"scores":SAMPLES[1].measure(&answer.text)}),
    )
}

fn execute(run: &str, home: &Path) -> Result<()> {
    let folder = home.join(format!("QA-{run}-U"));
    let metadata = folder.symlink_metadata().map_err(|_| Error::Restricted)?;
    if !metadata.is_dir()
        || metadata.is_symlink()
        || env::current_dir().map_err(|_| Error::Restricted)? != folder
    {
        return Err(Error::Restricted);
    }
    let mut out = File::create_new(folder.join("local-check.jsonl")).map_err(|_| Error::Storage)?;
    let client = Client::new()?;
    let mut owner = None;
    let mut failures = 0;
    for (protocol, route) in [
        (Protocol::Native, "native"),
        (Protocol::ChatCompletions, "chat"),
        (Protocol::Responses, "responses"),
    ] {
        let dir = tempfile::tempdir_in(&folder).map_err(|_| Error::Storage)?;
        let store = Store::isolated(dir.path().to_path_buf());
        let outcome =
            catalog(&store, &client, protocol, owner.as_deref()).and_then(|(config, id)| {
                if protocol == Protocol::Native {
                    owner = Some(id.clone());
                }
                record(
                    &mut out,
                    json!({"kind":"selected","route":route,"checked":true}),
                )?;
                translations(&client, &store, config, id, &mut out, route)
            });
        match outcome {
            Err(e) => {
                failures += 1;
                record(
                    &mut out,
                    json!({"kind":"failed","route":route,"reason":format!("{e:?}")}),
                )?;
            }
            Ok(()) => record(&mut out, json!({"kind":"complete","route":route}))?,
        }
    }
    if failures == 0 {
        Ok(())
    } else {
        Err(Error::InvalidResponse)
    }
}

#[test]
#[ignore = "requires the isolated console and verified LM Studio runtime"]
fn isolated_guest() {
    let var = |name: &str| env::var(name).unwrap_or_default();
    let run = var("LEXIFT_VERIFIED_LM_GUEST");
    assert!(identity(&run, &var("COMPUTERNAME"), &var("USERNAME")));
    let local = std::path::PathBuf::from(var("LOCALAPPDATA"));
    assert!(local.is_absolute());
    execute(&run, &local).unwrap();
}

#[test]
fn refuse_the_host_profile_and_mismatched_console() {
    let id = "a9b8c7d6e5";
    assert!(identity(id, "LXA9B8C7D6E5", "LxGuest-a9b8c7d6e5"));
    assert!(!identity("", "", ""));
    assert!(!identity(id, "LXA9B8C7D6E5", "LxAdmin-a9b8c7d6e5"));
    assert!(!identity(id, "LX0000000000", "LxGuest-a9b8c7d6e5"));
    assert!(!identity(
        "../badtest",
        "LX../badtest",
        "LxGuest-../badtest"
    ));
}
