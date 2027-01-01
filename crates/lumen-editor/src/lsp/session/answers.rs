//! What a language server is told when it asks.

use std::path::Path;

use serde_json::{Value, json};

use crate::editor_tools::path_to_uri;

/// Where the YAML server's downloads are sent while remote schemas are off: nothing listens.
const CLOSED_PROXY: &str = "http://127.0.0.1:9";

/// Answers to requests the server makes of us.
pub(in crate::lsp) fn server_request_result(
    method: &str,
    params: Option<&Value>,
    root: &Path,
    offline_yaml: bool,
) -> Option<Value> {
    match method {
        "workspace/configuration" => {
            let items = params
                .and_then(|p| p.get("items"))
                .and_then(Value::as_array);
            let answers = items.into_iter().flatten().map(|item| {
                match item.get("section").and_then(Value::as_str) {
                    // No schema catalog, and `$schema` addresses lead to a closed proxy.
                    Some("yaml") if offline_yaml => json!({"schemaStore": {"enable": false}}),
                    Some("http") if offline_yaml => {
                        json!({"proxy": CLOSED_PROXY, "proxyStrictSSL": true})
                    }
                    _ => Value::Null,
                }
            });
            Some(Value::Array(answers.collect()))
        }
        "client/registerCapability"
        | "client/unregisterCapability"
        | "window/workDoneProgress/create"
        | "window/showMessageRequest"
        | "workspace/semanticTokens/refresh"
        | "workspace/inlayHint/refresh"
        | "workspace/codeLens/refresh"
        | "workspace/diagnostic/refresh" => Some(Value::Null),
        "window/showDocument" => Some(json!({"success": false})),
        "workspace/workspaceFolders" => {
            let name = root
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("workspace");
            Some(json!([{"uri": path_to_uri(root), "name": name}]))
        }
        _ => None,
    }
}
