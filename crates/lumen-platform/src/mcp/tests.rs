//! A scripted MCP client against the server: first with a fake backend, then through a real IPC
//! endpoint served by a fake app loop (the same path `lumen mcp serve` takes).

use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::*;
use crate::ipc::{Client, RpcError, Server as IpcServer};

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
fn run<B: Backend>(server: &mut Server<B>, lines: &[Value]) -> Vec<Value> {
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
fn an_unknown_client_version_gets_our_newest() {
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
        &[
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "1999-01-01"}}),
        ],
    );
    assert_eq!(out[0]["result"]["protocolVersion"], SUPPORTED_VERSIONS[0]);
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
fn tool_calls_forward_results_and_errors_become_is_error() {
    let mut server = Server::new(
        Fake {
            caps: vec![Cap::Read, Cap::Notes],
            calls: vec![],
        },
        vec![Cap::Read, Cap::Notes],
        "1",
    );
    let mut script = init();
    script.push(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "lumen_workspaces_list", "arguments": {}}}));
    script.push(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "lumen_notes_add", "arguments": {"text": "hi"}}}));
    script.push(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "lumen_notes_add", "arguments": {}}}));
    script.push(json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "lumen_agent_prompt", "arguments": {"text": "x"}}}));
    script.push(json!({"jsonrpc": "2.0", "id": 6, "method": "nope"}));
    let out = run(&mut server, &script);
    assert_eq!(out[1]["result"]["isError"], false);
    assert_eq!(
        out[1]["result"]["structuredContent"]["workspaces"][0]["path"],
        "/w/a"
    );
    assert_eq!(out[2]["result"]["isError"], true);
    assert!(
        out[2]["result"]["content"][0]["text"]
            .as_str()
            .expect("text")
            .contains("forbidden")
    );
    assert_eq!(
        out[3]["result"]["isError"], true,
        "schema violation is a tool error"
    );
    assert_eq!(out[4]["error"]["code"], -32602, "tool not exposed");
    assert_eq!(out[5]["error"]["code"], -32601);
    assert_eq!(
        server.backend.calls.len(),
        2,
        "invalid or hidden calls never reach the backend"
    );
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
fn end_to_end_over_a_real_ipc_endpoint_respects_the_token_scope() {
    let data = lumen_core::testutil::short_temp_dir();
    let ipc = Arc::new(IpcServer::start(&data, "7.7.7").expect("ipc"));
    let stop = Arc::new(AtomicBool::new(false));
    let worker = {
        let (ipc, stop) = (ipc.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                for call in ipc.poll(8) {
                    let reply = match call.method.as_str() {
                        "workspaces.list" => Ok(json!({"workspaces": [{"path": "/w/live"}]})),
                        "prompt.send" => Ok(json!({"queued": true})),
                        _ => Err(RpcError::new("not_implemented", "fake app")),
                    };
                    call.reply(reply);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        })
    };
    // A scoped token that can only read: even if the operator allows `prompt`, it is not exposed.
    let (_, secret) = ipc
        .tokens()
        .issue(
            "agent",
            &[Cap::Read],
            None,
            lumen_core::timeutil::now_secs(),
        )
        .expect("issue");
    let client = Client::connect_with(&data, &secret).expect("connect");
    let mut server = Server::new(client, vec![Cap::Read, Cap::Prompt], "7.7.7");
    let mut script = init();
    script.push(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    script.push(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "lumen_workspaces_list", "arguments": {}}}));
    script.push(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "lumen_agent_prompt", "arguments": {"text": "go"}}}));
    let out = run(&mut server, &script);
    let names: Vec<&str> = out[1]["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(names.contains(&"lumen_workspaces_list") && !names.contains(&"lumen_agent_prompt"));
    assert_eq!(
        out[2]["result"]["structuredContent"]["workspaces"][0]["path"],
        "/w/live"
    );
    assert_eq!(out[3]["error"]["code"], -32602);
    stop.store(true, Ordering::Relaxed);
    let _ = worker.join();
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
