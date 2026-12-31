//! Streaming chat completions for the native agent loop: tokens reach the UI as they arrive, tool-call
//! deltas (`tool_calls[i].function.arguments` arrives in pieces, often split mid-JSON) are accumulated
//! per index into whole calls, and the result is handed back in the shape of a non-streamed response so
//! the loop above does not care which path produced it.
//!
//! Limits: at most [`MAX_CALLS`] tool calls per message, [`MAX_ARGUMENT_BYTES`] of arguments per call and
//! [`MAX_TEXT_BYTES`] of text; a stream past them fails instead of growing without bound. Cancellation is
//! seen while the server is silent too. A stream that ends with neither `[DONE]`
//! nor a finish reason was cut.

use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};

use crate::http::{cut_stream, exchange, is_success, parse_event, response_headers};
use crate::types::{ProviderError, ResponseHeaders};
use crate::wire::{content_text, error_text_from_value};

pub(super) const MAX_CALLS: usize = 64;
pub(super) const MAX_ARGUMENT_BYTES: usize = 1024 * 1024;
pub(super) const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;
/// Longest tool name accepted from streamed deltas.
pub(super) const MAX_TOOL_NAME_BYTES: usize = 1024;

#[derive(Debug, Default)]
struct PartialCall {
    id: String,
    name: String,
    arguments: String,
}

/// Collects a streamed assistant message.
#[derive(Debug, Default)]
pub(super) struct Assembler {
    text: String,
    calls: Vec<PartialCall>,
    usage: Option<Value>,
    finish_reason: Option<String>,
}

/// What one chunk added that the UI should show now.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Shown {
    pub(super) text: Option<String>,
    pub(super) thought: Option<String>,
}

impl Assembler {
    /// Fold one parsed SSE chunk in. `Err` for an in-stream error object or a limit.
    pub(super) fn push(&mut self, chunk: &Value) -> Result<Shown, ProviderError> {
        if let Some(error) = chunk.get("error").filter(|error| !error.is_null()) {
            return Err(ProviderError::Stream {
                message: error_text_from_value(chunk),
                status: error
                    .get("code")
                    .and_then(Value::as_u64)
                    .and_then(|code| u16::try_from(code).ok()),
            });
        }
        if let Some(usage) = chunk.get("usage").filter(|usage| usage.is_object()) {
            self.usage = Some(usage.clone());
        }
        let mut shown = Shown::default();
        if let Some(reason) = chunk
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
        {
            self.finish_reason = Some(reason.to_owned());
        }
        let Some(delta) = chunk.pointer("/choices/0/delta") else {
            return Ok(shown);
        };
        let text = content_text(delta.get("content"));
        if !text.is_empty() {
            if self.text.len().saturating_add(text.len()) > MAX_TEXT_BYTES {
                return Err(ProviderError::Parse(format!(
                    "response exceeds {MAX_TEXT_BYTES} bytes"
                )));
            }
            self.text.push_str(&text);
            shown.text = Some(text);
        }
        shown.thought = ["reasoning_content", "reasoning"]
            .iter()
            .find_map(|key| delta.get(key).and_then(Value::as_str))
            .filter(|thought| !thought.is_empty())
            .map(str::to_owned);
        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for (position, call) in calls.iter().enumerate() {
                let index = call
                    .get("index")
                    .and_then(Value::as_u64)
                    .map_or(position, |index| index as usize);
                if index >= MAX_CALLS {
                    return Err(ProviderError::Parse(format!(
                        "more than {MAX_CALLS} tool calls in one message"
                    )));
                }
                if self.calls.len() <= index {
                    self.calls.resize_with(index + 1, PartialCall::default);
                }
                let slot = &mut self.calls[index];
                if let Some(id) = call.get("id").and_then(Value::as_str) {
                    slot.id = id.to_owned();
                }
                if let Some(name) = call.pointer("/function/name").and_then(Value::as_str) {
                    if slot.name.len().saturating_add(name.len()) > MAX_TOOL_NAME_BYTES {
                        return Err(ProviderError::Parse(format!(
                            "tool call name exceeds {MAX_TOOL_NAME_BYTES} bytes"
                        )));
                    }
                    slot.name.push_str(name);
                }
                if let Some(piece) = call.pointer("/function/arguments").and_then(Value::as_str) {
                    if slot.arguments.len().saturating_add(piece.len()) > MAX_ARGUMENT_BYTES {
                        return Err(ProviderError::Parse(format!(
                            "tool call arguments exceed {MAX_ARGUMENT_BYTES} bytes"
                        )));
                    }
                    slot.arguments.push_str(piece);
                }
            }
        }
        Ok(shown)
    }

    /// The assembled message in the shape of a non-streamed response.
    pub(super) fn finish(self) -> Value {
        let tool_calls: Vec<Value> = self
            .calls
            .into_iter()
            .filter(|call| !call.name.is_empty())
            .map(|call| {
                json!({
                    "id": call.id,
                    "type": "function",
                    "function": {"name": call.name, "arguments": call.arguments},
                })
            })
            .collect();
        let mut message = json!({"role": "assistant", "content": self.text});
        if !tool_calls.is_empty() {
            message["tool_calls"] = Value::Array(tool_calls);
        }
        let mut response = json!({"choices": [{"message": message}]});
        if let Some(reason) = self.finish_reason {
            response["choices"][0]["finish_reason"] = Value::String(reason);
        }
        if let Some(usage) = self.usage {
            response["usage"] = usage;
        }
        response
    }
}

