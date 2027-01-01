//! Debug Adapter Protocol message framing, used by the [`crate::debug`] client.

use serde_json::Value;

/// Encode a JSON value as a DAP message with a `Content-Length` header.
///
/// DAP and LSP share the same base-protocol framing, so this is the LSP encoder.
pub(crate) fn encode_message(value: &Value) -> Vec<u8> {
    crate::editor_tools::encode_lsp_message(value)
}

/// Try to parse one complete DAP message from `buffer`, removing consumed bytes.
/// Returns `None` if no complete message is available or the payload is invalid.
///
/// Shares the bounded LSP frame reader (header and message size caps).
pub(crate) fn try_parse_message(buffer: &mut Vec<u8>) -> Option<Value> {
    crate::editor_tools::decode_lsp_buffer(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn encode_and_parse_partial_and_multiple_messages() {
        let first = json!({"seq": 1, "type": "event", "event": "initialized"});
        let second = json!({"seq": 2, "type": "response", "success": true});
        let mut buffer = encode_message(&first);
        let cut = buffer.len() - 4;
        let tail = buffer.split_off(cut);
        assert!(try_parse_message(&mut buffer).is_none());
        buffer.extend_from_slice(&tail);
        assert_eq!(try_parse_message(&mut buffer), Some(first.clone()));
        assert!(buffer.is_empty());

        let mut combined = encode_message(&first);
        combined.extend_from_slice(&encode_message(&second));
        assert_eq!(try_parse_message(&mut combined), Some(first));
        assert_eq!(try_parse_message(&mut combined), Some(second));
        assert!(try_parse_message(&mut combined).is_none());
    }

    #[test]
    fn invalid_length_is_dropped_without_panic() {
        let mut buffer = b"Content-Length: nope\r\n\r\n".to_vec();
        assert!(try_parse_message(&mut buffer).is_none());
        assert!(buffer.is_empty());

        buffer.extend_from_slice(b"Content-Length: 2\r\n\r\n{}");
        assert_eq!(try_parse_message(&mut buffer), Some(json!({})));
    }
}
