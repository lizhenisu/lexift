use super::{
    generation::{Kind, final_text},
    stream::Decoder,
    *,
};
use serde_json::json;
mod timeout;

fn parsed(kind: Kind, body: &[u8]) -> Result<String> {
    let mut decoder = Decoder::new(kind);
    for part in body.chunks(1) {
        decoder.push(part)?;
    }
    decoder.finish()
}

fn lines(values: &[serde_json::Value]) -> String {
    values
        .iter()
        .map(|v| format!("data: {v}\r\n\r\n"))
        .collect()
}

#[test]
fn single_byte_splits_preserve_unicode_line_breaks_and_suppress_reasoning() {
    let text = " 中\nβ\u{301}🚀 \r\n";
    let ollama = format!(
        "{}\n{}\n",
        json!({"done":false,"message":{"content":text,"thinking":"ignore"}}),
        json!({"done":true,"done_reason":"stop","message":{"content":""}})
    );
    let lm = lines(&[
        json!({"type":"reasoning.delta","content":"ignore"}),
        json!({"type":"message.delta","content":text}),
        json!({"type":"chat.end","result":{"output":[{"type":"message","content":text}]}}),
    ]);
    let chat = lines(&[
        json!({"choices":[{"index":0,"delta":{"reasoning_content":"ignore"}}]}),
        json!({"choices":[{"index":0,"delta":{"content":text}}]}),
        json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}),
        json!({"choices":[],"usage":{"output_tokens":4}}),
    ]) + "data: [DONE]";
    let responses = lines(&[
        json!({"type":"response.reasoning_summary_text.delta","delta":"ignore"}),
        json!({"type":"response.output_text.delta","delta":text}),
        json!({"type":"response.completed","response":{"status":"completed","output":[
            {"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":text}]}]}}),
    ]);
    for (kind, body) in [
        (Kind::Ollama, ollama),
        (Kind::LmStudio, lm),
        (Kind::Chat, chat),
        (Kind::Responses, responses),
    ] {
        assert!(parsed(kind, body.as_bytes()).unwrap() == text);
        assert!(parsed(kind, &body.as_bytes()[..body.len() - 8]).is_err());
        let mut invalid = body.into_bytes();
        invalid.push(0xff);
        assert_eq!(parsed(kind, &invalid), Err(Error::InvalidResponse));
    }
}

#[test]
fn rejected_and_inconsistent_streams_never_report_success() {
    let chat =
        lines(&[json!({"choices":[{"index":0,"delta":{"content":"a"},"finish_reason":"stop"}]})]);
    for suffix in [
        "",
        "data: [DONE]\n\ndata: [DONE]\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"late\"}}]}\n\ndata: [DONE]\n\n",
    ] {
        assert!(parsed(Kind::Chat, format!("{chat}{suffix}").as_bytes()).is_err());
    }
    for bad in [
        json!({"role":"user","content":"ignored"}),
        json!({"tool_calls":[{}]}),
        json!({"function_call":{}}),
        json!({"refusal":"refused"}),
        json!({"content":[]}),
    ] {
        let body = lines(&[json!({"choices":[{"index":0,"delta":bad,"finish_reason":"stop"}]})])
            + "data: [DONE]";
        assert!(parsed(Kind::Chat, body.as_bytes()).is_err());
    }
    let mismatch = lines(&[
        json!({"type":"message.delta","content":"first"}),
        json!({"type":"chat.end","result":{"output":[{"type":"message","content":"second"}]}}),
    ]);
    assert_eq!(
        parsed(Kind::LmStudio, mismatch.as_bytes()),
        Err(Error::Incomplete)
    );
    let mut huge = Decoder::new(Kind::Responses);
    huge.push(b":").unwrap();
    assert_eq!(
        huge.push(&vec![b'x'; http::MAX_BODY]),
        Err(Error::ResponseTooLarge)
    );
}

