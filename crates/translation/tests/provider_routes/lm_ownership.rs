use super::*;
use lexift_translation::LmIdentity;
use std::fs;

fn sync(f: &mut Fixture) {
    let current = f
        .store
        .prepare_connection(&f.config, &f.config.draft(LM))
        .unwrap();
    let list = f.client.discover(&current, &Cancel::new()).unwrap();
    f.save(Change::Catalog(list));
}

fn assert_owner(f: &Fixture, key: &str) {
    let model = &f.config.model(LM, "worker-b").unwrap().model;
    assert!(matches!(&model.lm_identity, Some(LmIdentity::Native {key: actual}) if actual == key));
}

fn reused_instance() -> Vec<Reply> {
    vec![
        Reply::json(json!({"data":[{"id":"worker-b","type":"llm"}]})),
        Reply::json(json!({"models":[
            {"key":"acme/alpha","name":"Shared label","type":"llm",
             "loaded_instances":[{"id":"worker-b"}]},
            {"key":"acme/beta","name":"Shared label","type":"llm","loaded_instances":[]}
        ]})),
    ]
}

#[test]
fn an_instance_reassigned_to_another_native_key_never_receives_text() {
    for protocol in [Protocol::ChatCompletions, Protocol::Responses] {
        let mut replies = lm_catalog(protocol, "worker-b");
        replies.extend(reused_instance());
        replies.push(lm_answer(protocol));
        let (mut f, native, gateway) = lm_setup(protocol, replies);
        f.select(LM, "worker-b");
        f.save(Change::Options(
            LM,
            "worker-b".into(),
            Parameters::default(),
            false,
        ));
        check_lm_discovery(&f, protocol, &native, &gateway);
        f.config = f.store.load().unwrap();
        let result = f.translate();
        check_lm_discovery(&f, protocol, &native, &gateway);
        assert_eq!(result.err(), Some(Error::Unavailable));
        f.server.no_extra();
    }
}

#[test]
fn model_probes_check_the_same_owner_as_translation() {
    let protocol = Protocol::ChatCompletions;
    let mut replies = lm_catalog(protocol, "worker-b");
    replies.extend(reused_instance());
    replies.push(lm_answer(protocol));
    let (mut f, native, gateway) = lm_setup(protocol, replies);
    f.select(LM, "worker-b");
    check_lm_discovery(&f, protocol, &native, &gateway);
    let current = f
        .store
        .prepare_connection(&f.config, &f.config.draft(LM))
        .unwrap();
    let model = &f.config.model(LM, "worker-b").unwrap().model;
    assert_eq!(
        f.client.test(&current, model, &Cancel::new()).err(),
        Some(Error::Unavailable)
    );
    check_lm_discovery(&f, protocol, &native, &gateway);
    f.server.no_extra();
}

#[test]
fn changing_owner_requires_fresh_opt_in_and_selection_but_preserves_options() {
    let protocol = Protocol::Responses;
    let mut replies = lm_catalog(protocol, "worker-b");
    replies.extend(reused_instance());
    replies.extend(reused_instance());
    replies.push(lm_answer(protocol));
    let (mut f, native, gateway) = lm_setup(protocol, replies);
    f.select(LM, "worker-b");
    let options = Parameters {
        temperature: Some(19),
        top_p: Some(67),
        ..Parameters::default()
    };
    f.save(Change::Options(
        LM,
        "worker-b".into(),
        options.clone(),
        false,
    ));
    check_lm_discovery(&f, protocol, &native, &gateway);
    assert_owner(&f, "acme/beta");
    sync(&mut f);
    check_lm_discovery(&f, protocol, &native, &gateway);
    f.config = f.store.load().unwrap();
    assert_owner(&f, "acme/alpha");
    let item = f.config.model(LM, "worker-b").unwrap();
    assert!(!item.enabled && item.available && !item.streaming && item.parameters == options);
    assert!(f.config.selected(LM).is_none() && !f.config.is_ready(LM));
    f.save(Change::ModelEnabled(LM, "worker-b".into(), true));
    assert_eq!(f.translate().err(), Some(Error::NoModel));
    f.save(Change::Select(LM, Some("worker-b".into())));
    assert!(f.config.is_ready(LM));
    assert!(f.translate().unwrap().text == "OK");
    check_lm_discovery(&f, protocol, &native, &gateway);
    let sent = f.server.take();
    check_lm_headers(&sent, protocol, &native, &gateway);
    assert!(sent.method == "POST" && sent.path == "/bridge/v1/responses");
    assert!(sent.body["model"] == "worker-b" && sent.body["temperature"] == 0.19);
    f.server.no_extra();
}

