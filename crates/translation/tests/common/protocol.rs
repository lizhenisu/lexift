use super::*;
use serde_json::Value;
#[path = "interrupt.rs"]
mod interrupt;
#[path = "prompt_defaults.rs"]
mod prompt_defaults;

fn list(p: Provider, protocol: Protocol) -> Reply {
    Reply::json(if protocol != Protocol::Native || p == Provider::DeepSeek {
        json!({"data":[{"id":"local-test","type":"llm","effort":{"supported_levels":["low","high"]}}]})
    } else if p == Provider::Ollama {
        json!({"models":[{"name":"local-test"}]})
    } else {
        json!({"models":[{"type":"llm","key":"local-test","loaded_instances":[{"id":"current"}],
            "capabilities":{"reasoning":{"allowed_options":["off","low","high"]}}}]})
    })
}

fn show() -> Reply {
    Reply::json(json!({"capabilities":["completion"],"thinking":{"values":[false,true]}}))
}

fn complete(p: Provider, protocol: Protocol, text: &str) -> Value {
    match (p, protocol) {
        (_, Protocol::Responses) => {
            json!({"status":"completed","output":[{"type":"reasoning"},{"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":text}]}]})
        }
        (Provider::Ollama, Protocol::Native) => {
            json!({"done":true,"done_reason":"stop","message":{"role":"assistant","content":text,"thinking":"hidden"}})
        }
        (Provider::LmStudio, Protocol::Native) => {
            json!({"output":[{"type":"reasoning","content":"hidden"},{"type":"message","content":text}],"stats":{"stop_reason":"eosFound"}})
        }
        _ => {
            json!({"choices":[{"index":0,"finish_reason":"stop","message":{"role":"assistant","content":text,"reasoning_content":"hidden"}}]})
        }
    }
}

fn stream(p: Provider, protocol: Protocol) -> Reply {
    let header = ": heartbeat\r\n\r\n";
    let body = match (p, protocol) {
        (_, Protocol::Responses) => format!(
            "{header}data: {}\r\n\r\ndata: {}\n\n",
            json!({"type":"response.output_text.delta","delta":"回复 1"}),
            json!({"type":"response.completed","response":complete(p,protocol,"回复 1")})
        ),
        (Provider::Ollama, Protocol::Native) => format!(
            "{}\n{}\n",
            json!({"message":{"role":"assistant","content":"回","thinking":"hidden"},"done":false}),
            complete(p, protocol, "复 1")
        ),
        (Provider::LmStudio, Protocol::Native) => format!(
            "{header}data: {}\n\ndata: {}\n\ndata: {}\n\n",
            json!({"type":"reasoning.delta","content":"hidden"}),
            json!({"type":"message.delta","content":"回复 1"}),
            json!({"type":"chat.end","result":complete(p,protocol,"回复 1")})
        ),
        _ => format!(
            "{header}data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
            json!({"choices":[{"index":0,"delta":{"role":"assistant","content":"回复 1","reasoning_content":"hidden"}}]}),
            json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]})
        ),
    };
    Reply::stream(body, p == Provider::Ollama && protocol == Protocol::Native)
}

