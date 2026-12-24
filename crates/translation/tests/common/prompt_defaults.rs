use super::*;

// A line count mismatch remains a quality signal, never a reason to rewrite
// an answer, re-submit a sentence, or silently add to a custom template.
#[test]
fn automatic_source_and_custom_templates_use_one_untouched_message_on_each_ollama_route() {
    let provider = Provider::Ollama;
    let custom = "  Custom {target_language}\r\n({target_language})  ";
    let sample = "Select the first item.\n\nSave all 8 files.";
    for protocol in Protocol::ALL {
        let mut replies = Vec::new();
        for i in 0..4 {
            replies.push(list(provider, protocol));
            if protocol == Protocol::Native {
                replies.push(Reply::json(json!({"capabilities":["completion"]})));
            }
            if i > 0 {
                replies.push(stream(provider, protocol));
            }
        }
        let mut fixture = Fixture::new(replies);
        fixture.connect(provider, protocol);
        fixture.select(provider, "local-test");
        for i in 0..3 {
            if i == 1 {
                fixture.save(Change::Prompt(custom.into()));
            }
            let saved = fixture.store.load().unwrap();
            let template = if i == 0 {
                DEFAULT_TRANSLATION_PROMPT
            } else {
                custom
            };
            assert!(saved.prompt == template && saved.source == SourceLanguage::Auto);
            let source = if i == 2 {
                SourceLanguage::English
            } else {
                saved.source
            };
            let mut emitted = String::new();
            let answer = fixture
                .client
                .translate(
                    saved.binding().prepare(&fixture.store).unwrap(),
                    Request {
                        source,
                        target: saved.target,
                        text: sample.into(),
                    },
                    &Cancel::new(),
                    |part| emitted.push_str(part),
                )
                .unwrap();
            assert!(emitted == "回复 1" && answer.text == emitted);
            assert!(fixture.store.load().unwrap() == saved);
        }
        for i in 0..4 {
            let native = protocol == Protocol::Native;
            let route = if native {
                "/api/tags"
            } else {
                "/deployment/v1/models"
            };
            assert!(fixture.server.take().path == route);
            if native {
                assert!(fixture.server.take().path == "/api/show");
            }
            if i == 0 {
                continue;
            }
            let sent = fixture.server.take();
            let template = if i == 1 {
                DEFAULT_TRANSLATION_PROMPT
            } else {
                custom
            };
            let mut system = template.replace("{target_language}", "Simplified Chinese");
            if i == 3 {
                system.push_str("\n\nSource language: English.");
            }
            let (path, expected) = if protocol == Protocol::Responses {
                (
                    "/deployment/v1/responses",
                    json!({"model":"local-test","stream":true,
                    "input":sample,"instructions":system,"store":false}),
                )
            } else {
                let path = if native {
                    "/api/chat"
                } else {
                    "/deployment/v1/chat/completions"
                };
                (
                    path,
                    json!({"model":"local-test","stream":true,"messages":[
                    {"role":"system","content":system},{"role":"user","content":sample}]}),
                )
            };
            assert!(sent.method == "POST" && sent.path == path && sent.body == expected);
        }
        fixture.server.no_extra();
    }
}
