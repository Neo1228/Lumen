//! LSP/DAP base-protocol framing (`Content-Length` headers) with bounded buffers.

use serde_json::Value;

const HEADER_SEPARATOR: &[u8] = b"\r\n\r\n";
const MAX_LSP_HEADER_BYTES: usize = 64 * 1024;
const MAX_LSP_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

/// Encode a JSON value as an LSP message with a `Content-Length` header.
pub(crate) fn encode_lsp_message(value: &Value) -> Vec<u8> {
    let body = match serde_json::to_vec(value) {
        Ok(bytes) => bytes,
        Err(_) => return Vec::new(),
    };
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut out = Vec::with_capacity(header.len() + body.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(&body);
    out
}

/// Parse one complete LSP frame from `buffer`, removing consumed bytes.
///
/// Returns `None` when no complete message is buffered. Malformed headers or
/// payloads are drained so parsing can advance on the next call.
pub(crate) fn decode_lsp_buffer(buffer: &mut Vec<u8>) -> Option<Value> {
    let Some(header_end) = find_bytes(buffer, HEADER_SEPARATOR) else {
        if buffer.len() > MAX_LSP_HEADER_BYTES {
            // A header that never terminates must not grow the reader buffer forever.
            buffer.clear();
        }
        return None;
    };
    let content_length = {
        let header_text = String::from_utf8_lossy(&buffer[..header_end]);
        parse_content_length(&header_text)
    };
    let body_start = header_end + HEADER_SEPARATOR.len();
    let Some(content_length) = content_length else {
        buffer.drain(..body_start);
        return None;
    };
    if content_length > MAX_LSP_MESSAGE_BYTES {
        buffer.drain(..body_start);
        return None;
    }
    let Some(body_end) = body_start.checked_add(content_length) else {
        buffer.drain(..body_start);
        return None;
    };
    if buffer.len() < body_end {
        return None;
    }
    // Parse in place: copying a payload of up to `MAX_LSP_MESSAGE_BYTES` first only doubles its peak.
    let value = serde_json::from_slice::<Value>(&buffer[body_start..body_end]).ok();
    buffer.drain(..body_end);
    value
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn parse_content_length(headers: &str) -> Option<usize> {
    for line in headers.split("\r\n") {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            return value.trim().parse::<usize>().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lsp_encode_decode_roundtrip_and_partial() {
        let first = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"});
        let second = json!({"jsonrpc": "2.0", "method": "initialized"});
        let encoded = encode_lsp_message(&first);
        assert!(encoded.starts_with(b"Content-Length: "));
        let encoded_text = String::from_utf8_lossy(&encoded);
        assert!(encoded_text.contains("Content-Length: "));
        assert!(encoded_text.contains("\"method\":\"initialize\""));

        let mut buffer = encoded;
        let cut = buffer.len().saturating_sub(4);
        let tail = buffer.split_off(cut);
        assert!(decode_lsp_buffer(&mut buffer).is_none());
        assert_eq!(buffer.len(), cut);
        buffer.extend_from_slice(&tail);
        assert_eq!(decode_lsp_buffer(&mut buffer), Some(first.clone()));
        assert!(buffer.is_empty());

        let mut combined = encode_lsp_message(&first);
        combined.extend_from_slice(&encode_lsp_message(&second));
        assert_eq!(decode_lsp_buffer(&mut combined), Some(first));
        assert_eq!(decode_lsp_buffer(&mut combined), Some(second));
        assert!(decode_lsp_buffer(&mut combined).is_none());
    }

    #[test]
    fn lsp_decode_malformed_and_partial_header() {
        let valid = json!({"ok": true});
        let mut buffer = b"Content-Length: nope\r\n\r\n".to_vec();
        buffer.extend_from_slice(&encode_lsp_message(&valid));
        assert!(decode_lsp_buffer(&mut buffer).is_none());
        assert_eq!(decode_lsp_buffer(&mut buffer), Some(valid));
        assert!(buffer.is_empty());

        let mut bad_json = b"Content-Length: 3\r\n\r\nabc".to_vec();
        assert!(decode_lsp_buffer(&mut bad_json).is_none());
        assert!(bad_json.is_empty());

        let mut overflow = b"Content-Length: 99999999999999999999999\r\n\r\n".to_vec();
        assert!(decode_lsp_buffer(&mut overflow).is_none());
        assert!(overflow.is_empty());

        let mut partial_header = b"Content-Length: 2\r\n".to_vec();
        assert!(decode_lsp_buffer(&mut partial_header).is_none());
        assert!(!partial_header.is_empty());
    }

    #[test]
    fn lsp_decode_caps_header_and_message_sizes() {
        let mut unterminated = vec![b'x'; MAX_LSP_HEADER_BYTES + 1];
        assert!(decode_lsp_buffer(&mut unterminated).is_none());
        assert!(unterminated.is_empty());

        let mut huge =
            format!("Content-Length: {}\r\n\r\n", MAX_LSP_MESSAGE_BYTES + 1).into_bytes();
        assert!(decode_lsp_buffer(&mut huge).is_none());
        assert!(huge.is_empty());
    }

    #[test]
    fn content_length_header_name_is_case_insensitive() {
        let mut buffer = b"content-length: 11\r\n\r\n{\"ok\":true}".to_vec();
        assert_eq!(decode_lsp_buffer(&mut buffer), Some(json!({"ok": true})));
        assert!(buffer.is_empty());
    }

    #[test]
    fn extra_headers_and_invalid_utf8_bodies_do_not_wedge_the_stream() {
        let valid = json!({"after": 1});
        let mut buffer =
            b"Content-Length: 2\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n"
                .to_vec();
        buffer.extend_from_slice(&[0xff, 0xfe]);
        buffer.extend_from_slice(&encode_lsp_message(&valid));
        // The garbage frame is consumed without a value, the next one decodes.
        assert!(decode_lsp_buffer(&mut buffer).is_none());
        assert_eq!(decode_lsp_buffer(&mut buffer), Some(valid));
        assert!(buffer.is_empty());
    }

    #[test]
    fn body_split_across_reads_is_reassembled() {
        let message = json!({"method": "x", "params": {"k": "v".repeat(5000)}});
        let bytes = encode_lsp_message(&message);
        let mut buffer = Vec::new();
        let mut decoded = None;
        for chunk in bytes.chunks(7) {
            buffer.extend_from_slice(chunk);
            if let Some(value) = decode_lsp_buffer(&mut buffer) {
                decoded = Some(value);
            }
        }
        assert_eq!(decoded, Some(message));
        assert!(buffer.is_empty());
    }
}
