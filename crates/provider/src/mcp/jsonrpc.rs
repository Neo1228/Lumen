use super::error::McpError;
use crate::config::truncate_bytes;
use crate::native::IMAGE_MARKER;
use serde_json::{Value, json};
use std::env;
use std::io::BufRead;

/// Newest protocol revision this client speaks; offered in `initialize`.
pub(crate) const PROTOCOL_VERSION: &str = "2025-06-18";

/// Revisions a server may answer with. The server picks one (spec: "version negotiation"); anything
/// else is refused rather than guessed at.
pub(super) const SUPPORTED_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

pub(super) const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

pub(super) const MAX_HEADER_BYTES: usize = 16 * 1024;

pub(super) const MAX_TOOL_OUTPUT_BYTES: usize = 32_768;

/// One message on a server's stdout, or a reason a piece of it was set aside.
#[derive(Debug, PartialEq)]
pub(super) enum Incoming {
    Message(Value),
    /// Too large or not valid JSON; the stream is still in sync and later messages are read normally.
    Rejected(String),
}

/// The messages of one unit off the wire. Revision 2025-03-26 lets a server send several in one
/// array (a batch), which a client has to accept.
pub(super) fn unbatch(incoming: Incoming) -> Vec<Incoming> {
    match incoming {
        Incoming::Message(Value::Array(items)) => {
            items.into_iter().map(Incoming::Message).collect()
        }
        other => vec![other],
    }
}

/// A line that is a JSON array of objects; a log line such as `[info] ready` is not one.
fn parse_batch(text: &[u8]) -> Option<Value> {
    let value: Value = serde_json::from_slice(text).ok()?;
    let items = value.as_array()?;
    (!items.is_empty() && items.iter().all(Value::is_object)).then_some(value)
}

/// Stdio transport framing for MCP 2024-11-05 / 2025-06-18: one JSON message per line, no embedded
/// newlines (`serde_json::to_string` never emits one).
pub(super) fn encode_line(payload: &str) -> String {
    format!("{payload}\n")
}

/// Read one line of at most `limit` bytes. `Ok(None)` is EOF; a longer line is drained to its newline
/// and reported as `Err(Oversized)` so the caller can stay in sync.
enum Line {
    Text(Vec<u8>),
    Oversized,
}

fn read_line(reader: &mut impl BufRead, limit: usize) -> Result<Option<Line>, McpError> {
    let mut line = Vec::new();
    let mut oversized = false;
    loop {
        let available = reader
            .fill_buf()
            .map_err(|err| format!("MCP read failed: {err}"))?;
        if available.is_empty() {
            return Ok(match (line.is_empty() && !oversized, oversized) {
                (true, _) => None,
                (false, true) => Some(Line::Oversized),
                (false, false) => Some(Line::Text(line)),
            });
        }
        let (take, done) = match available.iter().position(|byte| *byte == b'\n') {
            Some(position) => (position + 1, true),
            None => (available.len(), false),
        };
        if !oversized {
            if line.len().saturating_add(take) > limit {
                oversized = true;
                line.clear();
            } else {
                line.extend_from_slice(&available[..take]);
            }
        }
        reader.consume(take);
        if done {
            return Ok(Some(if oversized {
                Line::Oversized
            } else {
                Line::Text(line)
            }));
        }
    }
}

fn discard(reader: &mut impl BufRead, mut count: usize) -> Result<(), McpError> {
    while count > 0 {
        let available = reader
            .fill_buf()
            .map_err(|err| format!("MCP read failed: {err}"))?;
        if available.is_empty() {
            return Err(McpError::Message("unexpected EOF in MCP body".to_string()));
        }
        let take = available.len().min(count);
        reader.consume(take);
        count -= take;
    }
    Ok(())
}

fn is_content_length(line: &[u8]) -> bool {
    line.get(..15)
        .is_some_and(|head| head.eq_ignore_ascii_case(b"content-length:"))
}

