//! Lightweight Debug Adapter Protocol (DAP) framing and requests.

use serde_json::{Value, json};

/// Encode a JSON value as a DAP message with a `Content-Length` header.
///
/// DAP and LSP share the same base-protocol framing, so this is the LSP encoder.
pub fn encode_message(value: &Value) -> Vec<u8> {
    crate::editor_tools::encode_lsp_message(value)
}

/// Try to parse one complete DAP message from `buffer`, removing consumed bytes.
/// Returns `None` if no complete message is available or the payload is invalid.
///
/// Shares the bounded LSP frame reader (header and message size caps).
pub fn try_parse_message(buffer: &mut Vec<u8>) -> Option<Value> {
    crate::editor_tools::decode_lsp_buffer(buffer)
}

/// Tracks request sequence numbers for a DAP session.
#[derive(Debug, Clone, Default)]
pub struct DapSession {
    seq: u64,
}

impl DapSession {
    pub fn new() -> Self {
        Self::default()
    }

    fn next_request(&mut self, command: &str, arguments: Value) -> Value {
        self.seq += 1;
        // `json!` serializes an interpolated variable by reference (a deep copy); assign it instead.
        let mut request = json!({
            "seq": self.seq,
            "type": "request",
            "command": command,
        });
        request["arguments"] = arguments;
        request
    }

    pub fn initialize_request(&mut self) -> Value {
        self.next_request(
            "initialize",
            json!({
                "clientID": "lumen",
                "adapterID": "lumen",
                "linesStartAt1": true,
                "columnsStartAt1": true,
            }),
        )
    }

    pub fn launch_request(&mut self, program: &str, args: &[String]) -> Value {
        self.next_request(
            "launch",
            json!({
                "program": program,
                "args": args,
            }),
        )
    }

    pub fn configuration_done_request(&mut self) -> Value {
        self.next_request("configurationDone", json!({}))
    }

    /// End the session and stop the program this client launched.
    pub fn disconnect_request(&mut self) -> Value {
        self.next_request("disconnect", json!({ "terminateDebuggee": true }))
    }

    /// Map an incoming DAP message to an event, if it is an event message.
    pub fn handle_event(&mut self, value: &Value) -> Option<DapEvent> {
        event_from_message(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DapEvent {
    Initialized,
    Configured,
    Stopped { reason: String },
    Terminated,
    Output(String),
    Other(String),
}

/// Map a DAP `event` message into a typed `DapEvent`.
fn event_from_message(value: &Value) -> Option<DapEvent> {
    if value.get("type").and_then(Value::as_str) != Some("event") {
        return None;
    }
    let event = value.get("event").and_then(Value::as_str)?;
    let event = match event {
        "initialized" => DapEvent::Initialized,
        "configured" | "configurationDone" => DapEvent::Configured,
        "stopped" => DapEvent::Stopped {
            reason: value
                .get("body")
                .and_then(|body| body.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        },
        "terminated" => DapEvent::Terminated,
        "output" => DapEvent::Output(
            value
                .get("body")
                .and_then(|body| body.get("output"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        other => DapEvent::Other(other.to_string()),
    };
    Some(event)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn requests_increment_seq_and_include_arguments() {
        let mut session = DapSession::new();
        let init = session.initialize_request();
        assert_eq!(init["seq"], 1);
        assert_eq!(init["type"], "request");
        assert_eq!(init["command"], "initialize");
        assert!(init["arguments"].is_object());

        let args = vec!["--flag".to_string()];
        let launch = session.launch_request("/tmp/program", &args);
        assert_eq!(launch["seq"], 2);
        assert_eq!(launch["command"], "launch");
        assert_eq!(launch["arguments"]["program"], "/tmp/program");
        assert_eq!(launch["arguments"]["args"], json!(["--flag"]));

        let done = session.configuration_done_request();
        assert_eq!(done["seq"], 3);
        assert_eq!(done["command"], "configurationDone");

        let disconnect = session.disconnect_request();
        assert_eq!(disconnect["seq"], 4);
        assert_eq!(disconnect["command"], "disconnect");
        assert_eq!(disconnect["arguments"]["terminateDebuggee"], true);
    }

    #[test]
    fn maps_events() {
        let init = json!({"type": "event", "event": "initialized"});
        assert_eq!(event_from_message(&init), Some(DapEvent::Initialized));

        let configured = json!({"type": "event", "event": "configured"});
        assert_eq!(event_from_message(&configured), Some(DapEvent::Configured));

        let stopped = json!({
            "type": "event",
            "event": "stopped",
            "body": {"reason": "breakpoint"},
        });
        assert_eq!(
            event_from_message(&stopped),
            Some(DapEvent::Stopped {
                reason: "breakpoint".to_string(),
            })
        );

        let terminated = json!({"type": "event", "event": "terminated"});
        assert_eq!(event_from_message(&terminated), Some(DapEvent::Terminated));

        let output = json!({
            "type": "event",
            "event": "output",
            "body": {"output": "hi\n"},
        });
        assert_eq!(
            event_from_message(&output),
            Some(DapEvent::Output("hi\n".to_string()))
        );

        let custom = json!({"type": "event", "event": "custom"});
        assert_eq!(
            event_from_message(&custom),
            Some(DapEvent::Other("custom".to_string()))
        );

        let response = json!({"type": "response"});
        assert_eq!(event_from_message(&response), None);

        let mut session = DapSession::new();
        assert_eq!(
            session.handle_event(&terminated),
            Some(DapEvent::Terminated)
        );
    }
}
