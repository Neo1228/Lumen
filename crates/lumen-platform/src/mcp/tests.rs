//! A scripted MCP client against the server: first with a fake backend, then through a real IPC
//! endpoint served by a fake app loop (the same path `lumen mcp serve` takes).

use std::io::Cursor;

use super::*;

struct Fake {
    caps: Vec<Cap>,
    calls: Vec<(String, Value)>,
}

impl Backend for Fake {
    fn caps(&mut self) -> Vec<Cap> {
        self.caps.clone()
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, PlatformError> {
        self.calls.push((method.to_owned(), params.clone()));
        if method == "workspaces.list" {
            Ok(json!({"workspaces": [{"path": "/w/a"}]}))
        } else if method.starts_with("orchestration.") {
            Ok(json!({"forwarded": method, "params": params}))
        } else {
            Err(PlatformError::Protocol("forbidden: nope".to_owned()))
        }
    }
}

/// Run `lines` through the server and parse every output line.
fn run<B: Backend + Send>(server: &mut Server<B>, lines: &[Value]) -> Vec<Value> {
    let input: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let mut out = Vec::new();
    server.serve(Cursor::new(input), &mut out).expect("serve");
    String::from_utf8(out)
        .expect("utf8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("json line"))
        .collect()
}

fn init() -> Vec<Value> {
    vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    ]
}

#[test]
fn handshake_negotiates_the_version_and_lists_only_allowed_and_held_tools() {
    let backend = Fake {
        caps: vec![Cap::Read, Cap::Prompt],
        calls: vec![],
    };
    let mut server = Server::new(backend, vec![Cap::Read], "1.2.3");
    let mut script = init();
    script.push(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    script.push(json!({"jsonrpc": "2.0", "id": 3, "method": "ping"}));
    let out = run(&mut server, &script);
    assert_eq!(out.len(), 3, "notifications get no reply: {out:?}");
    assert_eq!(out[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(out[0]["result"]["serverInfo"]["version"], "1.2.3");
    let names: Vec<&str> = out[1]["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(names.contains(&"lumen_status") && names.contains(&"lumen_workspaces_list"));
    assert!(
        !names.contains(&"lumen_agent_prompt"),
        "prompt not allowed by the operator"
    );
    assert!(!names.contains(&"lumen_approval_resolve"));
    assert_eq!(out[2]["result"], json!({}));
}

#[test]
fn a_client_without_a_handshake_gets_the_same_gated_tools() {
    let backend = Fake {
        caps: vec![Cap::Read, Cap::Prompt],
        calls: vec![],
    };
    let mut server = Server::new(backend, vec![Cap::Read], "1.2.3");
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let old = json!({
        "io.modelcontextprotocol/protocolVersion": "2099-01-01",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let request = |id: u64, method: &str, mut params: Value, meta: &Value| {
        params["_meta"] = meta.clone();
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
    };
    let out = run(
        &mut server,
        &[
            request(1, "server/discover", json!({}), &meta),
            request(2, "tools/list", json!({}), &meta),
            request(
                3,
                "tools/call",
                json!({"name": "lumen_workspaces_list"}),
                &meta,
            ),
            request(
                4,
                "tools/call",
                json!({"name": "lumen_agent_prompt"}),
                &meta,
            ),
            request(5, "tools/list", json!({}), &old),
        ],
    );
    assert_eq!(out[0]["result"]["supportedVersions"][0], "2026-07-28");
    assert_eq!(out[1]["result"]["cacheScope"], "private");
    assert!(
        !out[1]["result"]["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .any(|tool| tool["name"] == "lumen_agent_prompt")
    );
    assert_eq!(out[2]["result"]["resultType"], "complete");
    assert_eq!(out[3]["error"]["code"], -32602, "not allowed stays refused");
    assert_eq!(out[4]["error"]["code"], -32022);
}

#[test]
fn tools_are_refused_before_initialize() {
    let mut server = Server::new(
        Fake {
            caps: vec![Cap::Read],
            calls: vec![],
        },
        vec![Cap::Read],
        "1",
    );
    let out = run(
        &mut server,
        &[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})],
    );
    assert_eq!(out[0]["error"]["code"], -32002);
}

#[test]
fn malformed_input_gets_json_rpc_errors_and_the_server_keeps_going() {
    let mut server = Server::new(
        Fake {
            caps: vec![],
            calls: vec![],
        },
        vec![],
        "1",
    );
    let mut out = Vec::new();
    let input = "{not json\n\n[]\n{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\"}\n{\"id\":3,\"method\":\"ping\"}\n";
    server.serve(Cursor::new(input), &mut out).expect("serve");
    let lines: Vec<Value> = String::from_utf8(out)
        .expect("utf8")
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    assert_eq!(lines[0]["error"]["code"], -32700);
    assert!(
        lines
            .iter()
            .any(|l| l["id"] == 9 && l["result"] == json!({}))
    );
    assert!(
        lines
            .iter()
            .any(|l| l["id"] == 3 && l["error"]["code"] == -32600)
    );
}

#[test]
fn batches_answer_every_request() {
    let mut server = Server::new(
        Fake {
            caps: vec![],
            calls: vec![],
        },
        vec![],
        "1",
    );
    let out = run(
        &mut server,
        &[json!([
            {"jsonrpc": "2.0", "id": 1, "method": "ping"},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "ping"}
        ])],
    );
    assert_eq!(out[0].as_array().map(Vec::len), Some(2));
}

#[test]
fn orchestration_tools_are_gated_by_the_orchestrate_capability_and_forward() {
    let backend = Fake {
        caps: vec![Cap::Read, Cap::Orchestrate],
        calls: vec![],
    };
    let mut server = Server::new(backend, vec![Cap::Read, Cap::Orchestrate], "1");
    let mut script = init();
    script.push(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    script.push(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "lumen_orchestration_start", "arguments": {"goal": "ship"}}}));
    script.push(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "lumen_orchestration_cancel", "arguments": {"run": "r1"}}}));
    let out = run(&mut server, &script);
    let names: Vec<&str> = out[1]["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(names.contains(&"lumen_orchestration_list"));
    assert!(names.contains(&"lumen_orchestration_start"));
    assert!(names.contains(&"lumen_orchestration_cancel"));
    assert_eq!(out[2]["result"]["isError"], false);
    assert_eq!(
        out[2]["result"]["structuredContent"]["forwarded"],
        "orchestration.start"
    );
    assert_eq!(
        out[2]["result"]["structuredContent"]["params"]["goal"],
        "ship"
    );
    assert_eq!(
        out[3]["result"]["structuredContent"]["forwarded"],
        "orchestration.cancel"
    );
    assert_eq!(
        server
            .backend
            .calls
            .iter()
            .map(|(m, _)| m.as_str())
            .collect::<Vec<_>>(),
        ["orchestration.start", "orchestration.cancel"]
    );

    // A read-only token does not expose the mutating orchestration tools.
    let scoped = Fake {
        caps: vec![Cap::Read],
        calls: vec![],
    };
    let mut server = Server::new(scoped, vec![Cap::Read, Cap::Orchestrate], "1");
    let mut script = init();
    script.push(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    script.push(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "lumen_orchestration_start", "arguments": {"goal": "ship"}}}));
    let out = run(&mut server, &script);
    let names: Vec<&str> = out[1]["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(names.contains(&"lumen_orchestration_list"));
    assert!(!names.contains(&"lumen_orchestration_start"));
    assert_eq!(out[2]["error"]["code"], -32602);
}

