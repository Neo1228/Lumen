//! SSE framing and chunk parsing, including the edge cases of a real network stream.

use std::io::{self, BufReader, Cursor, Read};

use serde_json::json;

use crate::openai::{MAX_RESPONSE_BYTES, StreamState, process_sse_payload};
use crate::sse::{
    MAX_SSE_LINE_BYTES, MAX_SSE_PAYLOAD_BYTES, SseChunk, SseReader, parse_sse_payload,
};
use crate::types::ProviderError;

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
