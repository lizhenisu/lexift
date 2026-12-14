mod common;
#[path = "common/protocol.rs"]
mod protocol;
use common::*;
use lexift_translation::*;
use serde_json::json;
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

fn translated() -> Reply {
    Reply::json(
        json!({"translations":[{"text":"目标文本\n第二行","detected_source_language":"EN"}]}),
    )
}

#[test]
fn language_compatibility_and_localized_statuses() {
    assert_eq!(
        SourceLanguage::ALL.map(SourceLanguage::deepl_code),
        ["", "EN", "ZH", "JA", "KO", "DE", "FR", "ES", "IT", "PT"]
    );
    assert_eq!(
        TargetLanguage::ALL.map(TargetLanguage::deepl_code),
        [
            "ZH-HANS", "ZH-HANT", "EN-US", "EN-GB", "JA", "KO", "DE", "FR", "ES", "IT", "PT-PT",
            "PT-BR"
        ]
    );
    for language in SourceLanguage::ALL.into_iter().skip(1) {
        assert_eq!(SourceLanguage::detected(language.code()), Some(language));
        assert!(!language.en().is_empty() && !language.zh().is_empty());
    }
    assert_eq!(SourceLanguage::detected("unknown"), None);
    fn shared<T: Send + Sync + Clone>() {}
    shared::<Config>();
    shared::<Store>();
    shared::<Client>();
}

#[test]
fn deepl_usage_is_separate_from_explicit_and_auto_translation() {
    let mut f = Fixture::new(vec![
        Reply::json(json!({"character_count":1,"character_limit":2})),
        translated(),
        translated(),
    ]);
    assert!(matches!(f.store.prepare(&f.config), Err(Error::MissingKey)));
    let old = credential();
    f.save(Change::SetKey(Provider::DeepL, old.clone()));
    let conn = f
        .store
        .prepare_connection(&f.config, &f.config.draft(Provider::DeepL))
        .unwrap();
    f.client.check(&conn, &Cancel::new()).unwrap();
    let usage = f.server.take();
    assert!(usage.method == "GET" && usage.path == "/v2/usage" && usage.body.is_null());
    let frozen = f.store.prepare(&f.config).unwrap();
    f.save(Change::SetKey(Provider::DeepL, credential()));
    let auto = f
        .client
        .translate(frozen, request(), &Cancel::new(), |_| {
            panic!("unexpected DeepL stream")
        })
        .unwrap();
    assert_eq!(auto.detected, Some(SourceLanguage::English));
    assert!(auto.text == "目标文本\n第二行");
    let sent = f.server.take();
    assert!(sent.path == "/v2/translate" && sent.method == "POST");
    assert!(
        sent.header("authorization")
            .unwrap()
            .strip_prefix("DeepL-Auth-Key ")
            .unwrap()
            .as_bytes()
            == old.expose()
    );
    assert!(sent.body == json!({"text":[request().text],"target_lang":"ZH-HANS"}));
    let manual = Request {
        source: SourceLanguage::Portuguese,
        target: TargetLanguage::EnglishUk,
        ..request()
    };
    f.client
        .translate(
            f.store.prepare(&f.config).unwrap(),
            manual,
            &Cancel::default(),
            |_| {},
        )
        .unwrap();
    let sent = f.server.take();
    assert!(sent.body["source_lang"] == "PT" && sent.body["target_lang"] == "EN-GB");
    f.server.no_extra();
}

#[test]
fn deepl_errors_redact_body_and_never_redirect_or_retry() {
    for (status, error) in [
        (302, Error::Redirect),
        (400, Error::BadRequest),
        (403, Error::Unauthorized),
        (413, Error::TooLarge),
        (429, Error::RateLimited),
        (456, Error::Quota),
        (500, Error::Service),
        (503, Error::Service),
        (200, Error::InvalidResponse),
    ] {
        let mut reply = Reply::body(status, "synthetic-error-content");
        reply.redirect = status == 302;
        let mut f = Fixture::new(vec![reply, translated()]);
        f.save(Change::SetKey(Provider::DeepL, credential()));
        let actual = f.translate().err().unwrap();
        assert_eq!(actual, error);
        assert!(!format!("{actual:?} {actual}").contains("synthetic-error-content"));
        assert!(!actual.zh().is_empty());
        f.server.take();
        f.server.no_extra();
    }
}

