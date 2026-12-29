//! Server-sent-events framing and OpenAI chunk parsing.

use std::io::BufRead;

use serde_json::Value;

use crate::chunk::Chunk;
use crate::types::ProviderError;
use crate::wire::{
    UsageNumbers, content_text, error_text_from_value, reasoning_text, usage_numbers,
};

pub(crate) const MAX_SSE_LINE_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_SSE_PAYLOAD_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SseChunk {
    pub(crate) thought: Option<String>,
    pub(crate) delta: Option<String>,
    pub(crate) usage: Option<UsageNumbers>,
    pub(crate) done: bool,
    pub(crate) error: Option<StreamFault>,
}

/// An `error` object found inside the stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StreamFault {
    pub(crate) message: String,
    /// HTTP-style code the server put in the object (`code` or `status`, number or digit string).
    pub(crate) status: Option<u16>,
}

impl StreamFault {
    fn new(message: impl Into<String>, status: Option<u16>) -> Self {
        Self {
            message: message.into(),
            status,
        }
    }
}

impl From<StreamFault> for ProviderError {
    fn from(fault: StreamFault) -> Self {
        Self::Stream {
            message: fault.message,
            status: fault.status,
        }
    }
}

fn fault_status(error: &Value) -> Option<u16> {
    let code = error.get("code").or_else(|| error.get("status"))?;
    let status = match code {
        Value::Number(n) => n.as_u64()?,
        Value::String(s) => s.trim().parse::<u64>().ok()?,
        _ => return None,
    };
    u16::try_from(status)
        .ok()
        .filter(|s| (100..600).contains(s))
}

/// Parse an SSE `data:` payload directly, without a `data:` prefix.
pub(crate) fn parse_sse_payload(payload: &str) -> SseChunk {
    let mut chunk = SseChunk::default();
    let data = payload.trim();
    if data.is_empty() {
        return chunk;
    }
    if data == "[DONE]" {
        chunk.done = true;
        return chunk;
    }
    match serde_json::from_str::<Chunk<'_>>(data) {
        Ok(typed) => typed_chunk(typed, chunk),
        // A shape the typed reader does not model, or invalid JSON: the `Value` reader decides.
        Err(_) => value_chunk(data, chunk),
    }
}

/// Fold a typed chunk into `chunk` (same rules as [`value_chunk`]).
fn typed_chunk(typed: Chunk<'_>, mut chunk: SseChunk) -> SseChunk {
    if let Some(error) = typed.error {
        chunk.error = Some(StreamFault::new(
            error_text_from_value(&error),
            fault_status(&error),
        ));
        return chunk;
    }
    chunk.usage = typed.usage.as_ref().and_then(usage_details);
    if let Some(choice) = typed.choices.into_iter().next() {
        if let Some(delta) = choice.delta {
            chunk.thought = delta.reasoning().map(str::to_string);
            chunk.delta = non_empty(delta.content.into_string());
        } else if let Some(message) = choice.message {
            chunk.delta = non_empty(message.content.into_string());
        }
    }
    chunk
}

fn usage_details(usage: &Value) -> Option<UsageNumbers> {
    let numbers = usage_numbers(usage);
    numbers.reported().then_some(numbers)
}

/// Reference reader on `serde_json::Value`: the fallback for payload shapes the typed reader
/// rejects, and the oracle the typed reader is tested against.
pub(crate) fn value_chunk(data: &str, mut chunk: SseChunk) -> SseChunk {
    let Ok(value) = serde_json::from_str::<Value>(data) else {
        chunk.error = Some(StreamFault::new("invalid JSON in SSE stream", None));
        return chunk;
    };
    if let Some(error) = value.get("error")
        && !error.is_null()
    {
        chunk.error = Some(StreamFault::new(
            error_text_from_value(error),
            fault_status(error),
        ));
        return chunk;
    }
    if let Some(usage) = value.get("usage").filter(|u| !u.is_null()) {
        chunk.usage = usage_details(usage);
    }
    let choice = value.pointer("/choices/0");
    if let Some(delta) = choice.and_then(|choice| choice.get("delta")) {
        chunk.thought = reasoning_text(delta).map(str::to_string);
        chunk.delta = non_empty(content_text(delta.get("content")));
    } else if let Some(message) = choice.and_then(|choice| choice.get("message")) {
        chunk.delta = non_empty(content_text(message.get("content")));
    }
    chunk
}

fn non_empty(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

/// Assembles `data:` lines into whole event payloads (an event ends at a blank line or EOF).
pub(crate) struct SseReader<R> {
    reader: R,
    line: Vec<u8>,
    data: String,
    /// Most bytes of one line, and of one event's payload.
    limit: usize,
}

impl<R: BufRead> SseReader<R> {
    pub(crate) fn new(reader: R) -> Self {
        Self::with_line_limit(reader, MAX_SSE_LINE_BYTES)
    }

    /// A reader for a protocol whose events carry a whole answer on one line.
    pub(crate) fn with_line_limit(reader: R, limit: usize) -> Self {
        Self {
            reader,
            line: Vec::new(),
            data: String::new(),
            limit,
        }
    }

    /// The next event payload, or `None` at end of stream. Comments, `event:` and `id:` lines
    /// are skipped; multi-line `data:` is joined with `\n`; both LF and CRLF endings work.
    /// The payload borrows the reader's buffer, which one stream reuses for all its events.
    pub(crate) fn next_payload(&mut self) -> Result<Option<&str>, ProviderError> {
        self.data.clear();
        loop {
            if read_sse_line(&mut self.reader, &mut self.line, self.limit)? == 0 {
                break;
            }
            let raw = std::str::from_utf8(&self.line).map_err(ProviderError::Utf8)?;
            let line = raw.trim_end_matches(['\r', '\n']);
            if line.trim().is_empty() {
                if !self.data.trim().is_empty() {
                    break;
                }
                self.data.clear();
            } else if let Some(rest) = line.strip_prefix("data:") {
                append_payload_line(&mut self.data, rest.trim_start(), self.limit)?;
            }
        }
        Ok((!self.data.trim().is_empty()).then_some(self.data.as_str()))
    }
}

fn append_payload_line(
    data_buf: &mut String,
    rest: &str,
    limit: usize,
) -> Result<(), ProviderError> {
    let extra_newline = usize::from(!data_buf.is_empty());
    let new_len = data_buf
        .len()
        .saturating_add(extra_newline)
        .saturating_add(rest.len());
    if new_len > limit {
        return Err(ProviderError::Parse(format!(
            "SSE payload exceeds {limit} bytes"
        )));
    }
    if !data_buf.is_empty() {
        data_buf.push('\n');
    }
    data_buf.push_str(rest);
    Ok(())
}

fn read_sse_line<R: BufRead>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    limit: usize,
) -> Result<usize, ProviderError> {
    buf.clear();
    loop {
        let available = reader.fill_buf().map_err(ProviderError::StreamRead)?;
        if available.is_empty() {
            return Ok(buf.len());
        }
        if let Some(newline) = available.iter().position(|byte| *byte == b'\n') {
            let take = newline + 1;
            if buf.len().saturating_add(take) > limit {
                return Err(ProviderError::Parse(format!(
                    "SSE line exceeds {limit} bytes"
                )));
            }
            buf.extend_from_slice(&available[..take]);
            reader.consume(take);
            return Ok(buf.len());
        }
        let available_len = available.len();
        if buf.len().saturating_add(available_len) > limit {
            return Err(ProviderError::Parse(format!(
                "SSE line exceeds {limit} bytes"
            )));
        }
        buf.extend_from_slice(available);
        reader.consume(available_len);
    }
}