/// POST `body` with `stream: true` and assemble the answer. Returns the response (non-streamed shape) and
/// whether text/thoughts were already delivered through the callbacks (a gateway that ignores `stream`
/// answers with plain JSON: then nothing was delivered and the caller emits the text itself).
#[allow(
    clippy::too_many_arguments,
    reason = "transport, request, stream callbacks and event sink are all explicit"
)]
pub(super) fn post_chat_stream<B: serde::Serialize + ?Sized>(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    body: &B,
    cancel: &AtomicBool,
    headers_out: &mut Option<ResponseHeaders>,
    on_text: &mut dyn FnMut(&str),
    on_thought: &mut dyn FnMut(&str),
) -> Result<(Value, bool), ProviderError> {
    let url = format!("{}/chat/completions", base.trim_end_matches('/'));
    let builder = agent
        .post(&url)
        .header("Authorization", &format!("Bearer {key}"))
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream");
    let mut resp = exchange(builder, body, cancel, MAX_TEXT_BYTES as u64, None)?;
    *headers_out = response_headers(&resp.headers);
    if !is_success(resp.status) {
        return Err(resp.failure());
    }
    if !resp.is_stream {
        let text = resp.text()?;
        return serde_json::from_str(&text)
            .map(|value| (value, false))
            .map_err(ProviderError::Json);
    }
    let mut assembler = Assembler::default();
    let mut done = false;
    while let Some(payload) = resp.next()? {
        if payload.trim() == "[DONE]" {
            done = true;
            break;
        }
        let chunk = parse_event(&payload)?;
        let shown = assembler.push(&chunk)?;
        if let Some(thought) = shown.thought {
            on_thought(&thought);
        }
        if let Some(text) = shown.text {
            on_text(&text);
        }
    }
    if !done && assembler.finish_reason.is_none() {
        return Err(cut_stream("stream ended before the answer was complete"));
    }
    Ok((assembler.finish(), true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    fn chunk(value: Value) -> String {
        format!("data: {value}\n\n")
    }

    #[test]
    fn tool_call_arguments_split_mid_json_are_reassembled_per_index() {
        let mut assembler = Assembler::default();
        let feed = |assembler: &mut Assembler, value: Value| {
            assembler.push(&value).map(|shown| shown.text)
        };
        assert_eq!(
            feed(
                &mut assembler,
                json!({"choices":[{"delta":{"content":"Let me "}}]})
            )
            .ok(),
            Some(Some("Let me ".into()))
        );
        let _ = feed(
            &mut assembler,
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c0","function":{"name":"list_dir","arguments":"{\"pa"}},{"index":1,"id":"c1","function":{"name":"read_file","arguments":""}}]}}]}),
        );
        let _ = feed(
            &mut assembler,
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\".\"}"}},{"index":1,"function":{"arguments":"{\"path\":\"a.txt\"}"}}]}}]}),
        );
        let _ = feed(
            &mut assembler,
            json!({"usage":{"prompt_tokens":5,"completion_tokens":7},"choices":[]}),
        );
        let response = assembler.finish();
        let calls = response
            .pointer("/choices/0/message/tool_calls")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[0]
                .pointer("/function/arguments")
                .and_then(Value::as_str),
            Some("{\"path\":\".\"}")
        );
        assert_eq!(
            calls[1].pointer("/function/name").and_then(Value::as_str),
            Some("read_file")
        );
        assert_eq!(
            calls[1]
                .pointer("/function/arguments")
                .and_then(Value::as_str),
            Some("{\"path\":\"a.txt\"}")
        );
        assert_eq!(
            response
                .pointer("/choices/0/message/content")
                .and_then(Value::as_str),
            Some("Let me ")
        );
        assert_eq!(
            response
                .pointer("/usage/completion_tokens")
                .and_then(Value::as_u64),
            Some(7)
        );
    }

    /// A loopback server that streams `pieces` as raw TCP writes with pauses (so events are split
    /// mid-JSON across reads), or stalls after the first piece when `stall` is set.
    fn serve(pieces: Vec<String>, stall: bool) -> (String, Arc<AtomicBool>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        let closed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&closed);
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            if lumen_common::testutil::read_http_request(&mut stream).is_empty() {
                return;
            }
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            );
            for piece in pieces {
                if stream.write_all(piece.as_bytes()).is_err() || stream.flush().is_err() {
                    flag.store(true, Ordering::Relaxed);
                    return;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            if stall {
                // A slow model: an empty delta every 50 ms until the client hangs up.
                loop {
                    std::thread::sleep(Duration::from_millis(50));
                    if stream
                        .write_all(chunk(json!({"choices":[{"delta":{}}]})).as_bytes())
                        .is_err()
                    {
                        flag.store(true, Ordering::Relaxed);
                        return;
                    }
                }
            }
        });
        (base, closed)
    }

    fn agent() -> ureq::Agent {
        crate::http::new_agent(|config| config.timeout_global(Some(Duration::from_secs(30))))
    }

    #[test]
    fn a_split_sse_stream_delivers_tokens_incrementally_and_assembles_the_calls() {
        let events = [
            chunk(json!({"choices":[{"delta":{"content":"Hel"}}]})),
            chunk(json!({"choices":[{"delta":{"content":"lo"}}]})),
            chunk(json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c0","function":{"name":"list_dir","arguments":"{\"path\":"}}]}}]})),
            chunk(json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\".\"}"}}]}}]})),
            "data: [DONE]\n\n".to_string(),
        ]
        .concat();
        // Cut the byte stream at arbitrary points, including inside a JSON string.
        let bytes = events.as_bytes();
        let pieces: Vec<String> = [0, 17, 43, 90, 131, 177, 250, bytes.len()]
            .windows(2)
            .map(|w| {
                String::from_utf8_lossy(&bytes[w[0].min(bytes.len())..w[1].min(bytes.len())])
                    .into_owned()
            })
            .collect();
        let (base, _) = serve(pieces, false);
        let (mut texts, mut thoughts) = (Vec::new(), Vec::new());
        let cancel = AtomicBool::new(false);
        let result = post_chat_stream(
            &agent(),
            &base,
            "k",
            &json!({"stream": true}),
            &cancel,
            &mut None,
            &mut |t| texts.push(t.to_string()),
            &mut |t| thoughts.push(t.to_string()),
        );
        let Ok((response, streamed)) = result else {
            panic!("{result:?}")
        };
        assert!(streamed);
        assert_eq!(
            texts,
            vec!["Hel", "lo"],
            "tokens arrive one event at a time"
        );
        assert_eq!(
            response
                .pointer("/choices/0/message/tool_calls/0/function/arguments")
                .and_then(Value::as_str),
            Some("{\"path\":\".\"}")
        );
    }

    #[test]
    fn cancelling_a_stalled_stream_returns_promptly_and_closes_the_socket() {
        let (base, closed) = serve(
            vec![chunk(json!({"choices":[{"delta":{"content":"hi"}}]}))],
            true,
        );
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let started = std::time::Instant::now();
        let result = post_chat_stream(
            &agent(),
            &base,
            "k",
            &json!({"stream": true}),
            &cancel,
            &mut None,
            &mut |_| flag.store(true, Ordering::Relaxed),
            &mut |_| {},
        );
        assert!(
            matches!(result, Err(ProviderError::Cancelled)),
            "{result:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !closed.load(Ordering::Relaxed) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            closed.load(Ordering::Relaxed),
            "the server never saw the connection close"
        );
    }

    #[test]
    fn a_stream_without_done_or_a_finish_reason_is_cut_and_either_one_is_enough() {
        let text = chunk(json!({"choices":[{"delta":{"content":"half"}}]}));
        let finished = chunk(json!({"choices":[{"delta":{},"finish_reason":"stop"}]}));
        for (pieces, complete) in [
            (vec![text.clone()], false),
            (vec![text.clone(), finished], true),
            (vec![text, "data: [DONE]\n\n".to_string()], true),
        ] {
            let (base, _) = serve(pieces, false);
            let mut texts = Vec::new();
            let result = post_chat_stream(
                &agent(),
                &base,
                "k",
                &json!({"stream": true}),
                &AtomicBool::new(false),
                &mut None,
                &mut |t| texts.push(t.to_string()),
                &mut |_| {},
            );
            assert_eq!(result.is_ok(), complete, "{result:?}");
            assert_eq!(texts, vec!["half"]);
        }
    }

    #[test]
    fn stop_is_seen_while_the_server_says_nothing_before_and_after_the_headers() {
        for head in [
            "",
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n",
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            let base = format!("http://{}", listener.local_addr().expect("addr"));
            let (release, held) = std::sync::mpsc::channel::<()>();
            std::thread::spawn(move || {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let _ = lumen_common::testutil::read_http_request(&mut stream);
                let _ = stream.write_all(head.as_bytes());
                let _ = held.recv();
            });
            let cancel = Arc::new(AtomicBool::new(false));
            let stop = Arc::clone(&cancel);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                stop.store(true, Ordering::Relaxed);
            });
            let started = std::time::Instant::now();
            let result = post_chat_stream(
                &agent(),
                &base,
                "k",
                &json!({"stream": true}),
                &cancel,
                &mut None,
                &mut |_| {},
                &mut |_| {},
            );
            assert!(
                matches!(result, Err(ProviderError::Cancelled)),
                "{result:?}"
            );
            // The server never speaks: only seeing Stop ends the call this side of a timeout.
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "Stop was not seen: {:?}",
                started.elapsed()
            );
            drop(release);
        }
    }
}
