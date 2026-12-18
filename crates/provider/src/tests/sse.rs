//! SSE framing and chunk parsing, including the edge cases of a real network stream.

use std::io::{self, BufReader, Cursor, Read};

use serde_json::json;

use crate::openai::{MAX_RESPONSE_BYTES, StreamState, process_sse_payload};
use crate::sse::{
    MAX_SSE_LINE_BYTES, MAX_SSE_PAYLOAD_BYTES, SseChunk, SseReader, parse_sse_payload,
};
use crate::types::{ChatEvent, ChatMessage, ProviderError, Role};
use crate::wire::messages_json;

/// Parse one raw SSE line the way a stream would deliver it.
pub(super) fn parse_sse_line(raw: &str) -> SseChunk {
    let line = raw.trim();
    match line.strip_prefix("data:") {
        Some(data) if !line.starts_with(':') => parse_sse_payload(data),
        _ => SseChunk::default(),
    }
}

fn payloads(input: &[u8]) -> Result<Vec<String>, ProviderError> {
    let mut reader = SseReader::new(BufReader::new(Cursor::new(input.to_vec())));
    let mut out = Vec::new();
    while let Some(payload) = reader.next_payload()? {
        out.push(payload);
    }
    Ok(out)
}

#[test]
fn parses_direct_payloads_and_preserves_line_parser() {
    let chunk = parse_sse_payload(
        r#"{"choices":[{"delta":{"content":"hi","reasoning_content":"think"}}]}"#,
    );
    assert_eq!(chunk.delta.as_deref(), Some("hi"));
    assert_eq!(chunk.thought.as_deref(), Some("think"));
    let line = parse_sse_line("data: {\"choices\":[{\"delta\":{\"content\":\"line\"}}]}\r\n");
    assert_eq!(line.delta.as_deref(), Some("line"));
    assert!(parse_sse_line("data: [DONE]").done);
    assert!(parse_sse_payload("[DONE]").done);
    assert!(parse_sse_line(": comment").delta.is_none());
    let usage =
        parse_sse_payload(r#"{"usage":{"prompt_tokens":3,"completion_tokens":4,"cost":0.5}}"#);
    assert_eq!(
        usage.usage,
        Some(crate::wire::UsageNumbers {
            input_tokens: 3,
            output_tokens: 4,
            cached_input_tokens: 0,
            cost_usd: 0.5,
        })
    );
}

#[test]
fn reports_malformed_json_payload() {
    let chunk = parse_sse_payload("{not json");
    assert_eq!(
        chunk.error.as_ref().map(|fault| fault.message.as_str()),
        Some("invalid JSON in SSE stream")
    );
    let mut state = StreamState::default();
    let result = process_sse_payload("{not json", &mut state, &mut |_| {});
    assert!(matches!(
        result,
        Err(ProviderError::Stream { status: None, .. })
    ));
    assert!(!state.done);
}

#[test]
fn crlf_multiline_comments_and_blank_separators() {
    let stream = b": keepalive\r\nevent: message\r\nid: 7\r\ndata: {\"a\":\r\ndata: 1}\r\n\r\n\r\n\r\ndata: [DONE]\r\n\r\n";
    assert_eq!(
        payloads(stream).unwrap(),
        vec!["{\"a\":\n1}".to_string(), "[DONE]".to_string()]
    );
}

#[test]
fn last_event_without_trailing_blank_line_is_flushed_at_eof() {
    assert_eq!(payloads(b"data: one\n\ndata: two").unwrap(), ["one", "two"]);
    assert!(payloads(b"").unwrap().is_empty());
    assert!(payloads(b": only a comment\n\n").unwrap().is_empty());
}

/// Hands out a single byte per `read`: every multi-byte character is split across chunks.
struct OneByte<R>(R);

impl<R: Read> Read for OneByte<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let limit = buf.len().min(1);
        self.0.read(&mut buf[..limit])
    }
}

#[test]
fn multibyte_characters_split_across_chunks_survive() {
    let text = "héllo 世界 🙂";
    let line = format!(
        "data: {}\n\n",
        json!({"choices": [{"delta": {"content": text}}]})
    );
    let source = BufReader::with_capacity(1, OneByte(Cursor::new(line.into_bytes())));
    let mut reader = SseReader::new(source);
    let payload = reader.next_payload().unwrap().unwrap();
    assert_eq!(parse_sse_payload(&payload).delta.as_deref(), Some(text));
}

/// Fails with `ConnectionReset` after the first `good` bytes: a mid-stream disconnect.
struct DropsAfter {
    data: Cursor<Vec<u8>>,
    good: usize,
}

impl Read for DropsAfter {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let position = usize::try_from(self.data.position()).unwrap_or(usize::MAX);
        if position >= self.good {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionReset,
                "reset by peer",
            ));
        }
        let room = (self.good - position).min(buf.len());
        self.data.read(&mut buf[..room])
    }
}

#[test]
fn mid_stream_disconnect_is_a_transient_transport_error_after_the_complete_events() {
    let data = b"data: first\n\ndata: sec".to_vec();
    let mut reader = SseReader::new(BufReader::new(DropsAfter {
        good: data.len(),
        data: Cursor::new(data),
    }));
    assert_eq!(reader.next_payload().unwrap().as_deref(), Some("first"));
    let err = reader.next_payload().unwrap_err();
    assert!(
        matches!(&err, ProviderError::StreamRead(_))
            && err.to_string().contains("stream read failed"),
        "{err:?}"
    );
}

