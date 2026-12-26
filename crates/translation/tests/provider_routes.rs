//! Real HTTP requests to numeric loopback peers. Never print captured headers,
//! bodies or fixture tokens, including on a failed assertion.
mod common;
#[path = "provider_routes/lm_ownership.rs"]
mod lm_ownership;

use common::{Capture, Fixture, Reply, credential, request};
use lexift_translation::{
    Authentication, Cancel, Change, Error, HeaderDraft, ModelIssue, Parameters, Protocol, Provider,
    Secret,
};
use serde_json::json;
use std::net::Ipv6Addr;

const LM: Provider = Provider::LmStudio;
const DS: Provider = Provider::DeepSeek;
const SYSTEM: &str = "Translate into Simplified Chinese.";

fn chat_answer() -> Reply {
    Reply::json(json!({"choices":[{
        "index":0, "finish_reason":"stop",
        "message":{"role":"assistant","content":"OK","reasoning_content":"ignored"}
    }]}))
}

fn lm_answer(protocol: Protocol) -> Reply {
    match protocol {
        Protocol::Native => Reply::json(json!({
            "output":[{"type":"message","content":"OK"}],
            "stats":{"stop_reason":"eosFound"}
        })),
        Protocol::ChatCompletions => chat_answer(),
        Protocol::Responses => Reply::json(json!({"status":"completed","output":[{
            "type":"message","role":"assistant","status":"completed",
            "content":[{"type":"output_text","text":"OK"}]
        }]})),
    }
}

fn lm_catalog(protocol: Protocol, worker: &str) -> Vec<Reply> {
    let mut replies = Vec::new();
    if protocol != Protocol::Native {
        // The gateway gives IDs only. Capability must come from the native
        // profile on the same origin, with its own independent headers.
        replies.push(Reply::json(json!({"data":[
            {"id":"worker-a"},{"id":"worker-b"},{"id":"acme/offline"},
            {"id":"Shared label"},{"id":"ambiguous"},{"id":"vectors"}
        ]})));
    }
    replies.push(Reply::json(json!({"models":[
        {"key":"acme/alpha","name":"Shared label","type":"llm",
         "loaded_instances":[{"id":"worker-a"},{"id":"ambiguous"}]},
        {"key":"acme/beta","name":"Shared label","type":"llm",
         "loaded_instances":[{"id":worker},{"id":"ambiguous"}],
         "capabilities":{"reasoning":{"allowed_options":["off","low"]}}},
        {"key":"acme/offline","name":"Shared label","type":"llm","loaded_instances":[]},
        {"key":"acme/vectors","name":"Shared label","type":"embedding",
         "loaded_instances":[{"id":"vectors"}]}
    ]})));
    replies
}

fn lm_setup(
    protocol: Protocol,
    replies: Vec<Reply>,
) -> (Fixture, std::sync::Arc<Secret>, std::sync::Arc<Secret>) {
    let mut f = Fixture::new(replies);
    let native = credential();
    let gateway = credential();
    let mut draft = f.config.draft(LM);
    let root = f.server.url();
    draft.current_mut().base_url = format!("{root}/lm/api/v1/");
    draft.current_mut().authentication = Authentication::Headers;
    draft.current_mut().headers = vec![HeaderDraft {
        name: "X-Native".into(),
        value: Some(native.clone()),
    }];
    if protocol != Protocol::Native {
        draft.protocol = protocol;
        draft.current_mut().base_url = format!("{root}/bridge/v1/");
        draft.current_mut().authentication = Authentication::Headers;
        draft.current_mut().headers = vec![HeaderDraft {
            name: "Authorization".into(),
            value: Some(gateway.clone()),
        }];
    }
    f.save(Change::SetKey(LM, credential()));
    f.save(Change::Connection(draft));
    f.save(Change::Prompt("Translate into {target_language}.".into()));
    (f, native, gateway)
}

