//! OpenAI's Responses API, for the models that take tool calls only there.
//!
//! The transcript of the tool loop stays in the chat completions shape, which trimming, history
//! replay and the prefix ledger read. This module translates one request on the way out and the
//! answer on the way back. Requests are stateless (`store: false`): the model's reasoning comes
//! back encrypted, is kept on the assistant message under [`ITEMS_KEY`] and is sent again with the
//! tool results, so the model does not reason from nothing after each call.

use std::collections::VecDeque;
use std::io::BufReader;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value, json};

use crate::http::{is_success, response_headers, send_json, status_error};
use crate::sse::SseReader;
use crate::types::{ProviderError, ResponseHeaders};
use crate::wire::{content_text, error_text_from_value};

/// The assistant message field holding the output items of a `/responses` answer. Only this
/// module reads it; chat completions requests must not carry it (see [`strip_items`]).
pub(crate) const ITEMS_KEY: &str = "responses_items";
/// Which endpoint and model made an item: encrypted reasoning is only accepted back there.
const SOURCE_KEY: &str = "lumen_source";
const MAX_ITEMS: usize = 256;
const MAX_ITEM_BYTES: usize = 8 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;

/// Whether requests for `model` of `provider` go to `{base}/responses`.
///
/// OpenAI serves tool calls of reasoning models from 5.4 on, and its `-codex` and `-pro` models at
/// all, only there, and the gateway lists those models under the same endpoint. A custom
/// OpenAI-compatible base keeps chat completions: many servers implement nothing else.
pub(crate) fn applies(provider: &str, base: &str, model: &str) -> bool {
    let name = if provider == crate::openai_compat::PROVIDER_ID {
        if !is_openai_host(base) {
            return false;
        }
        model
    } else {
        // The gateway names a model `<creator>/<model>`.
        let Some(name) = model.strip_prefix("openai/") else {
            return false;
        };
        name
    };
    responses_only(&name.to_ascii_lowercase())
}

/// `api.openai.com`, or one of its regional hosts.
fn is_openai_host(base: &str) -> bool {
    let rest = base.split_once("://").map_or(base, |(_, rest)| rest);
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    host == "api.openai.com" || host.ends_with(".api.openai.com")
}

fn responses_only(name: &str) -> bool {
    let reasoning_line = name.starts_with("gpt-") || name.starts_with('o');
    if reasoning_line
        && name
            .split('-')
            .skip(1)
            .any(|part| matches!(part, "codex" | "pro"))
    {
        return true;
    }
    let Some(version) = name.strip_prefix("gpt-") else {
        return false;
    };
    let end = version
        .find(|ch: char| !ch.is_ascii_digit() && ch != '.')
        .unwrap_or(version.len());
    let mut numbers = version[..end].split('.').map(str::parse::<u32>);
    let Some(Ok(major)) = numbers.next() else {
        return false;
    };
    let minor = numbers.next().and_then(Result::ok).unwrap_or(0);
    (major, minor) >= (5, 4)
}

/// Remove the Responses items from a transcript that goes to chat completions.
pub(crate) fn strip_items(messages: &mut [Value]) {
    for message in messages.iter_mut().filter_map(Value::as_object_mut) {
        message.remove(ITEMS_KEY);
    }
}

/// One model request, as the chat completions body would hold it.
pub(crate) struct Turn<'a> {
    pub(crate) model: &'a str,
    pub(crate) messages: &'a [Value],
    /// Chat completions function definitions; `None` offers no tools.
    pub(crate) tools: Option<&'a Value>,
    pub(crate) prompt_cache_key: Option<&'a str>,
    pub(crate) reasoning_effort: Option<&'a str>,
}