#[test]
fn transient_native_loss_or_ambiguity_cannot_downgrade_to_a_gateway_id() {
    let protocol = Protocol::ChatCompletions;
    for case in 0..3 {
        let lost = || {
            let native = match case {
                0 => Reply::body(503, "{}"),
                1 => Reply::json(json!({"models":[]})),
                _ => Reply::json(json!({"models":[
                    {"key":"acme/alpha","type":"llm","loaded_instances":[{"id":"worker-b"}]},
                    {"key":"acme/beta","type":"llm","loaded_instances":[{"id":"worker-b"}]}
                ]})),
            };
            [
                Reply::json(json!({"data":[{"id":"worker-b","type":"llm"}]})),
                native,
            ]
        };
        let mut replies = lm_catalog(protocol, "worker-b");
        replies.extend(lost());
        replies.extend(lost());
        replies.extend(lm_catalog(protocol, "worker-b"));
        let (mut f, native, gateway) = lm_setup(protocol, replies);
        f.select(LM, "worker-b");
        check_lm_discovery(&f, protocol, &native, &gateway);
        assert_eq!(f.translate().err(), Some(Error::Unavailable));
        check_lm_discovery(&f, protocol, &native, &gateway);
        sync(&mut f);
        check_lm_discovery(&f, protocol, &native, &gateway);
        f.config = f.store.load().unwrap();
        assert_owner(&f, "acme/beta");
        assert!(!f.config.is_ready(LM));
        assert_eq!(f.translate().err(), Some(Error::Unavailable));
        sync(&mut f);
        check_lm_discovery(&f, protocol, &native, &gateway);
        assert_owner(&f, "acme/beta");
        assert!(f.config.is_ready(LM));
        f.server.no_extra();
    }
}

#[test]
fn old_compatible_catalog_needs_explicit_sync_without_writing_or_guessing() {
    for protocol in [Protocol::ChatCompletions, Protocol::Responses] {
        let mut replies = lm_catalog(protocol, "worker-b");
        replies.extend(lm_catalog(protocol, "worker-b"));
        let (mut f, native, gateway) = lm_setup(protocol, replies);
        f.select(LM, "worker-b");
        check_lm_discovery(&f, protocol, &native, &gateway);
        // Recreate a previous schema in this fixture's temporary directory.
        let path = f._dir.path().join("translation.toml");
        let mut document = toml::Value::try_from(&f.config).unwrap();
        for item in document["catalog"].as_array_mut().unwrap() {
            let model = item["model"].as_table_mut().unwrap();
            model.remove("lm_identity");
            model.insert(
                "aliases".into(),
                toml::Value::Array(vec!["acme/beta".into()]),
            );
        }
        let legacy = toml::to_string(&document).unwrap();
        fs::write(&path, &legacy).unwrap();
        f.config = f.store.load().unwrap();
        assert!(!f.config.is_ready(LM) && f.config.has_key(LM));
        assert_eq!(f.translate().err(), Some(Error::Unavailable));
        assert_eq!(
            f.store
                .save(
                    &f.config,
                    &Change::ModelEnabled(LM, "worker-b".into(), true)
                )
                .err(),
            Some(Error::Unavailable)
        );
        assert!(fs::read(&path).unwrap() == legacy.as_bytes());
        sync(&mut f);
        check_lm_discovery(&f, protocol, &native, &gateway);
        f.config = f.store.load().unwrap();
        assert_owner(&f, "acme/beta");
        assert!(!f.config.model(LM, "worker-b").unwrap().enabled && f.config.has_key(LM));
        assert!(f.config.selected(LM).is_none());
        f.server.no_extra();
    }
}

#[test]
fn malformed_ownership_metadata_is_rejected_without_rewriting_the_profile() {
    let protocol = Protocol::Responses;
    let (mut f, native, gateway) = lm_setup(protocol, lm_catalog(protocol, "worker-b"));
    f.select(LM, "worker-b");
    check_lm_discovery(&f, protocol, &native, &gateway);
    let path = f._dir.path().join("translation.toml");
    for (case, invalid) in [
        json!({"source":"native","key":""}),
        json!({"source":"native","key":"x".repeat(257)}),
        json!({"source":"native","key":"bad\nkey"}),
        json!({"source":"native"}),
        json!({"source":"gateway","key":"ambiguous"}),
        json!({"source":"guess"}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut document = toml::Value::try_from(&f.config).unwrap();
        let item = document["catalog"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["model"]["id"].as_str() == Some("worker-b"))
            .unwrap();
        item["model"]["lm_identity"] = toml::Value::try_from(invalid).unwrap();
        let invalid = toml::to_string(&document).unwrap();
        fs::write(&path, &invalid).unwrap();
        assert_eq!(
            f.store.load().err(),
            Some(Error::InvalidConfig),
            "case {case}"
        );
        assert!(fs::read(&path).unwrap() == invalid.as_bytes());
    }
    f.server.no_extra();
}
