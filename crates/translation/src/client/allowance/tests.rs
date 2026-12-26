use super::*;

fn fixture(service: Service) -> Endpoint {
    endpoint(service, Arc::new(Secret::new(vec![b'Z'; 32]).unwrap()))
}

#[test]
fn plans_are_bounded_and_cannot_replace_service_addresses() {
    for input in [
        "",
        "DeepSeekFlash 2 1 0 256",
        "DeepSeekFlash 1 1 0 257",
        "DeepSeekFlash 2 2 0 0",
        "DeepSeekFlash 3 3 0 128",
        "DeepLFree 0 0 199 0",
        "DeepLPro 1 0 3 0",
        "DeepLAuto 2 1 200 0",
        "DeepLPro 2 0 200 2",
        "DeepLPro 2 0 200 0 custom",
        "https://example.invalid 1 1 0 1",
    ] {
        assert!(Budget::parse(input).is_err());
    }
    let plan = Budget::parse("DeepLAuto 2 0 200 0").unwrap();
    let e = fixture(Service::Free);
    let path = "https://api-free.deepl.com/v2/translate";
    let msg = || {
        Some(
            json!({"text":[SAMPLES[0]],"source_lang":"EN","target_lang":TargetLanguage::SimplifiedChinese.deepl_code()}),
        )
    };
    assert!(
        plan.reserve(&e, "https://api.deepl.com/v2/translate", msg())
            .is_err()
    );
    assert!(
        plan.reserve(&e, path, Some(json!({"text":["other"]})))
            .is_err()
    );
    assert!(plan.reserve(&e, path, msg()).is_ok());
    assert!(plan.reserve(&e, path, msg()).is_err());
    assert_eq!(plan.used.lock().unwrap().posts, 1);
}

#[test]
fn catalog_and_generation_have_independent_nonrefundable_limits() {
    let plan = Budget::parse("DeepSeekFlash 1 1 0 128").unwrap();
    let mut e = fixture(Service::Flash);
    let list = "https://api.deepseek.com/models";
    let post = "https://api.deepseek.com/chat/completions";
    let prepared = prepare(Service::Flash, e.key.clone().unwrap());
    let sample = prepared.selection.unwrap();
    let system = format!(
        "{}\n\nSource language: {}.",
        DEFAULT_TRANSLATION_PROMPT.replace("{target_language}", languages(0).1.en()),
        languages(0).0.en()
    );
    let payload = Generation {
        system: &system,
        text: SAMPLES[0],
        model: &sample.model,
        parameters: &sample.parameters,
        streaming: true,
    };
    let (path, msg) = payload.payload(&e).unwrap();
    assert_eq!(path, "/chat/completions");
    assert!(plan.reserve(&e, post, Some(msg.clone())).is_err());
    assert!(
        plan.reserve(&e, "https://api.deepseek.com.evil.invalid/models", None)
            .is_err()
    );
    e.headers.push(("test".into(), e.key.clone().unwrap()));
    assert!(plan.reserve(&e, list, None).is_err());
    e.headers.clear();
    assert!(plan.reserve(&e, list, None).unwrap().is_none());
    assert!(plan.reserve(&e, list, None).is_err());
    for field in [
        "stream",
        "model",
        "messages",
        "tools",
        "reasoning_effort",
        "max_tokens",
    ] {
        let mut changed = msg.clone();
        changed[field] = json!(false);
        assert!(plan.reserve(&e, post, Some(changed)).is_err());
    }
    let sent = plan.reserve(&e, post, Some(msg.clone())).unwrap().unwrap();
    assert_eq!(sent["max_tokens"], 128);
    assert!(plan.reserve(&e, list, None).is_err());
    assert!(plan.reserve(&e, post, Some(msg)).is_err());
    let used = plan.used.lock().unwrap();
    assert_eq!((used.posts, used.lists), (1, 1));
}

#[test]
fn the_corpus_checks_each_line_and_the_order_of_numerals() {
    let good = [
        "17 号列车抵达 4 号站台。\n9 号门已关闭。",
        "Save 12 files.\nVersion 42 is ready.",
    ];
    for (i, text) in good.iter().enumerate() {
        assert!(quality(i, text));
        assert!(!quality(i, &text.replace('\n', " ")));
        assert!(!quality(i, &text.replace('1', "2")));
        assert!(!quality(i, &format!("{text}\nextra")));
        assert!(!quality(i, SAMPLES[i]));
    }
}