#[test]
fn all_native_and_compatible_protocols_freeze_prompts_and_verify_stream_completion() {
    for p in [Provider::Ollama, Provider::LmStudio, Provider::DeepSeek] {
        for protocol in Protocol::ALL {
            let ollama = p == Provider::Ollama && protocol == Protocol::Native;
            let mut replies = vec![];
            for i in 0..3 {
                replies.push(list(p, protocol));
                if ollama {
                    replies.push(show());
                }
                if i == 1 {
                    replies.push(stream(p, protocol));
                }
                if i == 2 {
                    replies.push(Reply::json(complete(p, protocol, "完整结果")));
                }
            }
            let mut f = Fixture::new(replies);
            f.connect(p, protocol);
            let key = credential();
            f.save(Change::SetKey(p, key.clone()));
            f.select(p, "local-test");
            f.save(Change::Prompt("Target {target_language}".into()));
            let prepared = f.store.prepare(&f.config).unwrap();
            f.save(Change::Prompt("new {target_language}".into()));
            f.save(Change::Options(
                p,
                "local-test".into(),
                Default::default(),
                false,
            ));
            let mut chunks = String::new();
            let translated = f
                .client
                .translate(prepared, request(), &Cancel::new(), |part| {
                    chunks.push_str(part)
                })
                .unwrap();
            assert!(chunks == translated.text && translated.text == "回复 1");
            assert!(f.translate().unwrap().text == "完整结果");
            for i in 0..3 {
                let discovery = f.server.take();
                let route = match (p, protocol) {
                    (Provider::Ollama, Protocol::Native) => "/api/tags",
                    (Provider::LmStudio, Protocol::Native) => "/api/v1/models",
                    (_, Protocol::Native) => "/models",
                    _ => "/deployment/v1/models",
                };
                assert!(discovery.method == "GET" && discovery.path == route);
                assert!(
                    discovery
                        .header("authorization")
                        .unwrap()
                        .strip_prefix("Bearer ")
                        .unwrap()
                        .as_bytes()
                        == key.expose()
                );
                if ollama {
                    let check = f.server.take();
                    assert!(
                        check.path == "/api/show" && check.body == json!({"model":"local-test"})
                    );
                }
                if i == 0 {
                    continue;
                }
                let sent = f.server.take();
                let body = &sent.body;
                let (path, system, text) = match (p, protocol) {
                    (_, Protocol::Responses) => (
                        "/deployment/v1/responses",
                        &body["instructions"],
                        &body["input"],
                    ),
                    (Provider::LmStudio, Protocol::Native) => {
                        assert!(body["store"] == false && body["integrations"] == json!([]));
                        ("/api/v1/chat", &body["system_prompt"], &body["input"])
                    }
                    _ => {
                        let path = if ollama {
                            "/api/chat"
                        } else if protocol == Protocol::Native {
                            "/chat/completions"
                        } else {
                            "/deployment/v1/chat/completions"
                        };
                        assert!(
                            body["messages"][0]["role"] == "system"
                                && body["messages"][1]["role"] == "user"
                        );
                        (
                            path,
                            &body["messages"][0]["content"],
                            &body["messages"][1]["content"],
                        )
                    }
                };
                assert!(sent.path == path && sent.method == "POST");
                assert!(
                    *system
                        == if i == 1 {
                            "Target Simplified Chinese"
                        } else {
                            "new Simplified Chinese"
                        }
                );
                assert!(*text == request().text);
                assert!(body["stream"] == (i == 1));
                assert!(body.get("tools").is_none() && body.get("previous_response_id").is_none());
                assert!(body.get("temperature").is_none() && body.get("top_p").is_none());
                if protocol == Protocol::Responses
                    || (protocol == Protocol::Native && p == Provider::LmStudio)
                {
                    assert!(body["store"] == false);
                }
                if ollama {
                    assert!(body["think"] == false);
                }
            }
            f.server.no_extra();
        }
    }
}

#[test]
fn ollama_rechecks_cloud_capabilities_before_sending_text() {
    let p = Provider::Ollama;
    let native = Protocol::Native;
    let mut f = Fixture::new(vec![
        list(p, native),
        show(),
        list(p, native),
        Reply::json(json!({"remote_host":"unavailable","capabilities":["completion"]})),
        Reply::json(json!({})),
    ]);
    f.connect(p, native);
    f.select(p, "local-test");
    assert_eq!(f.translate().err(), Some(Error::Unavailable));
    for _ in 0..4 {
        assert!(f.server.take().path != "/api/chat");
    }
    f.server.no_extra();
}

