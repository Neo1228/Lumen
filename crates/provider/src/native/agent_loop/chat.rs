//! The chat completions wire of the built-in agent, with `/responses` for the models served
//! there only.

use std::path::Path;

use serde::Serialize;
use serde_json::{Value, json};

use super::wire::{Answer, PendingCall, Reply, Transport, Used, Wire};
use super::{images_to_drop, web_search_enabled};
use crate::config::truncate_chars;
use crate::model_table::{ModelPricing, model_info};
use crate::native::stream;
use crate::openai::responses;
use crate::openai_compat::cost_with_cache_write;
use crate::types::{ChatEvent, ChatRequest, ProviderError, Role};
use crate::wire::{
    CONTINUE_PROMPT, content_text, messages_json, reasoning_text, stop_of, usage_numbers,
};

/// Start of the user message that carries the screenshots of one round of tool calls.
const SCREENSHOT_NOTE: &str = "Screenshots returned by the tool calls above, in order.";

#[derive(Serialize)]
struct StreamOptions {
    include_usage: bool,
}

/// A chat completions request that borrows the transcript: screenshots make it large.
#[derive(Serialize)]
struct ChatBody<'a> {
    model: &'a str,
    messages: &'a [Value],
    stream: bool,
    stream_options: StreamOptions,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<&'a Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt_cache_key: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'static str>,
}

pub(crate) struct Chat<'a> {
    transport: Transport,
    request: &'a ChatRequest,
    messages: Vec<Value>,
    tools: Value,
    /// One routing key per conversation keeps its requests on the same cache.
    cache_key: Option<String>,
    responses: bool,
    pricing: ModelPricing,
}

impl Chat<'_> {
    pub(crate) fn open<'a>(
        transport: Transport,
        request: &'a ChatRequest,
        root: &Path,
    ) -> Box<dyn Wire + 'a> {
        let mut messages = messages_json(&request.system, &request.messages);
        let responses = responses::applies(
            &request.provider,
            &transport.base,
            &request.model,
            !request.side,
        );
        if !responses {
            responses::strip_items(&mut messages);
        }
        Box::new(Chat {
            cache_key: transport
                .base
                .contains("api.openai.com")
                .then(|| cache_key(root, request)),
            pricing: model_info(&request.provider, &request.model).pricing,
            transport,
            request,
            messages,
            tools: Value::Null,
            responses,
        })
    }

    fn post(&mut self, emit: &mut dyn FnMut(ChatEvent)) -> Result<(Value, bool), ProviderError> {
        let Transport {
            agent, base, key, ..
        } = &self.transport;
        let request = self.request;
        let body = ChatBody {
            model: &request.model,
            messages: &self.messages,
            stream: true,
            stream_options: StreamOptions {
                include_usage: true,
            },
            tools: (!request.side).then_some(&self.tools),
            tool_choice: (!request.side).then_some("auto"),
            prompt_cache_key: self.cache_key.as_deref(),
            reasoning_effort: crate::openai_compat::reasoning_effort(request),
        };
        let mut headers = None;
        // Both stream callbacks emit, so the sink is shared between them.
        let sink = std::cell::RefCell::new(&mut *emit);
        let mut on_text = |piece: &str| (sink.borrow_mut())(ChatEvent::Delta(piece.to_owned()));
        let result = if self.responses {
            responses::post(
                responses::Target {
                    agent,
                    base,
                    key,
                    cancel: &request.cancel,
                },
                &responses::Turn {
                    model: body.model,
                    messages: body.messages,
                    tools: body.tools,
                    prompt_cache_key: body.prompt_cache_key,
                    reasoning_effort: body.reasoning_effort,
                    web_search: base.contains("api.openai.com") && web_search_enabled(),
                },
                &mut headers,
                &mut on_text,
            )
        } else {
            stream::post_chat_stream(
                agent,
                base,
                key,
                &body,
                &request.cancel,
                &mut headers,
                &mut on_text,
                &mut |thought| (sink.borrow_mut())(ChatEvent::Thought(thought.to_owned())),
            )
        };
        if let Some(headers) = headers {
            emit(ChatEvent::ResponseHeaders(headers));
        }
        result
    }

    fn used(&self, usage: &Value) -> Used {
        let numbers = usage_numbers(usage);
        let written = usage
            .pointer("/prompt_tokens_details/cache_write_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        Used {
            input: numbers.input_tokens,
            output: numbers.output_tokens,
            cached: numbers.cached_input_tokens,
            cache_write: written,
            cost: step_cost(self.pricing, &numbers, written, usage),
            searches: usage[responses::SEARCHES_KEY].as_u64().unwrap_or(0),
            registry_priced: false,
        }
    }
}

