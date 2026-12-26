//! Byte-oriented framing keeps UTF-8 split across arbitrary HTTP chunks intact.
use super::{
    discover::remote,
    generation::{Kind, check_message, final_text},
    http::{MAX_BODY, chunk},
};
use crate::{Cancel, Error, Result};
use serde_json::Value;

pub(super) struct Decoder {
    kind: Kind,
    line: Vec<u8>,
    event: String,
    text: String,
    stopped: bool,
    complete: bool,
    after_cr: bool,
    total: usize,
}

fn rejected_event(name: &str) -> bool {
    name.contains("tool_call")
        || name.contains("function_call")
        || name.contains("refusal")
        || matches!(
            name,
            "response.failed" | "response.incomplete" | "error" | "chat.error"
        )
}

impl Decoder {
    pub(super) fn new(kind: Kind) -> Self {
        Self {
            kind,
            line: vec![],
            event: String::new(),
            text: String::new(),
            stopped: false,
            complete: false,
            after_cr: false,
            total: 0,
        }
    }

    pub(super) fn push(&mut self, chunk: &[u8]) -> Result<()> {
        if chunk.len() > MAX_BODY - self.total {
            return Err(Error::ResponseTooLarge);
        }
        self.total += chunk.len();
        for &byte in chunk {
            if self.after_cr && byte == b'\n' {
                self.after_cr = false;
                continue;
            }
            self.after_cr = byte == b'\r';
            if self.after_cr || byte == b'\n' {
                self.line()?;
            } else {
                self.line.push(byte);
            }
        }
        Ok(())
    }

    fn line(&mut self) -> Result<()> {
        let mut bytes = std::mem::take(&mut self.line);
        let line = std::str::from_utf8(&bytes).map_err(|_| Error::InvalidResponse)?;
        if self.kind == Kind::Ollama {
            if !line.trim().is_empty() {
                self.parse(line)?;
            }
        } else if line.is_empty() {
            self.flush()?;
        } else if let Some(data) = line.strip_prefix("data:") {
            self.event.push_str(data.strip_prefix(' ').unwrap_or(data));
            self.event.push('\n');
        } else if let Some(name) = line.strip_prefix("event:") {
            // Some servers still end a failed stream with the partial text.
            if rejected_event(name.trim()) {
                return Err(Error::Incomplete);
            }
        } else if !(line.starts_with(':') || line.starts_with("id:") || line.starts_with("retry:"))
        {
            return Err(Error::InvalidResponse);
        }
        bytes.clear();
        self.line = bytes;
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        if !self.event.is_empty() {
            let mut data = std::mem::take(&mut self.event);
            data.pop();
            if !data.is_empty() {
                self.parse(&data)?;
            }
            data.clear();
            self.event = data;
        }
        Ok(())
    }

    fn append(&mut self, content: &Value) -> Result<()> {
        if content.is_null() {
            return Ok(());
        }
        if self.stopped {
            return Err(Error::Incomplete);
        }
        self.text
            .push_str(content.as_str().ok_or(Error::Incomplete)?);
        Ok(())
    }

    fn parse(&mut self, data: &str) -> Result<()> {
        if self.complete {
            return Err(Error::Incomplete);
        }
        if data == "[DONE]" {
            if self.kind != Kind::Chat || !self.stopped {
                return Err(Error::Incomplete);
            }
            self.complete = true;
            return Ok(());
        }
        let value: Value = serde_json::from_str(data).map_err(|_| Error::InvalidResponse)?;
        if !value["error"].is_null() {
            return Err(Error::Incomplete);
        }
        match self.kind {
            Kind::Ollama => {
                if remote(&value) {
                    return Err(Error::Incomplete);
                }
                check_message(&value["message"])?;
                self.append(&value["message"]["content"])?;
                if value["done"] == true {
                    if value["done_reason"] != "stop" {
                        return Err(Error::Incomplete);
                    }
                    self.complete = true;
                }
            }
            Kind::Chat => {
                let choices = value["choices"].as_array().ok_or(Error::Incomplete)?;
                if choices.is_empty() && self.stopped && value["usage"].is_object() {
                    return Ok(());
                }
                if choices.len() != 1 || choices[0]["index"] != 0 || self.stopped {
                    return Err(Error::Incomplete);
                }
                let choice = &choices[0];
                check_message(&choice["delta"])?;
                self.append(&choice["delta"]["content"])?;
                if !choice["finish_reason"].is_null() {
                    if choice["finish_reason"] != "stop" {
                        return Err(Error::Incomplete);
                    }
                    self.stopped = true;
                }
            }
            Kind::Responses | Kind::LmStudio => {
                let name = value["type"].as_str().ok_or(Error::Incomplete)?;
                if rejected_event(name) {
                    return Err(Error::Incomplete);
                }
                match (self.kind, name) {
                    (Kind::Responses, "response.output_text.delta")
                        if value["delta"].is_string() =>
                    {
                        self.append(&value["delta"])?
                    }
                    (Kind::LmStudio, "message.delta") if value["content"].is_string() => {
                        self.append(&value["content"])?
                    }
                    (Kind::Responses, "response.completed") | (Kind::LmStudio, "chat.end") => {
                        let key = if self.kind == Kind::Responses {
                            "response"
                        } else {
                            "result"
                        };
                        if final_text(self.kind, &value[key])? != self.text {
                            return Err(Error::Incomplete);
                        }
                        self.complete = true;
                    }
                    (
                        Kind::Responses,
                        "response.output_item.added" | "response.output_item.done",
                    ) => {
                        if !matches!(
                            value["item"]["type"].as_str(),
                            Some("message" | "reasoning")
                        ) {
                            return Err(Error::Incomplete);
                        }
                        check_message(&value["item"])?;
                    }
                    (
                        _,
                        "response.output_text.delta"
                        | "message.delta"
                        | "response.completed"
                        | "chat.end",
                    ) => return Err(Error::Incomplete),
                    _ => (), // Lifecycle and reasoning metadata do not belong to the answer.
                }
            }
        }
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<String> {
        if !self.line.is_empty() {
            self.line()?;
        }
        self.flush()?;
        if !self.complete {
            return Err(Error::Incomplete);
        }
        if self.text.trim().is_empty() {
            return Err(Error::EmptyResult);
        }
        Ok(self.text)
    }
}

pub(super) async fn read(
    mut response: reqwest::Response,
    kind: Kind,
    cancel: &Cancel,
    mut progress: impl FnMut(&str),
) -> Result<String> {
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.split(';').next())
        .unwrap_or_default()
        .trim();
    if kind != Kind::Ollama && !content_type.eq_ignore_ascii_case("text/event-stream") {
        return Err(Error::InvalidResponse);
    }
    let mut decoder = Decoder::new(kind);
    let mut sent = 0;
    while let Some(bytes) = chunk(&mut response).await? {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        decoder.push(&bytes)?;
        if decoder.text.len() > sent {
            progress(&decoder.text[sent..]);
            sent = decoder.text.len();
        }
    }
    let text = decoder.finish()?;
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if text.len() > sent {
        progress(&text[sent..]);
    }
    Ok(text)
}