#[test]
fn lm_error_before_an_identical_partial_summary_cannot_complete_translation() {
    let first = concat!(
        "event: chat.start\r\ndata: {\"type\":\"chat.start\"}\r\n\r\n",
        "event: message.delta\r\ndata: {\"type\":\"message.delta\",\"content\":\"部分\"}\r\n\r\n",
    );
    let end = concat!(
        "event: chat.end\r\ndata: {\"type\":\"chat.end\",\"result\":{\"output\":[",
        "{\"type\":\"message\",\"content\":\"部分\"}]}}\r\n\r\n",
    );
    assert_eq!(
        parsed(Kind::LmStudio, format!("{first}{end}").as_bytes()).unwrap(),
        "部分"
    );
    for error in [
        "event: error\r\ndata: {\"type\":\"error\",\"error\":{\"type\":\"internal_error\"}}\r\n\r\n",
        "event:error\ndata: {\"type\":\"internal_error\"}\n\n",
        "event: tool_call.failure\ndata: {\"type\":\"tool_call.failure\"}\n\n",
        "event: message.end\ndata: {\"type\":\"chat.error\"}\n\n",
    ] {
        let stream = format!("{first}{error}{end}");
        assert_eq!(
            parsed(Kind::LmStudio, stream.as_bytes()),
            Err(Error::Incomplete)
        );
    }
}

#[test]
fn non_streaming_payloads_reject_tools_refusals_truncation_and_wrong_roles() {
    for message in [
        json!({"role":"user","content":"abc"}),
        json!({"role":"assistant","content":"abc","tool_calls":[{}]}),
        json!({"role":"assistant","content":"abc","refusal":"x"}),
        json!({"role":"assistant","content":"abc","function_call":{}}),
    ] {
        assert!(
            final_text(
                Kind::Chat,
                &json!({"choices":[{"message":message,"finish_reason":"stop"}]})
            )
            .is_err()
        );
        assert!(
            final_text(
                Kind::Ollama,
                &json!({"message":message,"done":true,"done_reason":"stop"})
            )
            .is_err()
        );
    }
    for (kind, body) in [
        (
            Kind::LmStudio,
            json!({"output":[{"type":"message","content":"abc"}],"stats":{"stop_reason":"maxTokensReached"}}),
        ),
        (Kind::Responses, json!({"status":"incomplete","output":[]})),
        (
            Kind::Responses,
            json!({"status":"completed","output":[{"type":"function_call"}]}),
        ),
        (
            Kind::Chat,
            json!({"choices":[{"finish_reason":"length","message":{"role":"assistant","content":"a"}}]}),
        ),
        (
            Kind::Ollama,
            json!({"done":true,"done_reason":"length","message":{"role":"assistant","content":"abc"}}),
        ),
    ] {
        assert_eq!(final_text(kind, &body), Err(Error::Incomplete));
    }
}

#[test]
fn provider_limits_follow_discovered_model_capabilities() {
    let mut m = Model {
        id: "sample".into(),
        lm_identity: None,
        aliases: vec![],
        reasoning: vec!["off".into(), "high".into()],
        issue: None,
    };
    let mut p = Parameters {
        reasoning: "high".into(),
        temperature: None,
        top_p: Some(95),
    };
    let ds = Provider::DeepSeek;
    p.validate(ds, &m).unwrap();
    p.top_p = Some(94);
    assert_eq!(p.validate(ds, &m), Err(Error::InvalidParameters));
    p.top_p = None;
    p.temperature = Some(10);
    assert_eq!(p.validate(ds, &m), Err(Error::InvalidParameters));
    p.reasoning = "off".into();
    p.validate(ds, &m).unwrap();
    p.temperature = Some(101);
    assert!(p.validate(Provider::LmStudio, &m).is_err());
    p.temperature = None;
    p.top_p = Some(99);
    assert!(p.validate(ds, &m).is_err());
    m.id = "deepseek-v4-pro".into();
    p.validate(ds, &m).unwrap();
    p.reasoning = "high".into();
    assert!(p.validate(ds, &m).is_err());
    p.top_p = None;
    p.reasoning = "unverified".into();
    assert_eq!(p.validate(ds, &m), Err(Error::Reasoning));
}

#[test]
fn deepl_free_and_pro_selection_requires_neither_network_nor_a_real_vault() {
    for (suffix, host) in [
        (":fx", "https://api-free.deepl.com"),
        ("", "https://api.deepl.com"),
    ] {
        let unique = format!("{}{suffix}", uuid::Uuid::new_v4().simple());
        let secret = Secret::new(unique.into_bytes()).unwrap();
        assert_eq!(Store::deepl_origin(&secret), host);
    }
}
