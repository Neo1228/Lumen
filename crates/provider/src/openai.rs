//! OpenGateway (OpenAI-compatible) streaming chat completions.

pub(crate) mod responses;

use std::path::Path;

use serde_json::{Value, json};

use crate::http::{cut_stream, emit_response_headers, exchange, is_success, parse_event};
use crate::model_table::{ModelPricing, model_info};
use crate::native::{Answer, Reply, Transport, Wire, drive};
use crate::openai_compat::cost_with_cache_write;
use crate::sse::parse_sse_payload;
use crate::types::{ChatEvent, ChatRequest, ProviderError};
use crate::wire::{CONTINUE_PROMPT, Stop, messages_json, stop_of};

pub(crate) const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

/// What a stream has delivered so far.
#[derive(Debug, Default)]
pub(crate) struct StreamState {
    pub(crate) text: String,
    pub(crate) done: bool,
    /// The model's table price, for what the server does not price itself.
    pub(crate) pricing: ModelPricing,
}

/// Handle one SSE payload. Returns `true` when the stream is finished (`[DONE]`).
///
/// Errors are returned, not emitted: [`send_opengateway`] reports them once.
pub(crate) fn process_sse_payload(
    payload: &str,
    state: &mut StreamState,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<bool, ProviderError> {
    if payload.len() > crate::sse::MAX_SSE_PAYLOAD_BYTES {
        return Err(ProviderError::Parse(format!(
            "SSE payload exceeds {} bytes",
            crate::sse::MAX_SSE_PAYLOAD_BYTES
        )));
    }
    let chunk = parse_sse_payload(payload);
    if let Some(err) = chunk.error {
        return Err(err.into());
    }
    if let Some(thought) = chunk.thought {
        emit(ChatEvent::Thought(thought));
    }
    if let Some(delta) = chunk.delta {
        if state.text.len().saturating_add(delta.len()) > MAX_RESPONSE_BYTES {
            return Err(ProviderError::Parse(format!(
                "response exceeds {MAX_RESPONSE_BYTES} bytes"
            )));
        }
        state.text.push_str(&delta);
        emit(ChatEvent::Delta(delta));
    }
    if let Some(usage) = chunk.usage {
        // Once per stream: read the one field the fast chunk parser does not keep.
        let raw: Value = serde_json::from_str(payload).unwrap_or(Value::Null);
        let written = raw["usage"]["prompt_tokens_details"]["cache_write_tokens"]
            .as_u64()
            .unwrap_or(0);
        if written > 0 {
            emit(ChatEvent::CacheWrite { tokens: written });
        }
        emit(ChatEvent::Usage {
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cached_input_tokens: usage.cached_input_tokens,
            cost_usd: cost_with_cache_write(state.pricing, &usage, &raw["usage"]),
        });
    }
    state.done |= chunk.done;
    Ok(chunk.done)
}

pub(crate) fn send_opengateway(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    let transport = Transport {
        agent: agent.clone(),
        base: base.to_owned(),
        key: key.to_owned(),
        open: Plain::open,
    };
    drive(&transport, request, emit)
}

/// Chat completions without tools: one reply, which the agent loop retries and continues.
struct Plain<'a> {
    transport: Transport,
    request: &'a ChatRequest,
    messages: Vec<Value>,
    responses: bool,
}

impl Plain<'_> {
    fn open<'a>(
        transport: Transport,
        request: &'a ChatRequest,
        _root: &Path,
    ) -> Box<dyn Wire + 'a> {
        let mut messages = messages_json(&request.system, &request.messages);
        let responses =
            responses::applies(&request.provider, &transport.base, &request.model, false);
        if !responses {
            responses::strip_items(&mut messages);
        }
        Box::new(Plain {
            transport,
            request,
            messages,
            responses,
        })
    }
}