fn check_lm_headers(capture: &Capture, protocol: Protocol, native: &Secret, gateway: &Secret) {
    if protocol == Protocol::Native {
        assert!(capture.header("authorization").is_none());
        assert!(capture.header("x-native").map(str::as_bytes) == Some(native.expose()));
    } else {
        assert!(capture.header("x-native").is_none());
        assert!(capture.header("authorization").map(str::as_bytes) == Some(gateway.expose()));
    }
}

fn check_lm_discovery(f: &Fixture, protocol: Protocol, native: &Secret, gateway: &Secret) {
    if protocol != Protocol::Native {
        let list = f.server.take();
        assert!(list.method == "GET" && list.path == "/bridge/v1/models" && list.body.is_null());
        check_lm_headers(&list, protocol, native, gateway);
    }
    let list = f.server.take();
    assert!(list.method == "GET" && list.path == "/lm/api/v1/models" && list.body.is_null());
    check_lm_headers(&list, Protocol::Native, native, gateway);
}

#[test]
fn lm_named_error_rejects_partial_chat_end_and_requires_an_explicit_new_request() {
    let protocol = Protocol::Native;
    let mut replies = lm_catalog(protocol, "worker-b");
    for fail in [true, false] {
        replies.extend(lm_catalog(protocol, "worker-b"));
        let mut lines = String::new();
        let mut send = |name: &str, data: serde_json::Value| {
            lines.push_str(&format!("event: {name}\r\ndata: {data}\r\n\r\n"));
        };
        send("chat.start", json!({"type":"chat.start"}));
        send(
            "message.delta",
            json!({"type":"message.delta","content":"OK"}),
        );
        if fail {
            // An SSE error must not require a second error discriminator
            // in the JSON. The later summary intentionally agrees exactly.
            send("error", json!({"type":"internal_error"}));
        }
        send(
            "chat.end",
            json!({"type":"chat.end","result":{
                "output":[{"type":"message","content":"OK"}],"stats":{"stop_reason":"eosFound"}
            }}),
        );
        replies.push(Reply::stream(lines, false));
    }
    let (mut f, native, gateway) = lm_setup(protocol, replies);
    f.select(LM, "acme/beta");
    check_lm_discovery(&f, protocol, &native, &gateway);
    for fail in [true, false] {
        let result = f.translate();
        if fail {
            assert!(matches!(result, Err(Error::Incomplete)));
        } else {
            assert!(result.is_ok_and(|t| t.text == "OK"));
        }
        check_lm_discovery(&f, protocol, &native, &gateway);
        let sent = f.server.take();
        check_lm_headers(&sent, protocol, &native, &gateway);
        assert!(sent.method == "POST" && sent.path == "/lm/api/v1/chat");
        assert!(sent.body["stream"] == true && sent.body["model"] == "acme/beta");
        assert!(sent.body["integrations"] == json!([]) && sent.body["store"] == false);
        assert!(sent.body.get("previous_response_id").is_none());
        f.server.no_extra();
    }
}

