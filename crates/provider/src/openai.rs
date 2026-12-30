//! OpenGateway (OpenAI-compatible) streaming chat completions.

pub(crate) mod responses;

use std::io::BufReader;

use serde_json::{Value, json};

use crate::emit::{cancelled, check_cancel, fail, is_cancelled};
use crate::http::{emit_response_headers, is_success, send_json, status_error};
use crate::model_table::{ModelPricing, model_info};
use crate::openai_compat::cost_with_cache_write;
use crate::sse::{SseReader, parse_sse_payload};
use crate::types::{ChatEvent, ChatRequest, ProviderError};
use crate::wire::messages_json;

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
    check_cancel(request, emit)?;
    match stream_completion(agent, base, key, request, emit) {
        Err(ProviderError::Cancelled) => cancelled(emit),
        Err(err) => fail(emit, err),
        Ok(()) => Ok(()),
    }
}

fn stream_completion(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    let url = format!("{}/chat/completions", base.trim_end_matches('/'));
    let mut messages = messages_json(&request.system, &request.messages);
    if responses::applies(&request.provider, base, &request.model, false) {
        match respond(agent, base, key, request, &messages, emit) {
            Err(error) if responses::note_missing(base, &request.model, &error) => {}
            answered => return answered,
        }
    }
    responses::strip_items(&mut messages);
    let mut body = json!({
        "model": request.model,
        "messages": messages,
        "stream": true,
        "stream_options": {"include_usage": true},
    });
    if let Some(effort) = crate::openai_compat::reasoning_effort(request) {
        body["reasoning_effort"] = json!(effort);
    }
    if let Some(prefix) = crate::prefix::PrefixWatch::new(request) {
        let wire = body["messages"].as_array().map_or(&[][..], Vec::as_slice);
        prefix.observe(request, &Value::Null, wire, emit);
    }
    let builder = agent
        .post(&url)
        .header("Authorization", &format!("Bearer {key}"))
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream");
    let mut resp = send_json(builder, &body)?;
    emit_response_headers(resp.headers(), emit);
    let status = resp.status().as_u16();
    if !is_success(status) {
        let error = status_error(&mut resp, status);
        return Err(responses::explain(base, &request.model, error));
    }
    let mut state = StreamState {
        pricing: model_info(&request.provider, &request.model).pricing,
        ..StreamState::default()
    };
    let mut events = SseReader::new(BufReader::new(resp.body_mut().as_reader()));
    while let Some(payload) = events.next_payload()? {
        if is_cancelled(request) {
            return Err(ProviderError::Cancelled);
        }
        if process_sse_payload(payload, &mut state, emit)? {
            break;
        }
    }
    if is_cancelled(request) {
        return Err(ProviderError::Cancelled);
    }
    if !state.done {
        emit(ChatEvent::Status("stream ended without [DONE]".to_string()));
    }
    emit(ChatEvent::Done { text: state.text });
    Ok(())
}

/// The same turn without tools, for a model served only by `/responses`.
fn respond(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    messages: &[Value],
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    if let Some(prefix) = crate::prefix::PrefixWatch::new(request) {
        prefix.observe(request, &Value::Null, messages, emit);
    }
    let mut headers = None;
    let mut text = String::new();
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
        text = crate::wire::content_text(answer.pointer("/choices/0/message/content"));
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
    if let Some(status) = responses::early_stop(&answer) {
        emit(ChatEvent::Status(status));
    }
    emit(ChatEvent::Done { text });
    Ok(())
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