struct Slow {
    caps: Vec<Cap>,
}

impl Backend for Slow {
    fn caps(&mut self) -> Vec<Cap> {
        self.caps.clone()
    }

    fn call(&mut self, _method: &str, _params: Value) -> Result<Value, PlatformError> {
        std::thread::sleep(std::time::Duration::from_millis(120));
        Ok(json!({"late": true}))
    }
}

#[test]
fn a_cancelled_tool_call_replies_request_cancelled_and_later_calls_still_work() {
    let mut server = Server::new(
        Slow {
            caps: vec![Cap::Read],
        },
        vec![Cap::Read],
        "1",
    );
    let mut script = init();
    script.push(json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "lumen_status", "arguments": {}}}));
    script.push(json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 7, "reason": "user"}}));
    script.push(json!({"jsonrpc": "2.0", "id": 8, "method": "ping"}));
    let out = run(&mut server, &script);
    let cancelled = out
        .iter()
        .find(|line| line.get("id") == Some(&json!(7)))
        .expect("reply for cancelled call");
    assert_eq!(cancelled["error"]["code"], -32600);
    assert_eq!(cancelled["error"]["message"], "Request cancelled");
    let ping = out
        .iter()
        .find(|line| line.get("id") == Some(&json!(8)))
        .expect("ping reply");
    assert_eq!(ping["result"], json!({}));
}

#[test]
fn cancelling_an_unknown_request_is_ignored() {
    let mut server = Server::new(
        Fake {
            caps: vec![Cap::Read],
            calls: vec![],
        },
        vec![Cap::Read],
        "1",
    );
    let mut script = init();
    script.push(
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 99}}),
    );
    script.push(json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}));
    let out = run(&mut server, &script);
    let ping = out
        .iter()
        .find(|line| line.get("id") == Some(&json!(2)))
        .expect("ping reply");
    assert_eq!(ping["result"], json!({}));
    assert!(out.iter().all(|line| line.get("id") != Some(&json!(99))));
}