/// Read the next message from a server. Newline-delimited JSON is the transport; a `Content-Length:`
/// header block (a legacy server) is understood too. Lines that are not JSON objects (a server logging to
/// stdout) are skipped. `Err` means the stream is unusable (I/O error, EOF inside a message).
pub(super) fn read_message(reader: &mut impl BufRead) -> Result<Option<Incoming>, McpError> {
    loop {
        let line = match read_line(reader, MAX_MESSAGE_BYTES)? {
            None => return Ok(None),
            Some(Line::Oversized) => {
                return Ok(Some(Incoming::Rejected(format!(
                    "MCP message exceeds {MAX_MESSAGE_BYTES} bytes"
                ))));
            }
            Some(Line::Text(line)) => line,
        };
        let text = line.trim_ascii();
        if text.is_empty() {
            continue;
        }
        if is_content_length(text) {
            return read_framed(reader, text).map(Some);
        }
        if text.first() == Some(&b'{') {
            return Ok(Some(match serde_json::from_slice(text) {
                Ok(value) => Incoming::Message(value),
                Err(err) => Incoming::Rejected(format!("invalid MCP JSON: {err}")),
            }));
        }
        if text.first() == Some(&b'[')
            && let Some(batch) = parse_batch(text)
        {
            return Ok(Some(Incoming::Message(batch)));
        }
    }
}

/// The header block that started with `first` (a `Content-Length` line), then the body.
fn read_framed(reader: &mut impl BufRead, first: &[u8]) -> Result<Incoming, McpError> {
    let mut header_bytes = first.len();
    let length = String::from_utf8_lossy(first)
        .split_once(':')
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .ok_or_else(|| "invalid Content-Length header".to_string())?;
    loop {
        let remaining = MAX_HEADER_BYTES.saturating_sub(header_bytes);
        let Some(Line::Text(line)) = read_line(reader, remaining)? else {
            return Err(McpError::Message(
                "unexpected EOF or oversized MCP headers".to_string(),
            ));
        };
        header_bytes += line.len();
        if line.trim_ascii().is_empty() {
            break;
        }
    }
    if length > MAX_MESSAGE_BYTES {
        discard(reader, length)?;
        return Ok(Incoming::Rejected(format!(
            "MCP message exceeds {MAX_MESSAGE_BYTES} bytes"
        )));
    }
    let mut body = vec![0u8; length];
    reader
        .read_exact(&mut body)
        .map_err(|err| format!("MCP body read failed: {err}"))?;
    Ok(match serde_json::from_slice(&body) {
        Ok(value) => Incoming::Message(value),
        Err(err) => Incoming::Rejected(format!("invalid MCP JSON: {err}")),
    })
}

/// JSON-RPC request identifier (monotonic per client), kept distinct from u64 counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct RequestId(u64);

impl RequestId {
    pub(super) const fn new(id: u64) -> Self {
        Self(id)
    }

    pub(super) const fn get(self) -> u64 {
        self.0
    }
}

impl From<u64> for RequestId {
    fn from(id: u64) -> Self {
        Self(id)
    }
}

impl std::fmt::Display for RequestId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

pub(super) fn request_message(id: impl Into<RequestId>, method: &str, params: Value) -> Value {
    let id = id.into().get();
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    })
}

pub(super) fn notification_message(method: &str, params: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": method,
        "params": params,
    })
}

/// Reply to a request the server sent us (`ping`, or anything we do not offer).
pub(super) fn reply_to_server_request(message: &Value) -> Option<Value> {
    let id = message.get("id")?.clone();
    let method = message.get("method")?.as_str()?;
    Some(if method == "ping" {
        json!({"jsonrpc": "2.0", "id": id, "result": {}})
    } else {
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {"code": -32601, "message": format!("method not found: {method}")},
        })
    })
}

pub(super) fn initialize_params() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {},
        "clientInfo": {
            "name": "lumen",
            "version": env!("CARGO_PKG_VERSION"),
        }
    })
}

pub(super) fn initialized_notification() -> Value {
    notification_message("notifications/initialized", json!({}))
}

pub(super) fn tools_list_params(cursor: Option<&str>) -> Value {
    match cursor {
        Some(cursor) => json!({"cursor": cursor}),
        None => json!({}),
    }
}

pub(super) fn tools_call_params(name: &str, arguments: &Value) -> Value {
    let arguments = if arguments.is_object() {
        arguments.clone()
    } else {
        json!({})
    };
    json!({"name": name, "arguments": arguments})
}