impl Wire for Plain<'_> {
    fn agentic(&self) -> bool {
        false
    }

    fn limits_provider(&self) -> &'static str {
        crate::NATIVE_ID
    }

    fn history(&mut self) -> &mut Vec<Value> {
        &mut self.messages
    }

    fn prepare(&mut self, _tools: Vec<Value>) {}

    fn prefix(&self) -> Option<(&Value, &[Value])> {
        Some((&Value::Null, &self.messages))
    }

    fn send(
        &mut self,
        _turn: usize,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<Reply, ProviderError> {
        let Transport {
            agent, base, key, ..
        } = &self.transport;
        let mut text = String::new();
        let mut outcome = if self.responses {
            respond(
                agent,
                base,
                key,
                self.request,
                &self.messages,
                &mut text,
                emit,
            )
        } else {
            chat_round(
                agent,
                base,
                key,
                self.request,
                &self.messages,
                &mut text,
                emit,
            )
        };
        if let Err(error) = &outcome
            && self.responses
            && text.is_empty()
            && responses::note_missing(base, &self.request.model, error)
        {
            self.responses = false;
            responses::strip_items(&mut self.messages);
            outcome = chat_round(
                agent,
                base,
                key,
                self.request,
                &self.messages,
                &mut text,
                emit,
            );
        }
        Ok(Reply {
            stop: outcome?,
            text,
            calls: Vec::new(),
            used: None,
            echo: Value::Null,
        })
    }

    fn explain(&self, error: ProviderError) -> ProviderError {
        responses::explain(&self.transport.base, &self.request.model, error)
    }

    /// With nothing shown, the caller's key and base rotation asks again.
    fn rotates(&self) -> bool {
        true
    }

    fn push_cut(&mut self, text: &str) {
        if !text.is_empty() {
            self.messages
                .push(json!({"role": "assistant", "content": text}));
        }
        self.messages
            .push(json!({"role": "user", "content": CONTINUE_PROMPT}));
    }

    // A wire without tools has no stop checks and no calls.
    fn push_feedback(&mut self, _reply: Reply, _feedback: String) {}

    fn push_calls(&mut self, _reply: &Reply) {}

    fn push_results(&mut self, _answers: Vec<Answer>) {}

    fn after_round(&mut self, _start: usize) {}
}

