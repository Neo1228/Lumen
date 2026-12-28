//! MCP server mode: `lumen mcp serve` speaks the Model Context Protocol over stdio (newline-
//! delimited JSON-RPC 2.0) so external agents can drive Lumen. Tools forward to the running
//! app's IPC endpoint through a [`Backend`]; the operator chooses which capabilities are exposed.
//!
//! Security model: see `docs/guide/mcp-server.md`. In short, the default exposes read-only tools,
//! every tool needs a capability the operator listed in `--caps` AND the underlying token holds,
//! tool arguments are schema-checked before they leave the process, and the server never reads
//! or writes anything itself: all state changes go through the app and its own approval policy.

pub mod tools;

use std::io::{BufRead, Write};

use lumen_common::mcp_server;
use serde_json::{Value, json};

use crate::error::PlatformError;
use crate::ipc::Cap;
use tools::Tool;

/// Protocol revisions this server speaks, newest first.
pub const SUPPORTED_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// Longest input line accepted (matches the reference stdio transport's 64 MiB bound).
pub const MAX_LINE: usize = 64 * 1024 * 1024;

/// Where tool calls go.
pub trait Backend {
    /// Capabilities the backend's token holds.
    fn caps(&mut self) -> Vec<Cap>;
    /// Call one IPC method.
    fn call(&mut self, method: &str, params: Value) -> Result<Value, PlatformError>;
}

/// The IPC client as a backend.
impl Backend for crate::ipc::Client {
    fn caps(&mut self) -> Vec<Cap> {
        self.call("hello", json!({}))
            .ok()
            .and_then(|hello| serde_json::from_value(hello["token"]["caps"].clone()).ok())
            .unwrap_or_default()
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, PlatformError> {
        crate::ipc::Client::call(self, method, params)
    }
}

/// The MCP server state.
pub struct Server<B: Backend> {
    backend: B,
    /// Capabilities the operator allows (the intersection with the token is what is exposed).
    allowed: Vec<Cap>,
    initialized: bool,
    version: String,
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn result(id: &Value, value: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": value})
}

impl<B: Backend> Server<B> {
    /// A server exposing tools whose capability is in `allowed`.
    pub fn new(backend: B, allowed: Vec<Cap>, app_version: &str) -> Self {
        Self {
            backend,
            allowed,
            initialized: false,
            version: app_version.to_owned(),
        }
    }

    fn exposed(&mut self) -> Vec<&'static Tool> {
        let held = self.backend.caps();
        tools::TOOLS
            .iter()
            .filter(|tool| self.allowed.contains(&tool.cap) && held.contains(&tool.cap))
            .collect()
    }

