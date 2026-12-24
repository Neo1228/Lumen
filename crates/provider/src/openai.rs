//! OpenGateway (OpenAI-compatible) streaming chat completions.

use std::io::BufReader;

use serde_json::json;

use crate::emit::{cancelled, check_cancel, fail, is_cancelled};
use crate::http::{emit_response_headers, is_success, send_json, status_error};
use crate::sse::{SseReader, parse_sse_payload};
use crate::types::{ChatEvent, ChatRequest, ProviderError};
use crate::wire::messages_json;

pub(crate) const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

/// What a stream has delivered so far.
#[derive(Debug, Default)]
pub(crate) struct StreamState {
    pub(crate) text: String,
    pub(crate) done: bool,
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
        emit(ChatEvent::Usage {
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cached_input_tokens: usage.cached_input_tokens,
            cost_usd: usage.cost_usd,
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
    let mut body = json!({
        "model": request.model,
        "messages": messages_json(&request.system, &request.messages),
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
    let mut resp = send_json(builder, &body)?;
    emit_response_headers(resp.headers(), emit);
    let status = resp.status().as_u16();
    if !is_success(status) {
        return Err(status_error(&mut resp, status));
    }

    let mut state = StreamState::default();
    let mut events = SseReader::new(BufReader::new(resp.body_mut().as_reader()));
    while let Some(payload) = events.next_payload()? {
        if is_cancelled(request) {
            return Err(ProviderError::Cancelled);
        }
        if process_sse_payload(&payload, &mut state, emit)? {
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