/// One chat completions request; what it shows is also collected in `text`.
fn chat_round(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    messages: &[Value],
    text: &mut String,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<Stop, ProviderError> {
    let url = format!("{}/chat/completions", base.trim_end_matches('/'));
    let mut body = json!({
        "model": request.model,
        "messages": messages,
        "stream": true,
        "stream_options": {"include_usage": true},
    });
    if let Some(effort) = crate::openai_compat::reasoning_effort(request) {
        body["reasoning_effort"] = json!(effort);
    }
    let builder = agent
        .post(&url)
        .header("Authorization", &format!("Bearer {key}"))
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream");
    let mut resp = exchange(
        builder,
        &body,
        &request.cancel,
        MAX_RESPONSE_BYTES as u64,
        None,
    )?;
    emit_response_headers(&resp.headers, emit);
    if !is_success(resp.status) {
        return Err(resp.failure());
    }
    let mut state = StreamState {
        pricing: model_info(&request.provider, &request.model).pricing,
        ..StreamState::default()
    };
    let mut reason = None;
    let ended = loop {
        let payload = match resp.next() {
            Ok(Some(payload)) => payload,
            Ok(None) => break Ok(()),
            Err(error) => break Err(error),
        };
        if let Some(found) = finish_reason_of(&payload) {
            reason = Some(found);
        }
        // Half an event is what a dropped connection leaves.
        if !payload.ends_with(['}', ']'])
            && let Err(error @ ProviderError::StreamRead(_)) = parse_event(&payload)
        {
            break Err(error);
        }
        match process_sse_payload(&payload, &mut state, emit) {
            Ok(false) => {}
            Ok(true) => break Ok(()),
            Err(error) => break Err(error),
        }
    };
    text.push_str(&state.text);
    ended?;
    if !state.done && reason.is_none() {
        return Err(cut_stream("stream ended before the answer was complete"));
    }
    Ok(stop_of(reason.as_deref()))
}

/// The finish reason of one chunk; most chunks carry none and are not parsed again.
fn finish_reason_of(payload: &str) -> Option<String> {
    if !payload.contains("\"finish_reason\"") {
        return None;
    }
    let chunk: Value = serde_json::from_str(payload).ok()?;
    chunk["choices"][0]["finish_reason"]
        .as_str()
        .map(str::to_owned)
}

/// The same turn without tools, for a model served only by `/responses`.
fn respond(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    messages: &[Value],
    text: &mut String,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<Stop, ProviderError> {
    let mut headers = None;
    let (answer, streamed) = responses::post(
        responses::Target {
            agent,
            base,
            key,
            cancel: &request.cancel,
        },
        &responses::Turn {
            model: &request.model,
            messages,
            tools: None,
            prompt_cache_key: None,
            reasoning_effort: crate::openai_compat::reasoning_effort(request),
            web_search: false,
        },
        &mut headers,
        &mut |piece| {
            text.push_str(piece);
            emit(ChatEvent::Delta(piece.to_owned()));
        },
    )?;
    if let Some(headers) = headers {
        emit(ChatEvent::ResponseHeaders(headers));
    }
    if !streamed {
        *text = crate::wire::content_text(answer.pointer("/choices/0/message/content"));
        if !text.is_empty() {
            emit(ChatEvent::Delta(text.clone()));
        }
    }
    if let Some(usage) = answer.get("usage") {
        let written = usage["prompt_tokens_details"]["cache_write_tokens"]
            .as_u64()
            .unwrap_or(0);
        if written > 0 {
            emit(ChatEvent::CacheWrite { tokens: written });
        }
        let numbers = crate::wire::usage_numbers(usage);
        let pricing = model_info(&request.provider, &request.model).pricing;
        emit(ChatEvent::Usage {
            input_tokens: numbers.input_tokens,
            output_tokens: numbers.output_tokens,
            cached_input_tokens: numbers.cached_input_tokens,
            cost_usd: cost_with_cache_write(pricing, &numbers, usage),
        });
    }
    let stop = stop_of(responses::finish_reason(&answer));
    if stop == Stop::Complete
        && let Some(status) = responses::early_stop(&answer)
    {
        emit(ChatEvent::Status(status));
    }
    Ok(stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_response_that_wrote_the_cache_is_priced_with_the_write_rate() {
        let payload = r#"{"choices":[],"usage":{"prompt_tokens":1000000,"completion_tokens":0,
            "prompt_tokens_details":{"cached_tokens":0,"cache_write_tokens":1000000}}}"#
            .replace('\n', "");
        let priced = |model: &str, payload: &str| {
            let mut state = StreamState {
                pricing: model_info("opengateway", model).pricing,
                ..StreamState::default()
            };
            let mut cost = None;
            process_sse_payload(payload, &mut state, &mut |event| {
                if let ChatEvent::Usage { cost_usd, .. } = event {
                    cost = Some(cost_usd);
                }
            })
            .map(|_| cost)
        };
        let written = priced("openai/gpt-5.6-terra", &payload).ok().flatten();
        assert!(
            written.is_some_and(|cost| (cost - 2.5).abs() < 1e-9),
            "{written:?}"
        );
        // The server's own price wins, and a model without a price stays unpriced here.
        let own = payload.replace(
            "\"completion_tokens\":0",
            "\"completion_tokens\":0,\"cost\":0.5",
        );
        assert_eq!(
            priced("openai/gpt-5.6-terra", &own).ok().flatten(),
            Some(0.5)
        );
        assert_eq!(priced("unknown/model", &payload).ok().flatten(), Some(0.0));
    }
}