#[test]
fn invalid_utf8_line_is_a_parse_error() {
    let err = payloads(b"data: \xff\xfe\n\n").unwrap_err();
    assert!(matches!(err, ProviderError::Utf8(_)), "{err:?}");
    assert_eq!(err.to_string(), "parse error: invalid UTF-8 in SSE stream");
}

#[test]
fn rejects_oversize_lines_payloads_and_response() {
    let oversize_line = vec![b'a'; MAX_SSE_LINE_BYTES + 1];
    let err = SseReader::new(BufReader::new(Cursor::new(oversize_line)))
        .next_payload()
        .unwrap_err();
    assert!(matches!(err, ProviderError::Parse(m) if m.contains("line exceeds")));

    // Many small data lines of one event add up past the payload cap.
    let line = format!("data: {}\n", "x".repeat(MAX_SSE_LINE_BYTES / 2));
    let stream = line.repeat(MAX_SSE_PAYLOAD_BYTES / (MAX_SSE_LINE_BYTES / 2) + 2);
    let err = payloads(stream.as_bytes()).unwrap_err();
    assert!(matches!(err, ProviderError::Parse(m) if m.contains("payload exceeds")));

    let mut state = StreamState::default();
    let huge = " ".repeat(MAX_SSE_PAYLOAD_BYTES + 1);
    let err = process_sse_payload(&huge, &mut state, &mut |_| {}).unwrap_err();
    assert!(matches!(err, ProviderError::Parse(m) if m.contains("exceeds")));

    state.text = "a".repeat(MAX_RESPONSE_BYTES);
    let delta = r#"{"choices":[{"delta":{"content":"z"}}]}"#;
    let err = process_sse_payload(delta, &mut state, &mut |_| {}).unwrap_err();
    assert!(matches!(err, ProviderError::Parse(m) if m.contains("response exceeds")));
}

#[test]
fn deltas_accumulate_and_usage_and_done_are_reported() {
    let mut state = StreamState::default();
    let mut events = Vec::new();
    let mut emit = |event| events.push(event);
    for payload in [
        r#"{"choices":[{"delta":{"reasoning":"hm"}}]}"#,
        r#"{"choices":[{"delta":{"content":"a"}}]}"#,
        r#"{"choices":[{"delta":{"content":[{"text":"b"},{"text":"c"}]}}]}"#,
        r#"{"usage":{"input_tokens":2,"output_tokens":3,"cost":"0.25"}}"#,
    ] {
        assert!(!process_sse_payload(payload, &mut state, &mut emit).unwrap());
    }
    assert!(process_sse_payload("[DONE]", &mut state, &mut emit).unwrap());
    assert_eq!(state.text, "abc");
    assert!(state.done);
    assert_eq!(events[0], ChatEvent::Thought("hm".into()));
    assert_eq!(
        events.last(),
        Some(&ChatEvent::Usage {
            input_tokens: 2,
            output_tokens: 3,
            cached_input_tokens: 0,
            cost_usd: 0.25
        })
    );
}

/// `cargo test -p lumen-provider --release provider_streaming_bench -- --ignored --nocapture`
#[test]
#[ignore = "benchmark"]
fn provider_streaming_bench() {
    use std::time::Instant;
    let per_iter = |iterations: u32, mut run: Box<dyn FnMut() -> usize>| {
        let started = Instant::now();
        for _ in 0..iterations {
            std::hint::black_box(run());
        }
        started.elapsed().as_secs_f64() * 1e6 / f64::from(iterations)
    };
    let chunk = r#"{"id":"chatcmpl-1","object":"chat.completion.chunk","created":1,"model":"m","choices":[{"index":0,"delta":{"content":"hello world"},"finish_reason":null}]}"#;
    let parse = per_iter(
        20_000,
        Box::new(|| parse_sse_payload(chunk).delta.map_or(0, |d| d.len())),
    );
    println!("sse chunk parse (per delta): {parse:.2} us -> 1000-delta stream {parse:.2} ms");

    let stream = format!("data: {chunk}\n\n").repeat(1000);
    let framed = per_iter(
        50,
        Box::new(|| {
            let mut reader = SseReader::new(BufReader::new(Cursor::new(stream.as_bytes())));
            let mut count = 0;
            while let Ok(Some(payload)) = reader.next_payload() {
                count += payload.len();
            }
            count
        }),
    );
    println!("sse framing 1000 events: {framed:.1} us");

    let history: Vec<ChatMessage> = (0..200)
        .map(|i| ChatMessage {
            role: if i % 2 == 0 {
                Role::User
            } else {
                Role::Assistant
            },
            content: "x".repeat(2048),
            images: Vec::new(),
        })
        .collect();
    let build = per_iter(
        500,
        Box::new(|| messages_json("system prompt", &history).len()),
    );
    let full = per_iter(
        500,
        Box::new(|| {
            let body = json!({"model": "m", "stream": true, "messages": messages_json("system prompt", &history)});
            serde_json::to_vec(&body).map_or(0, |b| b.len())
        }),
    );
    println!("history 200x2KB: messages_json {build:.1} us, +to_vec {full:.1} us per request");
}