#[test]
fn lm_studio_generates_by_exact_key_or_live_instance_not_shared_display_name() {
    for protocol in Protocol::ALL {
        let loaded = if protocol == Protocol::Native {
            "acme/beta"
        } else {
            "worker-b"
        };
        for id in [loaded, "acme/offline"] {
            let mut replies = lm_catalog(protocol, "worker-b");
            replies.extend(lm_catalog(protocol, "worker-b"));
            replies.push(lm_answer(protocol));
            let (mut f, native, gateway) = lm_setup(protocol, replies);
            f.select(LM, id);
            check_lm_discovery(&f, protocol, &native, &gateway);
            if protocol != Protocol::Native {
                for (name, issue) in [
                    ("Shared label", ModelIssue::Unknown),
                    ("ambiguous", ModelIssue::Unknown),
                    ("vectors", ModelIssue::Embedding),
                ] {
                    assert_eq!(f.config.model(LM, name).unwrap().model.issue, Some(issue));
                    assert_eq!(
                        f.store
                            .save(&f.config, &Change::ModelEnabled(LM, name.into(), true))
                            .err(),
                        Some(Error::Unavailable)
                    );
                }
            }
            let reasoning = if protocol == Protocol::Native && id == loaded {
                "low"
            } else {
                "off"
            };
            f.save(Change::Options(
                LM,
                id.into(),
                Parameters {
                    reasoning: reasoning.into(),
                    temperature: Some(25),
                    top_p: Some(90),
                },
                false,
            ));
            assert!(f.translate().unwrap().text == "OK");
            check_lm_discovery(&f, protocol, &native, &gateway);
            let sent = f.server.take();
            check_lm_headers(&sent, protocol, &native, &gateway);
            let body = sent.body;
            assert!(sent.method == "POST" && body["model"] == id && body["stream"] == false);
            assert!(body["temperature"] == 0.25 && body["top_p"] == 0.90);
            for forbidden in [
                "tools",
                "previous_response_id",
                "conversation",
                "history",
                "reasoning_effort",
            ] {
                assert!(body.get(forbidden).is_none());
            }
            match protocol {
                Protocol::Native => {
                    assert!(sent.path == "/lm/api/v1/chat");
                    assert!(body["system_prompt"] == SYSTEM && body["input"] == request().text);
                    assert!(body["store"] == false && body.get("messages").is_none());
                    assert_eq!(body["integrations"], json!([]));
                    if id == loaded {
                        assert!(body["reasoning"] == "low");
                    } else {
                        assert!(body.get("reasoning").is_none());
                    }
                }
                Protocol::ChatCompletions => {
                    assert!(sent.path == "/bridge/v1/chat/completions");
                    assert!(
                        body["messages"]
                            == json!([
                                {"role":"system","content":SYSTEM},{"role":"user","content":request().text}
                            ])
                    );
                    assert!(body.get("reasoning").is_none());
                }
                Protocol::Responses => {
                    assert!(sent.path == "/bridge/v1/responses");
                    assert!(body["instructions"] == SYSTEM && body["input"] == request().text);
                    assert!(body["store"] == false && body.get("reasoning").is_none());
                }
            }
            f.server.no_extra();
        }
    }
}

#[test]
fn stale_instance_does_not_redirect_text_to_a_same_name_model() {
    for protocol in [Protocol::ChatCompletions, Protocol::Responses] {
        let mut replies = lm_catalog(protocol, "worker-b");
        replies.extend(lm_catalog(protocol, "replacement"));
        // A wrong POST would succeed and be captured, rather than hitting
        // a closed port and looking like an unrelated transport error.
        replies.push(lm_answer(protocol));
        let (mut f, native, gateway) = lm_setup(protocol, replies);
        f.select(LM, "worker-b");
        check_lm_discovery(&f, protocol, &native, &gateway);
        assert_eq!(f.translate().err(), Some(Error::Unavailable));
        check_lm_discovery(&f, protocol, &native, &gateway);
        f.server.no_extra();
    }
}

fn ds_list() -> Reply {
    Reply::json(json!({"data":[
        {"id":"sample","effort":{"supported_levels":["high"]}},
        {"id":"deepseek-v4-pro","effort":{"supported_levels":["high"]}}
    ]}))
}

fn expect_bearer(sent: &Capture, key: &Secret) {
    let presented = sent
        .header("authorization")
        .and_then(|value| value.strip_prefix("Bearer "));
    assert!(presented.map(str::as_bytes) == Some(key.expose()));
}