    /// Handle one JSON-RPC message; `None` for notifications and responses.
    pub fn handle(&mut self, message: &Value) -> Option<Value> {
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str);
        let Some(method) = method else {
            // A response or junk: servers send no requests, so there is nothing to match.
            return id
                .filter(|_| message.get("result").is_none() && message.get("error").is_none())
                .map(|id| error(&id, -32600, "invalid request"));
        };
        let Some(id) = id else {
            if method == "notifications/initialized" {
                self.initialized = true;
            }
            // notifications/cancelled, progress and other notifications are accepted and ignored:
            // tool calls are synchronous per request, so a cancelled id is simply dropped.
            return None;
        };
        if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Some(error(&id, -32600, "jsonrpc must be \"2.0\""));
        }
        if mcp_server::is_modern(message) {
            return Some(self.handle_modern(message));
        }
        Some(match method {
            "initialize" => self.initialize(&id, message.get("params").unwrap_or(&Value::Null)),
            "ping" => result(&id, json!({})),
            "tools/list" if self.initialized => {
                let list: Vec<Value> = self.exposed().into_iter().map(descriptor).collect();
                result(&id, json!({ "tools": list }))
            }
            "tools/call" if self.initialized => {
                self.call_tool(&id, message.get("params").unwrap_or(&Value::Null))
            }
            "resources/list" if self.initialized => result(&id, json!({ "resources": [] })),
            "resources/templates/list" if self.initialized => {
                result(&id, json!({ "resourceTemplates": [] }))
            }
            "resources/read" if self.initialized => error(&id, -32602, "unknown resource"),
            "resources/subscribe" | "resources/unsubscribe" if self.initialized => {
                error(&id, -32602, "resource subscriptions are not supported")
            }
            "prompts/list" if self.initialized => result(&id, json!({ "prompts": [] })),
            "prompts/get" if self.initialized => error(&id, -32602, "unknown prompt"),
            "tools/list"
            | "tools/call"
            | "resources/list"
            | "resources/templates/list"
            | "resources/read"
            | "resources/subscribe"
            | "resources/unsubscribe"
            | "prompts/list"
            | "prompts/get" => error(&id, -32002, "server not initialized"),
            _ => error(&id, -32601, &format!("method not found: {method}")),
        })
    }

    /// One request of a 2026-07-28 client: no handshake, the same tools and gates.
    fn handle_modern(&mut self, message: &Value) -> Value {
        let version = self.version.clone();
        mcp_server::answer(
            message,
            "lumen",
            &version,
            &SUPPORTED_VERSIONS,
            json!({"tools": {}, "resources": {}, "prompts": {}}),
            |method, params| match method {
                "tools/list" => {
                    let list: Vec<Value> = self.exposed().into_iter().map(descriptor).collect();
                    Some(Ok(json!({ "tools": list })))
                }
                "tools/call" => {
                    let reply = self.call_tool(&Value::Null, params);
                    Some(match reply.get("error") {
                        Some(error) => Err((
                            error["code"].as_i64().unwrap_or(-32603),
                            error["message"].as_str().unwrap_or_default().to_owned(),
                        )),
                        None => Ok(reply["result"].clone()),
                    })
                }
                "resources/list" => Some(Ok(json!({ "resources": [] }))),
                "resources/templates/list" => Some(Ok(json!({ "resourceTemplates": [] }))),
                "resources/read" => Some(Err((-32602, "unknown resource".to_owned()))),
                "prompts/list" => Some(Ok(json!({ "prompts": [] }))),
                "prompts/get" => Some(Err((-32602, "unknown prompt".to_owned()))),
                _ => None,
            },
        )
    }

    fn initialize(&mut self, id: &Value, params: &Value) -> Value {
        let asked = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or("");
        let version = SUPPORTED_VERSIONS
            .iter()
            .find(|candidate| **candidate == asked)
            .unwrap_or(&SUPPORTED_VERSIONS[0]);
        result(
            id,
            json!({
                "protocolVersion": version,
                "capabilities": {
                    "tools": {"listChanged": false},
                    "resources": {"subscribe": false, "listChanged": false},
                    "prompts": {"listChanged": false}
                },
                "serverInfo": {"name": "lumen", "title": "Lumen", "version": self.version},
                "instructions": "Drives a running Lumen desktop app. Tools are limited to the capabilities the operator granted; destructive actions still go through Lumen's approval policy."
            }),
        )
    }

    fn call_tool(&mut self, id: &Value, params: &Value) -> Value {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return error(id, -32602, "tools/call needs a tool name");
        };
        let Some(tool) = self.exposed().into_iter().find(|tool| tool.name == name) else {
            return error(id, -32602, &format!("unknown or unavailable tool {name:?}"));
        };
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        if let Err(message) = tools::validate(&(tool.schema)(), &args) {
            return result(id, tool_text(&message, true));
        }
        match self.backend.call(tool.method, args) {
            Ok(value) => {
                let text = serde_json::to_string_pretty(&value).unwrap_or_default();
                let mut out = tool_text(&text, false);
                out["structuredContent"] = value;
                result(id, out)
            }
            Err(err) => result(id, tool_text(&err.to_string(), true)),
        }
    }

    /// Serve until `input` ends. One JSON message per line in, one per line out.
    ///
    /// A reader thread keeps draining stdin while a tool call runs and records
    /// `notifications/cancelled` request ids. A cancelled call that has not started never reaches
    /// the backend; one cancelled while running replies JSON-RPC `-32600` `Request cancelled`
    /// (the reference SDK's cancellation result) instead of its result.
    pub fn serve<R: BufRead + Send, W: Write>(
        &mut self,
        input: R,
        mut output: W,
    ) -> std::io::Result<()> {
        use std::collections::HashSet;
        use std::sync::mpsc;
        use std::sync::{Arc, Mutex};

        enum Event {
            Line(String),
            TooLarge,
        }

        let cancelled: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
        let reader_cancelled = Arc::clone(&cancelled);
        let (line_tx, line_rx) = mpsc::channel::<Event>();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let mut input = input;
                let mut line = String::new();
                loop {
                    line.clear();
                    let read = {
                        use std::io::Read as _;
                        (&mut input).take(MAX_LINE as u64 + 1).read_line(&mut line)
                    };
                    let read = match read {
                        Ok(read) => read,
                        Err(_) => return,
                    };
                    if read == 0 {
                        return;
                    }
                    if line.len() > MAX_LINE {
                        if line_tx.send(Event::TooLarge).is_err() {
                            return;
                        }
                        // Drop the rest of an oversized line.
                        let mut rest = String::new();
                        while !line.ends_with('\n') {
                            rest.clear();
                            let more = {
                                use std::io::Read as _;
                                (&mut input).take(MAX_LINE as u64 + 1).read_line(&mut rest)
                            };
                            if !matches!(more, Ok(n) if n > 0) {
                                return;
                            }
                            line = std::mem::take(&mut rest);
                        }
                        continue;
                    }
                    if let Ok(message) = serde_json::from_str::<Value>(line.trim())
                        && message.get("method").and_then(Value::as_str)
                            == Some("notifications/cancelled")
                        && let Some(request_id) = message
                            .get("params")
                            .and_then(|params| params.get("requestId"))
                    {
                        let key = request_id_key(request_id);
                        let mut set = match reader_cancelled.lock() {
                            Ok(guard) => guard,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        set.insert(key);
                    }
                    if line_tx.send(Event::Line(line.clone())).is_err() {
                        return;
                    }
                }
            });

            let take_cancelled = |id: &Value| -> bool {
                let key = request_id_key(id);
                let mut set = match cancelled.lock() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                set.remove(&key)
            };

            for event in line_rx {
                let line = match event {
                    Event::TooLarge => {
                        let reply = error(&Value::Null, -32600, "message too large");
                        writeln!(output, "{reply}")?;
                        output.flush()?;
                        continue;
                    }
                    Event::Line(line) => line,
                };
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let message = match serde_json::from_str::<Value>(trimmed) {
                    Ok(message) => message,
                    Err(_) => {
                        let reply = error(&Value::Null, -32700, "parse error");
                        writeln!(output, "{reply}")?;
                        output.flush()?;
                        continue;
                    }
                };
                let reply = match message {
                    Value::Array(batch) => {
                        let replies: Vec<Value> = batch
                            .iter()
                            .filter_map(|message| self.handle(message))
                            .collect();
                        (!replies.is_empty()).then_some(Value::Array(replies))
                    }
                    message => {
                        let id = message.get("id").cloned();
                        let method = message
                            .get("method")
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        if let Some(id) = id.as_ref()
                            && take_cancelled(id)
                        {
                            Some(error(id, -32600, "Request cancelled"))
                        } else {
                            let is_tool_call = method.as_deref() == Some("tools/call");
                            let reply = self.handle(&message);
                            if is_tool_call
                                && let Some(id) = id.as_ref()
                                && take_cancelled(id)
                            {
                                Some(error(id, -32600, "Request cancelled"))
                            } else {
                                reply
                            }
                        }
                    }
                };
                if let Some(reply) = reply {
                    writeln!(output, "{reply}")?;
                    output.flush()?;
                }
            }
            Ok(())
        })
    }
}

/// Stable key for a JSON-RPC request id (numbers and strings never collide).
fn request_id_key(id: &Value) -> String {
    match id {
        Value::Number(number) => format!("n:{number}"),
        Value::String(text) => format!("s:{text}"),
        other => format!("j:{other}"),
    }
}

fn tool_text(text: &str, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

fn descriptor(tool: &Tool) -> Value {
    json!({
        "name": tool.name,
        "title": tool.name.trim_start_matches("lumen_").replace('_', " "),
        "description": tool.description,
        "inputSchema": (tool.schema)(),
        "annotations": {
            "readOnlyHint": tool.read_only,
            "destructiveHint": tool.destructive,
            "idempotentHint": tool.read_only,
            "openWorldHint": false
        }
    })
}

#[cfg(test)]
mod tests;