impl Turn<'_> {
    fn body(&self, source: &str, replay_reasoning: bool) -> Value {
        let mut input = Vec::with_capacity(self.messages.len());
        for message in self.messages {
            push_input(&mut input, message, source, replay_reasoning);
        }
        let mut body = json!({
            "model": self.model,
            "input": input,
            "store": false,
            "stream": true,
            // Newer models send it unasked; older ones need to be asked.
            "include": ["reasoning.encrypted_content"],
        });
        if let Some(tools) = self
            .tools
            .and_then(Value::as_array)
            .filter(|t| !t.is_empty())
        {
            body["tools"] = tools.iter().map(flat_tool).collect();
            body["tool_choice"] = json!("auto");
        }
        if let Some(key) = self.prompt_cache_key {
            body["prompt_cache_key"] = json!(key);
        }
        if let Some(effort) = self.reasoning_effort {
            body["reasoning"] = json!({"effort": effort});
        }
        body
    }
}

/// `{"type":"function","function":{…}}` with the function's fields at the top level. `strict` is
/// off, as in chat completions: left out, the API would rewrite the schema to a strict one.
fn flat_tool(tool: &Value) -> Value {
    let mut flat = tool
        .get("function")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    flat.insert("type".to_owned(), json!("function"));
    flat.insert("strict".to_owned(), json!(false));
    Value::Object(flat)
}

/// Content parts of a user message: a plain string, or text and image parts.
fn user_content(content: &Value) -> Value {
    let Some(parts) = content.as_array() else {
        return content.clone();
    };
    parts
        .iter()
        .map(|part| {
            if part["type"] == "image_url" {
                json!({"type": "input_image", "image_url": part["image_url"]["url"]})
            } else {
                json!({"type": "input_text", "text": part["text"]})
            }
        })
        .collect()
}

fn function_call(call: &Value) -> Value {
    json!({
        "type": "function_call",
        "call_id": call["id"],
        "name": call["function"]["name"],
        "arguments": call["function"]["arguments"],
    })
}

fn push_input(input: &mut Vec<Value>, message: &Value, source: &str, replay_reasoning: bool) {
    let content = &message["content"];
    match message["role"].as_str() {
        Some("tool") => input.push(json!({
            "type": "function_call_output",
            "call_id": message["tool_call_id"],
            "output": content_text(Some(content)),
        })),
        Some("assistant") => push_assistant(input, message, source, replay_reasoning),
        Some("user") => input.push(json!({"role": "user", "content": user_content(content)})),
        Some(role) => input.push(json!({"role": role, "content": content})),
        None => {}
    }
}

/// The items the model sent, in their order, then whatever the message holds beyond them. Call
/// arguments always come from the message: trimming shortens them there.
fn push_assistant(input: &mut Vec<Value>, message: &Value, source: &str, replay_reasoning: bool) {
    let mut calls: VecDeque<&Value> = message["tool_calls"]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    let mut text_sent = false;
    let items = message[ITEMS_KEY]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| replay_reasoning && item[SOURCE_KEY] == source);
    for item in items {
        let mut item = item.clone();
        if let Some(map) = item.as_object_mut() {
            map.remove(SOURCE_KEY);
        }
        if item["type"] == "function_call" {
            let Some(at) = calls.iter().position(|call| call["id"] == item["call_id"]) else {
                continue;
            };
            if let Some(call) = calls.remove(at) {
                item["name"] = call["function"]["name"].clone();
                item["arguments"] = call["function"]["arguments"].clone();
            }
        }
        text_sent |= item["type"] == "message";
        input.push(item);
    }
    let text = content_text(message.get("content"));
    if !text_sent && !text.is_empty() {
        input.push(json!({"role": "assistant", "content": text}));
    }
    input.extend(calls.into_iter().map(function_call));
}

/// The answer as it arrives.
#[derive(Debug, Default)]
struct Collector {
    /// Text already handed to the caller.
    text: String,
    items: Vec<Value>,
    item_bytes: usize,
    usage: Value,
    /// A further message item began after text was shown.
    new_paragraph: bool,
    finished: bool,
}