#[test]
fn deepseek_none_is_one_off_choice_with_off_sampling_on_the_wire() {
    for protocol in [Protocol::Native, Protocol::ChatCompletions] {
        let list = || {
            Reply::json(json!({"data":[
                {"id":"sample","effort":{"supported_levels":["none","low","high","off","none"]}}
            ]}))
        };
        let mut f = Fixture::new(vec![list(), list(), chat_answer()]);
        f.connect(DS, protocol);
        f.save(Change::SetKey(DS, credential()));
        f.select(DS, "sample");
        let item = f.config.model(DS, "sample").unwrap();
        assert_eq!(item.model.reasoning, ["off", "low", "high"]);
        assert_eq!(item.parameters.reasoning, "off");
        let mut settings = Parameters {
            reasoning: "none".into(),
            temperature: None,
            top_p: Some(95),
        };
        let options = |values| Change::Options(DS, "sample".into(), values, false);
        assert_eq!(
            f.store.save(&f.config, &options(settings.clone())).err(),
            Some(Error::InvalidParameters)
        );
        settings.temperature = Some(47);
        settings.top_p = None;
        f.save(options(settings));
        let saved = f.store.load().unwrap();
        assert_eq!(
            saved.model(DS, "sample").unwrap().parameters.reasoning,
            "off"
        );
        assert!(f.translate().unwrap().text == "OK");
        for _ in 0..2 {
            assert!(f.server.take().method == "GET");
        }
        let sent = f.server.take();
        assert!(sent.method == "POST" && sent.body["reasoning_effort"] == "none");
        assert!(sent.body["temperature"] == 0.47 && sent.body.get("top_p").is_none());
        f.server.no_extra();
    }
}

#[test]
fn deepseek_native_and_chat_send_only_supported_nondefault_sampling_fields() {
    for protocol in [Protocol::Native, Protocol::ChatCompletions] {
        let prefix = if protocol == Protocol::Native {
            ""
        } else {
            "/deployment/v1"
        };
        for (id, reasoning, temperature, top_p) in [
            ("sample", "high", None, Some(95)),
            ("sample", "off", Some(47), None),
            ("deepseek-v4-pro", "high", None, None),
            ("deepseek-v4-pro", "off", Some(11), Some(1)),
        ] {
            let mut f = Fixture::new(vec![ds_list(), ds_list(), chat_answer()]);
            f.connect(DS, protocol);
            let key = credential();
            f.save(Change::SetKey(DS, key.clone()));
            f.select(DS, id);
            let parameters = Parameters {
                reasoning: reasoning.into(),
                temperature,
                top_p,
            };
            let mut disallowed = parameters.clone();
            if reasoning == "high" {
                disallowed.temperature = Some(1);
            } else if id == "sample" {
                disallowed.top_p = Some(100);
            } else {
                disallowed.top_p = Some(0);
            }
            assert_eq!(
                f.store
                    .save(
                        &f.config,
                        &Change::Options(DS, id.into(), disallowed, false)
                    )
                    .err(),
                Some(Error::InvalidParameters)
            );
            f.save(Change::Options(DS, id.into(), parameters, false));
            assert!(f.translate().unwrap().text == "OK");
            for _ in 0..2 {
                let list = f.server.take();
                assert!(list.method == "GET" && list.path == format!("{prefix}/models"));
                expect_bearer(&list, &key);
            }
            let sent = f.server.take();
            assert!(sent.method == "POST" && sent.path == format!("{prefix}/chat/completions"));
            expect_bearer(&sent, &key);
            let body = sent.body;
            assert!(body["model"] == id && body["stream"] == false);
            assert!(body["messages"][1] == json!({"role":"user","content":request().text}));
            assert!(body["reasoning_effort"] == if reasoning == "off" { "none" } else { "high" });
            assert!(body.get("reasoning").is_none() && body.get("think").is_none());
            for (name, amount) in [("temperature", temperature), ("top_p", top_p)] {
                if let Some(v) = amount {
                    assert!(body[name] == f64::from(v) / 100.);
                } else {
                    assert!(body.get(name).is_none());
                }
            }
            f.server.no_extra();
        }
    }
}