#[test]
fn incomplete_empty_and_oversized_http_bodies_are_not_translations() {
    let mut large = translated();
    large.excess = 8 * 1024 * 1024;
    let mut partial = translated();
    partial.excess = 12;
    let mut f = Fixture::new(vec![
        Reply::json(json!({"translations":[]})),
        Reply::json(json!({"translations":[{"text":"   "}]})),
        Reply::json(json!({"translations":[{},{}]})),
        large,
        partial,
    ]);
    f.save(Change::SetKey(Provider::DeepL, credential()));
    for expected in [
        Error::EmptyResult,
        Error::EmptyResult,
        Error::InvalidResponse,
        Error::ResponseTooLarge,
        Error::Network,
    ] {
        assert_eq!(f.translate().err(), Some(expected));
        f.server.take();
    }
}

#[test]
fn cancellation_interrupts_a_pending_response_and_no_empty_input_is_sent() {
    let mut delayed = translated();
    delayed.delay = Duration::from_millis(500);
    let mut f = Fixture::new(vec![delayed]);
    f.save(Change::SetKey(Provider::DeepL, credential()));
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        f.client
            .translate(
                f.store.prepare(&f.config).unwrap(),
                request(),
                &cancel,
                |_| {}
            )
            .err(),
        Some(Error::Cancelled)
    );
    let empty = Request {
        text: " \n".into(),
        ..request()
    };
    assert_eq!(
        f.client
            .translate(
                f.store.prepare(&f.config).unwrap(),
                empty,
                &Cancel::new(),
                |_| {}
            )
            .err(),
        Some(Error::EmptyInput)
    );
    let cancel = Cancel::new();
    let token = cancel.clone();
    let client = f.client.clone();
    let prepared = f.store.prepare(&f.config).unwrap();
    let run = thread::spawn(move || {
        client.translate(prepared, request(), &token, |_| panic!("stale callback"))
    });
    f.server.take();
    let start = Instant::now();
    cancel.cancel();
    assert_eq!(run.join().unwrap().err(), Some(Error::Cancelled));
    assert!(start.elapsed() < Duration::from_millis(350));
}

#[test]
fn bad_urls_headers_and_sampling_are_rejected_before_dispatch() {
    let mut draft = ConnectionDraft::new(Provider::LmStudio);
    for bad in [
        "https:///path",
        "http://[::1]:0",
        "http://-x/",
        "http://x?secret=value",
        "https://x#key",
        "https://a:b@example.invalid",
        "http://bad host",
        "http://x/../path",
        "http://x/%2e%2e/",
        "https://host:",
    ] {
        draft.current_mut().base_url = bad.to_owned();
        assert!(draft.validate().is_err());
    }
    for accepted in [
        "http://[::1]:1234",
        "https://service.example.invalid/v1",
        "http://127.0.0.1:1234/",
    ] {
        draft.current_mut().base_url = accepted.into();
        draft.validate().unwrap();
    }
    for invalid in [
        "host",
        "Content-Length",
        "proxy-authorization",
        "TE",
        "Trailer",
        "Connection",
        "X\nA",
        "bad field",
    ] {
        assert_eq!(validate_header_name(invalid), Err(Error::InvalidHeader));
    }
    draft.current_mut().headers = vec![
        HeaderDraft {
            name: "X-Example".into(),
            value: Some(credential()),
        },
        HeaderDraft {
            name: "x-example".into(),
            value: Some(credential()),
        },
    ];
    assert_eq!(draft.validate(), Err(Error::DuplicateHeader));
    draft.current_mut().headers = vec![HeaderDraft {
        name: "Authorization".into(),
        value: Some(credential()),
    }];
    assert_eq!(draft.validate(), Err(Error::AuthenticationConflict));
    draft.current_mut().authentication = Authentication::Headers;
    draft.current_mut().headers[0].value = Some(Arc::new(
        Secret::new(b"test\r\nother:bad".to_vec()).unwrap(),
    ));
    assert_eq!(draft.validate(), Err(Error::InvalidHeader));
    assert_eq!(validate_prompt("no language"), Err(Error::InvalidPrompt));
    assert_eq!(
        validate_prompt(&format!("{}{{target_language}}", "x".repeat(32760))),
        Err(Error::InvalidPrompt)
    );
    assert!(validate_prompt(DEFAULT_TRANSLATION_PROMPT).is_ok());
}