#[test]
fn lm_studio_requires_unique_ids_and_keeps_protocol_header_values_separate() {
    let p = Provider::LmStudio;
    let mut f = Fixture::new(vec![
        Reply::json(
            json!({"data":[{"id":"instance"},{"id":"nonloaded"},{"id":"label"},{"id":"ambiguous"},{"id":"embed"}]}),
        ),
        Reply::json(json!({"models":[
            {"key":"known","type":"llm","name":"label","loaded_instances":[{"id":"instance"},{"id":"ambiguous"}]},
            {"key":"nonloaded","type":"llm","name":"label","loaded_instances":[{"id":"ambiguous"}]},
            {"key":"embed","type":"embedding"}]})),
    ]);
    let mut draft = f.config.draft(p);
    draft.current_mut().base_url = f.server.url();
    draft.protocol = Protocol::Responses;
    draft.current_mut().base_url = format!("{}/gateway/v1", f.server.url());
    draft.current_mut().authentication = Authentication::Headers;
    let proof = credential();
    draft.current_mut().headers = vec![HeaderDraft {
        name: "Authorization".into(),
        value: Some(proof.clone()),
    }];
    f.save(Change::Connection(draft));
    let connection = f
        .store
        .prepare_connection(&f.config, &f.config.draft(p))
        .unwrap();
    let catalog = f.client.discover(&connection, &Cancel::new()).unwrap();
    let issue = |id: &str| catalog.models.iter().find(|m| m.id == id).unwrap().issue;
    assert_eq!(issue("instance"), None);
    assert_eq!(issue("nonloaded"), None);
    assert_eq!(issue("label"), Some(ModelIssue::Unknown));
    assert_eq!(issue("ambiguous"), Some(ModelIssue::Unknown));
    assert_eq!(issue("embed"), Some(ModelIssue::Embedding));
    let compatible = f.server.take();
    assert!(compatible.path == "/gateway/v1/models");
    assert!(compatible.header("authorization").unwrap().as_bytes() == proof.expose());
    let native = f.server.take();
    assert!(native.path == "/api/v1/models");
    assert!(native.header("authorization").is_none());
}

#[test]
fn batch_is_serial_non_streaming_and_never_sends_custom_translation_prompt() {
    let p = Provider::DeepSeek;
    let mut f = Fixture::new(vec![
        Reply::json(json!({"data":[{"id":"a"},{"id":"b"},{"id":"c","type":"embedding"}]})),
        Reply::body(429, "{}"),
        Reply::json(complete(p, Protocol::Native, "OK")),
    ]);
    f.connect(p, Protocol::Native);
    f.save(Change::SetKey(p, credential()));
    f.save(Change::Prompt(
        "custom-sensitive-placeholder {target_language}".into(),
    ));
    let connection = f
        .store
        .prepare_connection(&f.config, &f.config.draft(p))
        .unwrap();
    let models = ["a", "b", "c"].map(|id| Model {
        id: id.into(),
        lm_identity: None,
        aliases: vec![],
        reasoning: vec![],
        issue: None,
    });
    let mut statuses = vec![];
    let before = f.store.load().unwrap();
    assert_eq!(
        f.client.batch(&connection, &[], &Cancel::new(), |_| {}),
        Err(Error::NoModel)
    );
    f.client
        .batch(&connection, &models, &Cancel::new(), |test| {
            statuses.push(test.result)
        })
        .unwrap();
    assert_eq!(
        statuses,
        [Err(Error::RateLimited), Ok(()), Err(Error::Unavailable)]
    );
    assert_eq!(before, f.store.load().unwrap());
    f.server.take();
    for id in ["a", "b"] {
        let request = f.server.take();
        assert!(request.body["model"] == id && request.body["stream"] == false);
        assert!(request.body["messages"][0]["content"] == "Reply with only OK.");
        assert!(request.body["messages"][1]["content"] == "Hello");
    }
    f.server.no_extra();
}
