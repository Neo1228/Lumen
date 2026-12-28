//! Lumen's browser and computer tools as an MCP stdio server (`lumen mcp tools`), so an external
//! agent CLI has the same tools as the built-in assistant.
//!
//! Every call goes through [`agent_tools::execute_at`], which enforces the browser-use and
//! computer-use switches, the kill switch and the workspace origin allow-list. Asking before a
//! call is the job of the agent CLI's own permission prompt.

use std::io::{BufRead, Write};
use std::path::Path;

use lumen_common::mcp_server;
use lumen_computer::ToolSettings;
use serde_json::{Value, json};

use super::agent_tools;
use super::fs_tools::ToolOutcome;

/// Protocol revision answered when the client proposes none.
const PROTOCOL_VERSION: &str = "2025-06-18";

/// A model must not widen its own origin allow-list from outside Lumen's approval prompt.
const HIDDEN_TOOL: &str = "browser_allow_origin";

/// Serve MCP over `input`/`output` until the input closes. `root` is the workspace whose
/// browser the tools drive; `data_dir` is Lumen's data folder.
///
/// # Errors
/// Fails when writing an answer fails.
pub fn serve_agent_tools(
    root: &Path,
    data_dir: &Path,
    input: impl BufRead,
    output: &mut impl Write,
) -> std::io::Result<()> {
    for line in input.lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        // Notifications carry no id and get no answer.
        let Some(id) = message.get("id").filter(|id| !id.is_null()) else {
            continue;
        };
        let params = message.get("params").cloned().unwrap_or_default();
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        if mcp_server::is_modern(&message) {
            let reply = mcp_server::answer(
                &message,
                "lumen-tools",
                env!("CARGO_PKG_VERSION"),
                &[PROTOCOL_VERSION],
                json!({"tools": {}}),
                |method, params| match method {
                    "tools/list" => Some(Ok(json!({"tools": tool_list(data_dir)}))),
                    "tools/call" => Some(Ok(call(root, data_dir, params))),
                    _ => None,
                },
            );
            writeln!(output, "{reply}")?;
            output.flush()?;
            continue;
        }
        let result = match method {
            "initialize" => Some(json!({
                "protocolVersion": params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or(PROTOCOL_VERSION),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "lumen-tools", "version": env!("CARGO_PKG_VERSION")},
            })),
            "ping" => Some(json!({})),
            "tools/list" => Some(json!({"tools": tool_list(data_dir)})),
            "tools/call" => Some(call(root, data_dir, &params)),
            _ => None,
        };
        let reply = match result {
            Some(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            None => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32601, "message": format!("unknown method '{method}'")},
            }),
        };
        writeln!(output, "{reply}")?;
        output.flush()?;
    }
    Ok(())
}

/// The native definitions the user's switches allow, in MCP shape.
fn tool_list(data_dir: &Path) -> Vec<Value> {
    let settings = ToolSettings::load(data_dir);
    agent_tools::definitions()
        .iter()
        .filter_map(|definition| {
            let function = definition.get("function")?;
            let name = function.get("name")?.as_str()?;
            let enabled = (name.starts_with("browser_") && settings.browser_use)
                || (name.starts_with("computer_") && settings.computer_use);
            (enabled && name != HIDDEN_TOOL).then(|| {
                json!({
                    "name": name,
                    "description": function.get("description"),
                    "inputSchema": function.get("parameters"),
                })
            })
        })
        .collect()
}

fn call(root: &Path, data_dir: &Path, params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let outcome = if name == HIDDEN_TOOL {
        ToolOutcome::Error(format!("unknown agent tool: {name}"))
    } else {
        agent_tools::execute_at(root, data_dir, name, &args)
    };
    let (text, failed) = match outcome {
        ToolOutcome::Done(text) => (text, false),
        ToolOutcome::Denied(text) | ToolOutcome::Error(text) => (text, true),
    };
    let (text, image) = agent_tools::split_image_result(&text);
    let mut content = vec![json!({"type": "text", "text": text})];
    if let Some((mime, data)) = image {
        content.push(json!({"type": "image", "mimeType": mime, "data": data}));
    }
    json!({"content": content, "isError": failed})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_enabled_tools_and_reports_a_disabled_one_as_an_error() {
        let dir = std::env::temp_dir().join(format!("lumen-tool-server-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        // Defaults: browser use on, computer use off.
        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"computer_screenshot\"}}\n",
        );
        let mut output = Vec::new();
        serve_agent_tools(&dir, &dir, input.as_bytes(), &mut output).expect("serve");
        let _ = std::fs::remove_dir_all(&dir);
        let replies: Vec<Value> = String::from_utf8(output)
            .expect("utf8")
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        let names: Vec<&str> = replies[0]["result"]["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        assert!(names.contains(&"browser_snapshot"), "{names:?}");
        assert!(!names.contains(&HIDDEN_TOOL));
        assert!(!names.iter().any(|name| name.starts_with("computer_")));
        assert_eq!(replies[1]["result"]["isError"], true);
    }

    #[test]
    fn a_client_without_a_handshake_discovers_and_lists() {
        let dir = std::env::temp_dir().join(format!("lumen-tool-modern-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let meta = json!({
            "io.modelcontextprotocol/protocolVersion": mcp_server::MODERN_VERSION,
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let input = format!(
            "{}\n{}\n",
            json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": {"_meta": meta}}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {"_meta": meta}}),
        );
        let mut output = Vec::new();
        serve_agent_tools(&dir, &dir, input.as_bytes(), &mut output).expect("serve");
        let _ = std::fs::remove_dir_all(&dir);
        let replies: Vec<Value> = String::from_utf8(output)
            .expect("utf8")
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        assert_eq!(replies[0]["result"]["supportedVersions"][0], "2026-07-28");
        assert_eq!(replies[1]["result"]["resultType"], "complete");
        assert!(replies[1]["result"]["ttlMs"].as_u64().is_some());
        assert!(
            !replies[1]["result"]["tools"]
                .as_array()
                .expect("tools")
                .is_empty()
        );
    }
}
