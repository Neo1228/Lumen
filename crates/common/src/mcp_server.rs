//! The 2026-07-28 request shape of the Model Context Protocol, for Lumen's own stdio servers.
//! Such a client sends no handshake: every request names its version and capabilities in `_meta`,
//! and nothing is remembered between requests. Older clients keep using `initialize`.

use serde_json::{Value, json};

/// The revision without a handshake.
pub const MODERN_VERSION: &str = "2026-07-28";
/// How long a client may keep a list before asking again.
const LIST_TTL_MS: u64 = 60 * 60 * 1000;
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";

/// What one method answers; `None` when the server has no such method.
pub(crate) type MethodAnswer = Option<Result<Value, (i64, String)>>;

/// Whether `request` is in the 2026-07-28 shape.
#[must_use]
pub fn is_modern(request: &Value) -> bool {
    request
        .pointer("/params/_meta")
        .is_some_and(|meta| meta.get(VERSION_KEY).is_some())
}

/// The reply to a modern request. `server/discover` is answered here; `call` answers the rest.
/// `legacy` are the revisions the server also speaks after `initialize`.
pub fn answer(
    request: &Value,
    name: &str,
    version: &str,
    legacy: &[&str],
    capabilities: Value,
    call: impl FnOnce(&str, &Value) -> MethodAnswer,
) -> Value {
    let id = request.get("id").cloned().unwrap_or_default();
    let error = |code: i64, message: &str, data: Value| json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message, "data": data}});
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    let params = request.get("params").cloned().unwrap_or_default();
    let meta = params.get("_meta").cloned().unwrap_or_default();
    let supported: Vec<&str> = std::iter::once(MODERN_VERSION)
        .chain(legacy.iter().copied())
        .collect();
    let asked = meta.get(VERSION_KEY).and_then(Value::as_str).unwrap_or("");
    if asked != MODERN_VERSION {
        return error(
            -32022,
            "Unsupported protocol version",
            json!({"supported": supported, "requested": asked}),
        );
    }
    if !meta
        .get("io.modelcontextprotocol/clientCapabilities")
        .is_some_and(Value::is_object)
    {
        return error(-32602, "missing client capabilities", Value::Null);
    }
    let cached = method == "server/discover" || method.ends_with("/list");
    let answered = if method == "server/discover" {
        Some(Ok(
            json!({"supportedVersions": supported, "capabilities": capabilities}),
        ))
    } else {
        call(method, &params)
    };
    match answered {
        None => error(-32601, &format!("method not found: {method}"), Value::Null),
        Some(Err((code, message))) => error(code, &message, Value::Null),
        Some(Ok(mut result)) => {
            if cached {
                result["ttlMs"] = json!(LIST_TTL_MS);
                result["cacheScope"] = json!("private");
            }
            result["resultType"] = json!("complete");
            result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": {
                "name": name,
                "version": version,
            }});
            json!({"jsonrpc": "2.0", "id": id, "result": result})
        }
    }
}
