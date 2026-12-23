use super::*;

const DS: Provider = Provider::DeepSeek;

fn previous(protocol: Protocol) -> Config {
    let mut config = Config {
        provider: DS,
        target: TargetLanguage::French,
        ..Config::default()
    };
    let service = &mut config.services[DS as usize];
    service.protocol = protocol;
    service.selected = Some("sample".into());
    let item = |provider: Provider, id: &str, mode: &str, temperature, top_p| CatalogModel {
        provider,
        model: Model {
            id: id.into(),
            aliases: vec![],
            lm_identity: None,
            reasoning: vec!["off".into(), "none".into(), "high".into()],
            issue: None,
        },
        enabled: true,
        available: true,
        streaming: false,
        endpoint: config.service(provider).endpoint(),
        parameters: Parameters {
            reasoning: mode.into(),
            temperature,
            top_p,
        },
    };
    config.catalog = vec![
        item(DS, "sample", "none", None, Some(95)),
        item(DS, "deepseek-v4-pro", "off", Some(42), Some(12)),
        item(DS, "other", "high", None, Some(97)),
        item(Provider::LmStudio, "sample", "none", Some(61), Some(23)),
        item(Provider::Ollama, "sample", "none", Some(70), Some(42)),
    ];
    config
}

#[test]
fn old_none_is_read_without_writes_and_canonicalized_on_explicit_save() {
    for protocol in [Protocol::Native, Protocol::ChatCompletions] {
        let (store, _, _dir) = isolated();
        let path = store.dir.join("translation.toml");
        let mut expected = previous(protocol);
        let raw = file::encode(&expected).unwrap();
        fs::write(&path, &raw).unwrap();
        let loaded = store.load().unwrap();
        for item in &mut expected.catalog[..3] {
            item.model.reasoning = vec!["off".into(), "high".into()];
        }
        expected.catalog[0].parameters = Parameters::default();
        expected.revision = Some(file::revision(&raw));
        assert_eq!(loaded, expected);
        assert!(fs::read(&path).unwrap() == raw);
        let change = Change::Languages(SourceLanguage::English, TargetLanguage::French);
        let saved = store.save(&loaded, &change).unwrap();
        expected.source = SourceLanguage::English;
        let canonical = file::encode(&expected).unwrap();
        assert!(fs::read(&path).unwrap() == canonical);
        expected.revision = Some(file::revision(&canonical));
        assert_eq!(saved, expected);
        assert_eq!(store.load().unwrap(), saved);
    }
}

#[test]
fn responses_remains_without_reasoning_and_preserves_supported_sampling() {
    let mut config = previous(Protocol::Responses);
    config.catalog.retain(|entry| entry.model.id == "sample");
    let item = &mut config.catalog[0];
    item.model.reasoning.clear();
    item.parameters = Parameters {
        temperature: Some(35),
        ..Parameters::default()
    };
    let raw = file::encode(&config).unwrap();
    config.revision = Some(file::revision(&raw));
    assert_eq!(file::parse(Some(&raw)).unwrap(), config);
    let alias = Parameters {
        reasoning: "none".into(),
        ..Parameters::default()
    };
    assert_eq!(
        alias.validate(DS, &config.catalog[0].model),
        Err(Error::Reasoning)
    );
}

#[test]
fn legacy_cleanup_does_not_hide_invalid_sampling_or_oversize_catalog_entries() {
    let config = previous(Protocol::Native);
    for (mode, temperature, top_p) in [
        ("none", None, Some(94)),
        ("none", None, Some(101)),
        ("none", Some(201), None),
        ("none", Some(47), Some(95)),
        ("off", None, Some(95)),
    ] {
        let mut invalid = config.clone();
        invalid.catalog[0].parameters = Parameters {
            reasoning: mode.into(),
            temperature,
            top_p,
        };
        let raw = file::encode(&invalid).unwrap();
        assert_eq!(file::parse(Some(&raw)), Err(Error::InvalidConfig));
    }
    let mut invalid = config;
    invalid.catalog[0].model.reasoning = vec!["none".into(); 33];
    let raw = file::encode(&invalid).unwrap();
    assert_eq!(file::parse(Some(&raw)), Err(Error::InvalidConfig));
}