/// The error object of a JSON-RPC answer, keeping its code.
pub(super) fn rpc_error(error: &Value) -> McpError {
    let text = format_jsonrpc_error(error);
    match error.get("code").and_then(Value::as_i64) {
        Some(code) => McpError::Rpc {
            code,
            text,
            supported: error
                .pointer("/data/supported")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .take(16)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
        },
        None => McpError::Message(text),
    }
}

fn format_jsonrpc_error(error: &Value) -> String {
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("unknown error");
    match error.get("code").and_then(Value::as_i64) {
        Some(code) => format!("MCP error {code}: {message}"),
        None => format!("MCP error: {message}"),
    }
}

pub(super) fn match_response(
    message: &Value,
    id: impl Into<RequestId>,
) -> Option<Result<Value, McpError>> {
    let id = id.into().get();
    if message.get("method").is_some() {
        return None;
    }
    if message.get("id").and_then(Value::as_u64) != Some(id) {
        return None;
    }
    if let Some(error) = message.get("error") {
        return Some(Err(rpc_error(error)));
    }
    match message.get("result") {
        Some(result) => Some(Ok(result.clone())),
        None => Some(Err(McpError::Message(
            "MCP response missing result".to_string(),
        ))),
    }
}

pub(super) fn extract_tool_result(result: &Value) -> Result<String, McpError> {
    if !result.is_object() {
        return Err(McpError::Message(
            "MCP tools/call result is not an object".to_string(),
        ));
    }
    let mut parts: Vec<String> = Vec::new();
    let mut image: Option<(&str, &str)> = None;
    match result.get("content") {
        Some(Value::Array(items)) => {
            for item in items {
                if image.is_none()
                    && let Some(found) = image_content(item)
                {
                    image = Some(found);
                } else if let Some(text) = item.get("text").and_then(Value::as_str) {
                    parts.push(text.to_string());
                } else if let Some(text) = item
                    .get("resource")
                    .and_then(|resource| resource.get("text"))
                    .and_then(Value::as_str)
                {
                    parts.push(text.to_string());
                } else if let Some(kind) = item.get("type").and_then(Value::as_str) {
                    parts.push(format!("[MCP {kind} content omitted]"));
                }
            }
        }
        Some(Value::String(text)) => parts.push(text.clone()),
        _ => {}
    }
    if parts.is_empty()
        && let Some(structured) = result
            .get("structuredContent")
            .filter(|value| !value.is_null())
    {
        // 2025-06-18: a tool may return only structured output.
        parts.push(structured.to_string());
    }
    let mut text = parts.join("\n");
    if text.len() > MAX_TOOL_OUTPUT_BYTES {
        text = truncate_bytes(&text, MAX_TOOL_OUTPUT_BYTES);
    }
    let is_error = result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if is_error {
        if text.is_empty() {
            Err(McpError::Message("MCP tool returned an error".to_string()))
        } else {
            Err(McpError::Message(text))
        }
    } else {
        if let Some((mime, data)) = image {
            // After the text cut, so the base64 is never split.
            text.push_str(&format!("{IMAGE_MARKER}{mime};{data}]"));
        }
        Ok(text)
    }
}

/// An inline picture the model can read: a supported type, valid base64, bounded size.
fn image_content(item: &Value) -> Option<(&str, &str)> {
    let mime = item.get("mimeType").and_then(Value::as_str)?;
    let data = item.get("data").and_then(Value::as_str)?;
    let supported = matches!(
        mime,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp"
    );
    (item.get("type")? == "image"
        && supported
        && !data.is_empty()
        && data.len() <= crate::MAX_IMAGE_BYTES / 3 * 4
        && data
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=')))
    .then_some((mime, data))
}

#[cfg(test)]
mod image_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_first_supported_picture_reaches_the_model() {
        let result = json!({"content": [
            {"type": "text", "text": "chart"},
            {"type": "image", "mimeType": "image/png", "data": "aGVsbG8="},
            {"type": "image", "mimeType": "image/png", "data": "aGVsbG8="},
            {"type": "image", "mimeType": "image/svg+xml", "data": "aGVsbG8="},
        ]});
        let text = extract_tool_result(&result).unwrap_or_default();
        let (shown, image) = crate::native::split_image_result(&text);
        assert_eq!(image, Some(("image/png", "aGVsbG8=")));
        assert_eq!(shown.matches("[MCP image content omitted]").count(), 2);
    }
}
