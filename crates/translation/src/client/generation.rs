use super::{Endpoint, discover::remote, http::Http, stream};
use crate::*;
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Ollama,
    LmStudio,
    Chat,
    Responses,
}

impl Endpoint {
    pub(super) fn kind(&self) -> Kind {
        match (self.provider, self.protocol) {
            (_, Protocol::Responses) => Kind::Responses,
            (_, Protocol::ChatCompletions) => Kind::Chat,
            (Provider::Ollama, _) => Kind::Ollama,
            (Provider::LmStudio, _) => Kind::LmStudio,
            _ => Kind::Chat,
        }
    }
}

pub(super) struct Generation<'a> {
    pub system: &'a str,
    pub text: &'a str,
    pub model: &'a Model,
    pub parameters: &'a Parameters,
    pub streaming: bool,
}

impl Generation<'_> {
    pub(super) fn payload(&self, ep: &Endpoint) -> Result<(&'static str, Value)> {
        if self.model.issue.is_some() {
            return Err(Error::Unavailable);
        }
        let p = self.parameters;
        p.validate(ep.provider, self.model)?;
        let mut body = json!({"model":self.model.id,"stream":self.streaming});
        let path = match ep.kind() {
            Kind::Ollama | Kind::Chat => {
                body["messages"] = json!([{"role":"system","content":self.system},{"role":"user","content":self.text}]);
                if ep.kind() == Kind::Ollama {
                    if !self.model.reasoning.is_empty() {
                        body["think"] = match p.reasoning.as_str() {
                            "off" => json!(false),
                            "on" => json!(true),
                            level => json!(level),
                        };
                    }
                    "/api/chat"
                } else {
                    if ep.provider == Provider::DeepSeek {
                        body["reasoning_effort"] = json!(if p.reasoning == "off" {
                            "none"
                        } else {
                            &p.reasoning
                        });
                    }
                    "/chat/completions"
                }
            }
            Kind::LmStudio => {
                body["input"] = json!(self.text);
                body["system_prompt"] = json!(self.system);
                body["store"] = json!(false);
                body["integrations"] = json!([]);
                if !self.model.reasoning.is_empty() {
                    body["reasoning"] = json!(p.reasoning);
                }
                "/api/v1/chat"
            }
            Kind::Responses => {
                body["store"] = json!(false);
                body["instructions"] = json!(self.system);
                body["input"] = json!(self.text);
                "/responses"
            }
        };
        if p.top_p.is_some() || p.temperature.is_some() {
            let fields = if ep.kind() == Kind::Ollama {
                &mut body["options"]
            } else {
                &mut body
            };
            if let Some(v) = p.temperature {
                fields["temperature"] = json!(f64::from(v) / 100.);
            }
            if let Some(v) = p.top_p {
                fields["top_p"] = json!(f64::from(v) / 100.);
            }
        }
        Ok((path, body))
    }
}

pub(super) fn check_message(value: &Value) -> Result<()> {
    if !value.is_object()
        || (!value["role"].is_null() && value["role"] != "assistant")
        || !value["refusal"].is_null()
        || !value["function_call"].is_null()
        || (!value["tool_calls"].is_null()
            && !value["tool_calls"].as_array().is_some_and(Vec::is_empty))
    {
        return Err(Error::Incomplete);
    }
    Ok(())
}

pub(super) fn final_text(kind: Kind, value: &Value) -> Result<String> {
    if !value["error"].is_null() {
        return Err(Error::Incomplete);
    }
    let mut text = String::new();
    match kind {
        Kind::Ollama | Kind::Chat => {
            let message = if kind == Kind::Ollama {
                if remote(value) || value["done"] != true || value["done_reason"] != "stop" {
                    return Err(Error::Incomplete);
                }
                &value["message"]
            } else {
                let choices = value["choices"].as_array().ok_or(Error::Incomplete)?;
                if choices.len() != 1
                    || choices[0]["finish_reason"] != "stop"
                    || (!choices[0]["index"].is_null() && choices[0]["index"] != 0)
                {
                    return Err(Error::Incomplete);
                }
                &choices[0]["message"]
            };
            check_message(message)?;
            if message["role"] != "assistant" {
                return Err(Error::Incomplete);
            }
            text.push_str(message["content"].as_str().ok_or(Error::Incomplete)?);
        }
        Kind::LmStudio | Kind::Responses => {
            if kind == Kind::Responses
                && (value["status"] != "completed" || !value["incomplete_details"].is_null())
            {
                return Err(Error::Incomplete);
            }
            if kind == Kind::LmStudio
                && !value["stats"]["stop_reason"].is_null()
                && !matches!(
                    value["stats"]["stop_reason"].as_str(),
                    Some("eosFound" | "stopStringFound" | "stop")
                )
            {
                return Err(Error::Incomplete);
            }
            for item in value["output"].as_array().ok_or(Error::Incomplete)? {
                if item["type"] == "reasoning" {
                    continue;
                }
                check_message(item)?;
                if item["type"] != "message" {
                    return Err(Error::Incomplete);
                }
                if kind == Kind::LmStudio {
                    text.push_str(item["content"].as_str().ok_or(Error::Incomplete)?);
                } else {
                    if item["role"] != "assistant" || item["status"] != "completed" {
                        return Err(Error::Incomplete);
                    }
                    for part in item["content"].as_array().ok_or(Error::Incomplete)? {
                        if part["type"] != "output_text" {
                            return Err(Error::Incomplete);
                        }
                        text.push_str(part["text"].as_str().ok_or(Error::Incomplete)?);
                    }
                }
            }
        }
    }
    if text.trim().is_empty() {
        return Err(Error::EmptyResult);
    }
    Ok(text)
}

impl Http {
    pub(super) async fn deepl(&self, ep: &Endpoint, request: Request) -> Result<Translation> {
        let mut body = json!({"text":[request.text],"target_lang":request.target.deepl_code()});
        if request.source != SourceLanguage::Auto {
            body["source_lang"] = json!(request.source.deepl_code());
        }
        let result = self
            .json(
                ep,
                "/v2/translate",
                Some(body),
                self.generation.min(Duration::from_secs(20)),
            )
            .await?;
        let translations = result["translations"]
            .as_array()
            .ok_or(Error::InvalidResponse)?;
        if translations.is_empty() {
            return Err(Error::EmptyResult);
        }
        if translations.len() != 1 {
            return Err(Error::InvalidResponse);
        }
        let item = &translations[0];
        let text = item["text"].as_str().ok_or(Error::InvalidResponse)?;
        if text.trim().is_empty() {
            return Err(Error::EmptyResult);
        }
        Ok(Translation {
            text: text.to_owned(),
            detected: item["detected_source_language"]
                .as_str()
                .and_then(SourceLanguage::detected),
        })
    }

    pub(super) async fn generate(
        &self,
        ep: &Endpoint,
        request: Generation<'_>,
        cancel: &Cancel,
        progress: impl FnMut(&str),
    ) -> Result<String> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let (path, body) = request.payload(ep)?;
        if request.streaming {
            let response = self.send(ep, path, Some(body), self.generation).await?;
            stream::read(response, ep.kind(), cancel, progress).await
        } else {
            let value = self.json(ep, path, Some(body), self.generation).await?;
            final_text(ep.kind(), &value)
        }
    }
}