fn stream_error(error: &Value) -> ProviderError {
    let message = error_text_from_value(error);
    // The code names the failure (`context_length_exceeded`, `rate_limit_exceeded`).
    let message = match error["code"].as_str() {
        Some(code) if !message.contains(code) => format!("{code}: {message}"),
        _ => message,
    };
    ProviderError::Stream {
        message,
        status: error["status"].as_u64().and_then(|s| u16::try_from(s).ok()),
    }
}

impl Collector {
    fn keep(&mut self, item: &Value) -> Result<(), ProviderError> {
        self.item_bytes = self.item_bytes.saturating_add(item.to_string().len());
        if self.items.len() >= MAX_ITEMS || self.item_bytes > MAX_ITEM_BYTES {
            return Err(ProviderError::Parse(format!(
                "response exceeds {MAX_ITEMS} items or {MAX_ITEM_BYTES} bytes"
            )));
        }
        self.items.push(item.clone());
        Ok(())
    }

    /// Fold one event in; returns the text to show now.
    fn push(&mut self, event: &Value) -> Result<Option<String>, ProviderError> {
        match event["type"].as_str().unwrap_or_default() {
            "response.output_item.added" => {
                self.new_paragraph |= event["item"]["type"] == "message" && !self.text.is_empty();
            }
            "response.output_text.delta" | "response.refusal.delta" => {
                let Some(delta) = event["delta"].as_str().filter(|delta| !delta.is_empty()) else {
                    return Ok(None);
                };
                let shown = if std::mem::take(&mut self.new_paragraph) {
                    format!("\n\n{delta}")
                } else {
                    delta.to_owned()
                };
                if self.text.len().saturating_add(shown.len()) > MAX_TEXT_BYTES {
                    return Err(ProviderError::Parse(format!(
                        "response exceeds {MAX_TEXT_BYTES} bytes"
                    )));
                }
                self.text.push_str(&shown);
                return Ok(Some(shown));
            }
            "response.output_item.done" => self.keep(&event["item"])?,
            "response.completed" | "response.incomplete" => {
                self.complete(&event["response"])?;
            }
            "response.failed" => return Err(stream_error(&event["response"]["error"])),
            "error" => {
                let error = event.get("error").unwrap_or(event);
                return Err(stream_error(error));
            }
            _ => {}
        }
        Ok(None)
    }

    fn complete(&mut self, response: &Value) -> Result<(), ProviderError> {
        if !response["error"].is_null() {
            return Err(stream_error(&response["error"]));
        }
        if self.items.is_empty() {
            for item in response["output"].as_array().into_iter().flatten() {
                self.keep(item)?;
            }
        }
        self.usage = response["usage"].clone();
        self.finished = true;
        Ok(())
    }

    /// The answer in the shape of a chat completions response.
    fn finish(self, source: &str) -> Result<Value, ProviderError> {
        if !self.finished {
            return Err(ProviderError::Stream {
                message: "stream ended before response.completed".to_owned(),
                status: None,
            });
        }
        let texts: Vec<String> = self
            .items
            .iter()
            .filter(|item| item["type"] == "message")
            .map(|item| {
                item["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|part| part.get("text").or_else(|| part.get("refusal")))
                    .filter_map(Value::as_str)
                    .collect::<String>()
            })
            .filter(|text| !text.is_empty())
            .collect();
        let content = if texts.is_empty() {
            self.text
        } else {
            texts.join("\n\n")
        };
        let calls: Vec<Value> = self
            .items
            .iter()
            .filter(|item| item["type"] == "function_call")
            .map(|item| {
                json!({
                    "id": item["call_id"],
                    "type": "function",
                    "function": {"name": item["name"], "arguments": item["arguments"]},
                })
            })
            .collect();
        let mut message = json!({"role": "assistant", "content": content});
        if !calls.is_empty() {
            message["tool_calls"] = Value::Array(calls);
        }
        // Without reasoning or a phase the message itself says all there is to send back.
        if self
            .items
            .iter()
            .any(|item| item["type"] == "reasoning" || item.get("phase").is_some())
        {
            message[ITEMS_KEY] = self
                .items
                .into_iter()
                .filter(|item| {
                    matches!(
                        item["type"].as_str(),
                        Some("reasoning" | "message" | "function_call")
                    )
                })
                .map(|mut item| {
                    if let Some(map) = item.as_object_mut() {
                        // Held once, in `tool_calls`.
                        map.remove("arguments");
                        map.insert(SOURCE_KEY.to_owned(), json!(source));
                    }
                    item
                })
                .collect();
        }
        let mut response = json!({"choices": [{"message": message}]});
        if let Some(usage) = chat_usage(&self.usage) {
            response["usage"] = usage;
        }
        Ok(response)
    }
}

/// Responses usage under the names chat completions gives it.
fn chat_usage(usage: &Value) -> Option<Value> {
    let usage = usage.as_object()?;
    let mut chat = Map::new();
    for (from, to) in [
        ("input_tokens", "prompt_tokens"),
        ("output_tokens", "completion_tokens"),
        ("input_tokens_details", "prompt_tokens_details"),
        ("cost", "cost"),
    ] {
        if let Some(value) = usage.get(from) {
            chat.insert(to.to_owned(), value.clone());
        }
    }
    Some(Value::Object(chat))
}

/// Where to send, and what stops it.
#[derive(Clone, Copy)]
pub(crate) struct Target<'a> {
    pub(crate) agent: &'a ureq::Agent,
    pub(crate) base: &'a str,
    pub(crate) key: &'a str,
    pub(crate) cancel: &'a AtomicBool,
}

