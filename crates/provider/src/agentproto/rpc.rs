//! JSON-RPC 2.0 message classification and builders (ACP and `codex app-server`).
//!
//! Codex omits the `jsonrpc` member on the wire, so classification never requires it.

use serde_json::{Value, json};

/// A JSON-RPC error object.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RpcError {
    pub code: i64,
    pub message: String,
}

/// One decoded incoming message.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Rpc {
    Response {
        id: Value,
        result: Result<Value, RpcError>,
    },
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
}

/// Decode one line; `None` for blank lines, non-JSON noise and non-object values.
pub(crate) fn parse(line: &str) -> Option<Rpc> {
    let trimmed = line.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let value: Value = serde_json::from_str(trimmed).ok()?;
    let object = value.as_object()?;
    let method = object.get("method").and_then(Value::as_str);
    let id = object.get("id").filter(|id| !id.is_null()).cloned();
    match (method, id) {
        (Some(method), Some(id)) => Some(Rpc::Request {
            id,
            method: method.to_string(),
            params: object.get("params").cloned().unwrap_or(Value::Null),
        }),
        (Some(method), None) => Some(Rpc::Notification {
            method: method.to_string(),
            params: object.get("params").cloned().unwrap_or(Value::Null),
        }),
        (None, Some(id)) => {
            let result = match object.get("error") {
                Some(error) if !error.is_null() => Err(RpcError {
                    code: error.get("code").and_then(Value::as_i64).unwrap_or(-32603),
                    message: error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown error")
                        .to_string(),
                }),
                _ => Ok(object.get("result").cloned().unwrap_or(Value::Null)),
            };
            Some(Rpc::Response { id, result })
        }
        (None, None) => None,
    }
}

/// Builders. `versioned` adds `"jsonrpc": "2.0"` (ACP); Codex leaves it out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Builder {
    pub versioned: bool,
}

impl Builder {
    fn wrap(self, mut value: Value) -> Value {
        if self.versioned
            && let Some(object) = value.as_object_mut()
        {
            object.insert("jsonrpc".to_string(), json!("2.0"));
        }
        value
    }

    pub(crate) fn request(self, id: u64, method: &str, params: Value) -> Value {
        self.wrap(json!({"id": id, "method": method, "params": params}))
    }

    pub(crate) fn notification(self, method: &str, params: Value) -> Value {
        self.wrap(json!({"method": method, "params": params}))
    }

    pub(crate) fn result(self, id: &Value, result: Value) -> Value {
        self.wrap(json!({"id": id, "result": result}))
    }

    pub(crate) fn error(self, id: &Value, code: i64, message: &str) -> Value {
        self.wrap(json!({"id": id, "error": {"code": code, "message": message}}))
    }
}

pub(crate) const METHOD_NOT_FOUND: i64 = -32601;
pub(crate) const INVALID_PARAMS: i64 = -32602;
pub(crate) const INTERNAL_ERROR: i64 = -32603;
/// ACP: the agent needs authentication before it can create a session.
pub(crate) const AUTH_REQUIRED: i64 = -32000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_requests_notifications_and_responses() {
        assert!(matches!(
            parse(r#"{"jsonrpc":"2.0","id":5,"method":"session/request_permission","params":{}}"#),
            Some(Rpc::Request { .. })
        ));
        assert!(matches!(
            parse(r#"{"method":"session/update","params":{"a":1}}"#),
            Some(Rpc::Notification { .. })
        ));
        assert_eq!(
            parse(r#"{"id":1,"result":{"x":2}}"#),
            Some(Rpc::Response {
                id: json!(1),
                result: Ok(json!({"x": 2}))
            })
        );
        let Some(Rpc::Response { result: Err(err), .. }) =
            parse(r#"{"id":"a","error":{"code":-32000,"message":"auth"}}"#)
        else {
            panic!("error response expected");
        };
        assert_eq!((err.code, err.message.as_str()), (AUTH_REQUIRED, "auth"));
    }

    #[test]
    fn ignores_noise() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("starting server..."), None);
        assert_eq!(parse("[1,2]"), None);
        assert_eq!(parse(r#"{"foo":1}"#), None);
    }

    #[test]
    fn builder_versioning() {
        let acp = Builder { versioned: true }.request(3, "initialize", json!({}));
        assert_eq!(acp["jsonrpc"], "2.0");
        let codex = Builder { versioned: false }.notification("initialized", json!({}));
        assert!(codex.get("jsonrpc").is_none());
    }
}