/// Every step is priced the same way: the server's own cost, else the table price with the write
/// rate. Pricing only the steps that wrote the cache would leave the others at zero while the
/// nonzero total stops the registry from pricing them.
fn step_cost(
    pricing: ModelPricing,
    numbers: &crate::wire::UsageNumbers,
    written: u64,
    usage: &Value,
) -> f64 {
    if numbers.cost_usd > 0.0 || written > 0 || !pricing.is_priced() {
        cost_with_cache_write(pricing, numbers, usage)
    } else {
        pricing.cost_usd(
            numbers.input_tokens,
            numbers.cached_input_tokens,
            numbers.output_tokens,
        )
    }
}

impl Wire for Chat<'_> {
    fn limits_provider(&self) -> &'static str {
        crate::NATIVE_ID
    }

    fn history(&mut self) -> &mut Vec<Value> {
        &mut self.messages
    }

    fn prepare(&mut self, tools: Vec<Value>) {
        self.tools = Value::Array(tools);
    }

    fn prefix(&self) -> Option<(&Value, &[Value])> {
        let tools = if self.request.side {
            &Value::Null
        } else {
            &self.tools
        };
        Some((tools, &self.messages))
    }

    fn send(
        &mut self,
        turn: usize,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<Reply, ProviderError> {
        let mut shown = false;
        let mut watched = |event: ChatEvent| {
            shown |= matches!(event, ChatEvent::Delta(_));
            emit(event);
        };
        let mut result = self.post(&mut watched);
        // The host has no `/responses`: the same turn goes to chat completions.
        if let Err(err) = &result
            && self.responses
            && !shown
            && responses::note_missing(&self.transport.base, &self.request.model, err)
        {
            self.responses = false;
            responses::strip_items(&mut self.messages);
            result = self.post(emit);
        }
        let (response, streamed) = result?;
        let used = response
            .get("usage")
            .filter(|usage| !usage.is_null())
            .map(|usage| self.used(usage));
        let stop = stop_of(responses::finish_reason(&response));
        if stop == crate::wire::Stop::Complete
            && let Some(status) = responses::early_stop(&response)
        {
            emit(ChatEvent::Status(status));
        }
        let Some(message) = response.pointer("/choices/0/message") else {
            let detail = truncate_chars(&response.to_string(), 400);
            return Err(ProviderError::Parse(format!(
                "response missing choices[0].message: {detail}"
            )));
        };
        let text = content_text(message.get("content"));
        if !streamed {
            if let Some(thought) = reasoning_text(message) {
                emit(ChatEvent::Thought(thought.to_string()));
            }
            if !text.is_empty() {
                emit(ChatEvent::Delta(text.clone()));
            }
        }
        let calls = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .map(|calls| collect_calls(calls, turn))
            .unwrap_or_default();
        Ok(Reply {
            text,
            calls,
            stop,
            used,
            echo: message.clone(),
        })
    }

    fn explain(&self, error: ProviderError) -> ProviderError {
        responses::explain(&self.transport.base, &self.request.model, error)
    }

    fn rotates(&self) -> bool {
        [crate::OPENGATEWAY_ID, crate::NATIVE_ID].contains(&self.request.provider.as_str())
    }

    fn push_cut(&mut self, text: &str) {
        if !text.is_empty() {
            self.messages
                .push(json!({"role": "assistant", "content": text}));
        }
        self.messages
            .push(json!({"role": "user", "content": CONTINUE_PROMPT}));
    }

    fn push_feedback(&mut self, reply: Reply, feedback: String) {
        self.messages
            .push(json!({"role": "assistant", "content": reply.text}));
        self.messages
            .push(json!({"role": "user", "content": feedback}));
    }

    fn push_calls(&mut self, reply: &Reply) {
        let calls: Vec<Value> = reply
            .calls
            .iter()
            .map(|call| {
                json!({
                    "id": call.id,
                    "type": "function",
                    "function": {"name": call.name, "arguments": call.args_string}
                })
            })
            .collect();
        let content = if reply.text.is_empty() {
            Value::Null
        } else {
            Value::String(reply.text.clone())
        };
        let mut message = json!({"role": "assistant", "content": content, "tool_calls": calls});
        // The model's reasoning goes back with its tool results.
        if let Some(items) = reply.echo.get(responses::ITEMS_KEY) {
            message[responses::ITEMS_KEY] = items.clone();
        }
        self.messages.push(message);
    }

    fn push_results(&mut self, answers: Vec<Answer>) {
        for answer in answers {
            let content = match answer.image {
                Some((mime, data)) => json!([
                    {"type": "text", "text": answer.text},
                    {"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{data}")}}
                ]),
                None => Value::String(answer.text),
            };
            self.messages
                .push(json!({"role": "tool", "tool_call_id": answer.id, "content": content}));
        }
    }

    fn after_round(&mut self, start: usize) {
        lift_tool_images(&mut self.messages, start + 1);
    }
}