/// POST `turn` to `{base}/responses` and answer in the shape of a chat completions response, with
/// whether its text was already delivered through `on_text`.
pub(crate) fn post(
    target: Target<'_>,
    turn: &Turn<'_>,
    headers_out: &mut Option<ResponseHeaders>,
    on_text: &mut dyn FnMut(&str),
) -> Result<(Value, bool), ProviderError> {
    let base = target.base.trim_end_matches('/');
    let url = format!("{base}/responses");
    let source = format!("{base} {}", turn.model);
    let send = |replay_reasoning: bool| {
        let builder = target
            .agent
            .post(&url)
            .header("Authorization", &format!("Bearer {}", target.key))
            .header("Content-Type", "application/json")
            .header("Accept", "text/event-stream");
        send_json(builder, &turn.body(&source, replay_reasoning))
    };
    let mut resp = send(true)?;
    let mut status = resp.status().as_u16();
    if !is_success(status) {
        let error = status_error(&mut resp, status);
        // A key of another organisation or a rerouted gateway cannot read earlier reasoning.
        if status != 400 || !error.to_string().contains("encrypted") {
            return Err(error);
        }
        resp = send(false)?;
        status = resp.status().as_u16();
        if !is_success(status) {
            return Err(status_error(&mut resp, status));
        }
    }
    *headers_out = response_headers(resp.headers());
    let is_stream = resp
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().contains("text/event-stream"));
    let mut answer = Collector::default();
    if !is_stream {
        let text = crate::http::read_body_text(&mut resp, MAX_ITEM_BYTES as u64)?;
        answer.complete(&serde_json::from_str(&text).map_err(ProviderError::Json)?)?;
        return Ok((answer.finish(&source)?, false));
    }
    // `response.completed` carries every output item on one line.
    let mut events =
        SseReader::with_line_limit(BufReader::new(resp.body_mut().as_reader()), MAX_ITEM_BYTES);
    while !answer.finished
        && let Some(payload) = events.next_payload()?
    {
        if target.cancel.load(Ordering::Relaxed) {
            return Err(ProviderError::Cancelled);
        }
        if payload.trim() == "[DONE]" {
            break;
        }
        let event: Value = serde_json::from_str(payload).map_err(ProviderError::Json)?;
        if let Some(text) = answer.push(&event)? {
            on_text(&text);
        }
    }
    if target.cancel.load(Ordering::Relaxed) {
        return Err(ProviderError::Cancelled);
    }
    Ok((answer.finish(&source)?, true))
}

#[cfg(test)]
#[path = "responses_tests.rs"]
mod tests;
