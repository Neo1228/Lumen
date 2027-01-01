//! JSON-RPC 2.0 over stdio, one message per line (UTF-8, `\n`-terminated, at most 1 MiB).
//!
//! Host to plugin: requests `initialize`, `commands/run`, `ui/action`, `shutdown`; notifications
//! `event`, `hook`, `exit`. Plugin to host: any host API method as a request; the `log`
//! notification for diagnostics.

use serde_json::{Value, json};

/// The code of a line that is not valid JSON.
pub(super) const PARSE_ERROR: i64 = -32700;
pub const MAX_LINE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
    Response {
        id: Value,
        result: Result<Value, RpcError>,
    },
}

/// Parse one line. A malformed message yields the error to send back (when it has an id) or to log.
pub fn parse_line(line: &str) -> Result<Incoming, RpcError> {
    let bad = |message: &str| RpcError {
        code: -32600,
        message: message.to_owned(),
        data: None,
    };
    let value: Value = serde_json::from_str(line).map_err(|err| RpcError {
        code: PARSE_ERROR,
        message: format!("parse error: {err}"),
        data: None,
    })?;
    let Value::Object(mut object) = value else {
        return Err(bad("a message must be a JSON object"));
    };
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(bad("jsonrpc must be \"2.0\""));
    }
    let id = object.remove("id");
    if let Some(id) = &id
        && !(id.is_u64() || id.is_i64() || id.as_str().is_some_and(|text| text.len() <= 64))
    {
        return Err(bad("id must be an integer or a short string"));
    }
    if let Some(method) = object.remove("method") {
        let Value::String(method) = method else {
            return Err(bad("method must be a string"));
        };
        let params = object.remove("params").unwrap_or(Value::Null);
        return Ok(match id {
            Some(id) => Incoming::Request { id, method, params },
            None => Incoming::Notification { method, params },
        });
    }
    let Some(id) = id else {
        return Err(bad("a response needs an id"));
    };
    if let Some(error) = object.remove("error") {
        let code = error.get("code").and_then(Value::as_i64).unwrap_or(-32000);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("error")
            .to_owned();
        return Ok(Incoming::Response {
            id,
            result: Err(RpcError {
                code,
                message,
                data: error.get("data").cloned(),
            }),
        });
    }
    match object.remove("result") {
        Some(result) => Ok(Incoming::Response {
            id,
            result: Ok(result),
        }),
        None => Err(bad("a response needs result or error")),
    }
}

pub fn request(id: u64, method: &str, params: &Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

pub fn notification(method: &str, params: &Value) -> String {
    json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string()
}

pub fn response_ok(id: &Value, result: &Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

pub fn response_err(id: &Value, code: i64, message: &str, data: Option<&Value>) -> String {
    let mut error = json!({"code": code, "message": message});
    if let (Some(data), Some(map)) = (data, error.as_object_mut()) {
        map.insert("data".into(), data.clone());
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_three_shapes() {
        let req = parse_line(r#"{"jsonrpc":"2.0","id":1,"method":"fs.read","params":{"a":1}}"#);
        assert_eq!(
            req,
            Ok(Incoming::Request {
                id: json!(1),
                method: "fs.read".into(),
                params: json!({"a": 1})
            })
        );
        let note = parse_line(r#"{"jsonrpc":"2.0","method":"log","params":{"message":"hi"}}"#);
        assert!(matches!(note, Ok(Incoming::Notification { .. })));
        let ok = parse_line(r#"{"jsonrpc":"2.0","id":"x","result":[1]}"#);
        assert_eq!(
            ok,
            Ok(Incoming::Response {
                id: json!("x"),
                result: Ok(json!([1]))
            })
        );
        let err = parse_line(r#"{"jsonrpc":"2.0","id":2,"error":{"code":-5,"message":"no"}}"#);
        assert!(matches!(
            err,
            Ok(Incoming::Response {
                result: Err(RpcError { code: -5, .. }),
                ..
            })
        ));
    }

    #[test]
    fn rejects_malformed_messages() {
        for bad in [
            "not json",
            "[]",
            r#"{"id":1,"method":"x"}"#,
            r#"{"jsonrpc":"1.0","id":1,"method":"x"}"#,
            r#"{"jsonrpc":"2.0","id":1.5,"method":"x"}"#,
            r#"{"jsonrpc":"2.0","id":{"a":1},"method":"x"}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":5}"#,
            r#"{"jsonrpc":"2.0","id":1}"#,
            r#"{"jsonrpc":"2.0","result":1}"#,
        ] {
            assert!(parse_line(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn encoders_round_trip() {
        assert_eq!(
            parse_line(&request(7, "m", &json!({"k": 1}))),
            Ok(Incoming::Request {
                id: json!(7),
                method: "m".into(),
                params: json!({"k": 1})
            })
        );
        assert!(matches!(
            parse_line(&response_ok(&json!(3), &json!(true))),
            Ok(Incoming::Response { result: Ok(_), .. })
        ));
        let err = parse_line(&response_err(
            &json!(3),
            -32001,
            "denied",
            Some(&json!({"capability": "fs:read"})),
        ));
        assert!(matches!(
            err,
            Ok(Incoming::Response {
                result: Err(RpcError {
                    code: -32001,
                    data: Some(_),
                    ..
                }),
                ..
            })
        ));
        assert!(!notification("event", &json!({})).contains('\n'));
    }
}