/// The calls of one model message. A missing call id becomes `call_<turn>_<index>`.
fn collect_calls(tool_calls: &[Value], turn: usize) -> Vec<PendingCall> {
    tool_calls
        .iter()
        .enumerate()
        .map(|(index, call)| {
            let id = call["id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .map_or_else(|| format!("call_{turn}_{index}"), str::to_owned);
            let name = call
                .pointer("/function/name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let args_value = call
                .pointer("/function/arguments")
                .cloned()
                .unwrap_or_else(|| Value::String("{}".to_string()));
            let args_string = match &args_value {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            PendingCall {
                id,
                name,
                args_string,
                args_value,
            }
        })
        .collect()
}

/// Chat completions only allows text in `tool` messages, so move the images of the messages
/// from `start` into one `user` message after them, then drop old images in batches.
fn lift_tool_images(messages: &mut Vec<Value>, start: usize) {
    let mut images: Vec<Value> = Vec::new();
    for message in messages.iter_mut().skip(start) {
        let content = &mut message["content"];
        let Value::Array(parts) = content else {
            continue;
        };
        let (mut found, text): (Vec<Value>, Vec<Value>) = std::mem::take(parts)
            .into_iter()
            .partition(|part| part["type"] == "image_url");
        images.append(&mut found);
        *content = text
            .into_iter()
            .next()
            .map_or_else(|| json!(""), |mut part| part["text"].take());
    }
    if images.is_empty() {
        return;
    }
    images.insert(0, json!({"type": "text", "text": SCREENSHOT_NOTE}));
    messages.push(json!({"role": "user", "content": images}));
    let mut shots: Vec<&mut Value> = messages
        .iter_mut()
        .filter(|message| {
            message["role"] == "user" && message["content"][0]["text"] == SCREENSHOT_NOTE
        })
        .filter_map(|message| message["content"].as_array_mut())
        .flat_map(|parts| parts.iter_mut())
        .filter(|part| part["type"] == "image_url")
        .collect();
    let drop = images_to_drop(shots.len());
    for part in shots.iter_mut().take(drop) {
        **part = json!({"type": "text", "text": "[older screenshot removed]"});
    }
}

/// Stable per conversation: the folder and the first thing the user asked.
pub(super) fn cache_key(root: &Path, request: &ChatRequest) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    root.hash(&mut hasher);
    request
        .messages
        .iter()
        .find(|message| message.role == Role::User)
        .map(|message| &message.content)
        .hash(&mut hasher);
    format!("lumen-{:016x}", hasher.finish())
}