#[test]
fn deepseek_rechecks_selected_effort_before_posting_to_a_changed_model() {
    let mut f = Fixture::new(vec![
        ds_list(),
        Reply::json(json!({"data":[{"id":"sample","effort":{"supported_levels":["low"]}}]})),
        chat_answer(),
    ]);
    f.connect(DS, Protocol::ChatCompletions);
    f.save(Change::SetKey(DS, credential()));
    f.select(DS, "sample");
    f.save(Change::Options(
        DS,
        "sample".into(),
        Parameters {
            reasoning: "high".into(),
            temperature: None,
            top_p: Some(100),
        },
        false,
    ));
    assert_eq!(f.translate().err(), Some(Error::Reasoning));
    for _ in 0..2 {
        let list = f.server.take();
        assert!(list.method == "GET" && list.path == "/deployment/v1/models");
    }
    f.server.no_extra();
}

#[test]
fn ipv6_loopback_delivers_streamed_text_with_the_expected_authority_and_path() {
    let list = || Reply::json(json!({"data":[{"id":"local-v6","type":"llm"}]}));
    let stream = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        json!({"choices":[{"index":0,"delta":{"role":"assistant","content":"完成"}}]}),
        json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]})
    );
    let mut f = Fixture::loopback(
        Ipv6Addr::LOCALHOST.into(),
        vec![list(), list(), Reply::stream(stream, false)],
    );
    let authority = format!("[::1]:{}", f.server.port());
    assert!(f.server.url() == format!("http://{authority}"));
    // This compatible catalog declares its own text capability. The default
    // IPv4 native profile must not be contacted to augment this origin.
    f.connect(LM, Protocol::ChatCompletions);
    let key = credential();
    f.save(Change::SetKey(LM, key.clone()));
    f.select(LM, "local-v6");
    let mut chunks = String::new();
    let answer = f
        .client
        .translate(
            f.store.prepare(&f.config).unwrap(),
            request(),
            &Cancel::new(),
            |part| chunks.push_str(part),
        )
        .unwrap();
    assert!(chunks == "完成" && answer.text == chunks);
    for (method, path) in [
        ("GET", "/deployment/v1/models"),
        ("GET", "/deployment/v1/models"),
        ("POST", "/deployment/v1/chat/completions"),
    ] {
        let sent = f.server.take();
        assert!(sent.header("host") == Some(authority.as_str()));
        assert!(sent.method == method && sent.path == path);
        expect_bearer(&sent, &key);
        if method == "POST" {
            assert!(sent.body["model"] == "local-v6" && sent.body["stream"] == true);
            assert!(sent.body["messages"][1]["content"] == request().text);
        }
    }
    f.server.no_extra();
}

#[test]
fn cancellation_during_the_native_identity_recheck_prevents_generation() {
    let protocol = Protocol::Responses;
    let (release, gate) = std::sync::mpsc::sync_channel(1);
    let mut replies = lm_catalog(protocol, "worker-b");
    replies.extend(lm_catalog(protocol, "worker-b"));
    replies.last_mut().unwrap().release = Some(gate);
    replies.push(lm_answer(protocol));
    let (mut f, native, gateway) = lm_setup(protocol, replies);
    f.select(LM, "worker-b");
    check_lm_discovery(&f, protocol, &native, &gateway);
    let client = f.client.clone();
    let pending = f.store.prepare(&f.config).unwrap();
    let cancel = Cancel::new();
    let worker_cancel = cancel.clone();
    std::thread::scope(|scope| {
        let worker = scope.spawn(move || {
            client.translate(pending, request(), &worker_cancel, |_| {
                panic!("unexpected progress before model verification")
            })
        });
        // The compatible ID is known, but it cannot authorize text until
        // the separate native identity response has been delivered.
        check_lm_discovery(&f, protocol, &native, &gateway);
        assert!(!worker.is_finished());
        cancel.cancel();
        release.send(()).unwrap();
        assert_eq!(worker.join().unwrap().err(), Some(Error::Cancelled));
    });
    f.server.no_extra();
}
