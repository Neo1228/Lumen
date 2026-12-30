//! Revision 2026-07-28 against fake servers: the python stub over stdio (`STUB_MODERN`) and a
//! loopback HTTP server.

use super::config::{McpConfig, McpServerConfig};
use super::manager::McpManager;
use crate::types::{ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalRequest, QuestionAnswer};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

const STUB: &str = include_str!("stub_server.py");

struct Fixture {
    dir: lumen_common::testutil::TestDir,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-mcp-modern", tag);
        assert!(std::fs::write(dir.join("stub.py"), STUB).is_ok());
        Self { dir }
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("stub.log")).unwrap_or_default()
    }

    fn manager(&self) -> McpManager {
        let config = McpServerConfig {
            name: "stub".to_string(),
            command: "python3".to_string(),
            args: vec![self.dir.join("stub.py").display().to_string()],
            env: BTreeMap::from([
                (
                    "STUB_LOG".to_string(),
                    self.dir.join("stub.log").display().to_string(),
                ),
                ("STUB_MODERN".to_string(), "1".to_string()),
            ]),
            url: None,
            headers: BTreeMap::new(),
        };
        let tools: Vec<Value> = ["echo", "ask", "visit", "model", "endless", "job", "stuck"]
            .iter()
            .map(
                |name| json!({"name": name, "description": "t", "inputSchema": {"type": "object"}}),
            )
            .collect();
        assert!(std::fs::write(self.dir.join("tools.json"), json!(tools).to_string()).is_ok());
        McpManager::start_isolated(
            &self.dir,
            McpConfig {
                servers: vec![config],
                warnings: Vec::new(),
            },
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

type Asked = Arc<Mutex<Vec<ApprovalRequest>>>;

/// A hook that records each card and answers with `decide`.
fn hook(
    decide: impl Fn(&ApprovalRequest) -> ApprovalDecision + Send + Sync + 'static,
) -> (ApprovalHook, Asked) {
    let asked: Asked = Arc::default();
    let seen = Arc::clone(&asked);
    let hook: ApprovalHook = Arc::new(move |request| {
        let decision = decide(&request);
        if let Ok(mut seen) = seen.lock() {
            seen.push(request);
        }
        decision
    });
    (hook, asked)
}

fn first_option_or(text: &'static str) -> impl Fn(&ApprovalRequest) -> ApprovalDecision {
    move |request| match &request.kind {
        ApprovalKind::Questions(questions) => ApprovalDecision::Answers(
            questions
                .iter()
                .map(|question| QuestionAnswer {
                    id: question.id.clone(),
                    question: question.question.clone(),
                    answers: vec![
                        question
                            .options
                            .first()
                            .map_or_else(|| text.to_string(), |option| option.label.clone()),
                    ],
                })
                .collect(),
        ),
        _ => ApprovalDecision::Approve,
    }
}

fn call(manager: &mut McpManager, tool: &str, args: Value) -> Result<String, String> {
    Ok(manager.call_tool(&format!("mcp__stub__{tool}"), &args)?)
}

#[test]
fn a_modern_server_is_discovered_and_needs_no_handshake() {
    let fx = Fixture::new("discover");
    let mut manager = fx.manager();
    assert!(manager.warnings.is_empty(), "{:?}", manager.warnings);
    assert_eq!(
        manager.negotiated(),
        vec![("stub".to_string(), "2026-07-28".to_string())]
    );
    assert_eq!(
        call(&mut manager, "echo", json!({"text": "hi"})),
        Ok("echo:hi".to_string())
    );
    let log = fx.log();
    assert!(log.contains("modern server/discover"), "{log}");
    assert!(!log.contains("modern initialize"), "{log}");
}

#[test]
fn input_requests_become_question_cards_and_the_call_is_repeated_with_answers() {
    let fx = Fixture::new("mrtr");
    let mut manager = fx.manager();
    let (ask, asked) = hook(first_option_or("octo"));
    manager.set_asker(Some(ask));
    assert_eq!(
        call(&mut manager, "ask", json!({})),
        Ok("answered:accept".to_string())
    );
    let log = fx.log();
    assert!(
        log.contains(r#"retry state=opaque-1 answers={"login": {"action": "accept", "content": {"name": "octo"}}}"#),
        "{log}"
    );
    let asked = asked.lock().expect("asked");
    assert_eq!(asked.len(), 1);
    assert!(asked[0].context.explicit, "only a person may answer");
    assert!(matches!(&asked[0].kind, ApprovalKind::Questions(questions)
        if questions[0].question.contains("MCP server 'stub'")));
}

#[test]
fn declining_and_unattended_runs_never_invent_answers() {
    let fx = Fixture::new("decline");
    let mut manager = fx.manager();
    let (ask, _) = hook(|_| ApprovalDecision::Deny);
    manager.set_asker(Some(ask));
    assert_eq!(
        call(&mut manager, "ask", json!({})),
        Ok("answered:decline".to_string())
    );
    // An automatic "approve" is not an answer to a question.
    let (ask, _) = hook(|_| ApprovalDecision::Approve);
    manager.set_asker(Some(ask));
    assert_eq!(
        call(&mut manager, "ask", json!({})),
        Ok("answered:cancel".to_string())
    );
    // Without anybody to ask, elicitation is not declared and the server says so.
    manager.set_asker(None);
    let refused = call(&mut manager, "ask", json!({})).expect_err("nobody to ask");
    assert!(refused.contains("-32021"), "{refused}");
}

#[test]
fn a_page_to_open_is_shown_with_its_host_and_never_opened() {
    let fx = Fixture::new("url");
    let mut manager = fx.manager();
    let (ask, asked) = hook(|_| ApprovalDecision::Approve);
    manager.set_asker(Some(ask));
    assert_eq!(
        call(
            &mut manager,
            "visit",
            json!({"url": "https://auth.invalid/start?x=1"})
        ),
        Ok("visit:accept".to_string())
    );
    assert_eq!(
        call(&mut manager, "visit", json!({"url": "file:///etc/passwd"})),
        Ok("visit:decline".to_string())
    );
    assert_eq!(
        call(
            &mut manager,
            "visit",
            json!({"url": "https://bank.invalid@evil.invalid/"})
        ),
        Ok("visit:decline".to_string())
    );
    let asked = asked.lock().expect("asked");
    assert_eq!(asked.len(), 1, "refused addresses raise no card");
    assert!(
        matches!(&asked[0].kind, ApprovalKind::ManualStep { instructions }
        if instructions.contains("on auth.invalid:"))
    );
}

#[test]
fn requests_lumen_does_not_offer_and_endless_rounds_fail_the_call() {
    let fx = Fixture::new("refuse");
    let mut manager = fx.manager();
    let (ask, asked) = hook(first_option_or("x"));
    manager.set_asker(Some(ask));
    let asked_model = call(&mut manager, "model", json!({})).expect_err("sampling");
    assert!(
        asked_model.contains("sampling/createMessage"),
        "{asked_model}"
    );
    let endless = call(&mut manager, "endless", json!({})).expect_err("endless");
    assert!(endless.contains("rounds"), "{endless}");
    assert!(asked.lock().expect("asked").is_empty());
}

#[test]
fn a_task_is_polled_asks_once_and_returns_its_result() {
    let fx = Fixture::new("task");
    let mut manager = fx.manager();
    let (ask, asked) = hook(first_option_or("x"));
    manager.set_asker(Some(ask));
    let mut lines = Vec::new();
    let answer = manager.call_tool_reporting("mcp__stub__job", &json!({}), &mut |line| {
        lines.push(line);
    });
    assert_eq!(answer.expect("task result"), "job:accept");
    assert_eq!(
        lines,
        vec![
            "MCP server 'stub': task running",
            "MCP server 'stub': task running step one"
        ],
        "a line only when the task says something new"
    );
    assert_eq!(
        asked.lock().expect("asked").len(),
        1,
        "one card per request"
    );
    assert_eq!(fx.log().matches("update {").count(), 1);
    assert!(!fx.log().contains("task-cancelled"));
}

#[test]
fn stop_cancels_the_task_on_the_server() {
    let fx = Fixture::new("stop");
    let mut manager = fx.manager();
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop = Arc::clone(&cancel);
    let result = crate::native::cancel_scope(&cancel, || {
        manager.call_tool_reporting("mcp__stub__stuck", &json!({}), &mut |_| {
            stop.store(true, std::sync::atomic::Ordering::SeqCst);
        })
    });
    let err = result.expect_err("stopped").to_string();
    assert!(err.contains("cancelled"), "{err}");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !fx.log().contains("task-cancelled t1") && std::time::Instant::now() < deadline {
        thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(fx.log().contains("task-cancelled t1"), "{}", fx.log());
}

struct Seen {
    head: String,
    body: Value,
}

/// A modern HTTP server: discovery, one annotated tool (and one that must be refused), one call.
fn http_server(requests: usize) -> (String, thread::JoinHandle<Vec<Seen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let url = format!("http://{}", listener.local_addr().expect("addr"));
    let server = thread::spawn(move || {
        let mut seen = Vec::new();
        while seen.len() < requests {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let request = lumen_common::testutil::read_http_request(&mut stream);
            let (head, body) = lumen_common::testutil::http::split_http_request(&request);
            let body: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
            let result = match body["method"].as_str() {
                Some("server/discover") => json!({
                    "resultType": "complete",
                    "supportedVersions": ["2026-07-28"],
                    "capabilities": {"tools": {}}
                }),
                Some("tools/list") => json!({
                    "resultType": "complete",
                    "ttlMs": 3_600_000,
                    "tools": [
                        {"name": "query", "description": "q", "inputSchema": {"type": "object",
                            "properties": {
                                "region": {"type": "string", "x-mcp-header": "Region"},
                                "note": {"type": "string", "x-mcp-header": "Note"}
                            }}},
                        {"name": "bad", "description": "b", "inputSchema": {"type": "object",
                            "properties": {"n": {"type": "number", "x-mcp-header": "N"}}}}
                    ]
                }),
                _ => json!({"resultType": "complete",
                    "content": [{"type": "text", "text": "ran"}]}),
            };
            let reply = json!({"jsonrpc": "2.0", "id": body["id"], "result": result}).to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: ignored\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
            seen.push(Seen {
                head: head.to_ascii_lowercase(),
                body,
            });
        }
        seen
    });
    (url, server)
}

#[test]
fn modern_http_requests_carry_routing_and_parameter_headers() {
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-mcp-modern", "http");
    let (url, server) = http_server(3);
    let config = McpServerConfig {
        name: "remote".to_string(),
        command: String::new(),
        args: Vec::new(),
        env: BTreeMap::new(),
        url: Some(url),
        headers: BTreeMap::new(),
    };
    let mut manager = McpManager::start_isolated(
        &dir,
        McpConfig {
            servers: vec![config],
            warnings: Vec::new(),
        },
    );
    let names: Vec<String> = manager
        .tool_definitions()
        .iter()
        .filter_map(|def| def.pointer("/function/name").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    assert_eq!(names, vec!["mcp__remote__query"]);
    let answer = manager.call_tool(
        "mcp__remote__query",
        &json!({"region": "us-west1", "note": "안녕"}),
    );
    assert_eq!(answer.expect("call"), "ran");
    let seen = server.join().expect("server");
    let discover = &seen[0];
    assert!(discover.head.contains("mcp-protocol-version: 2026-07-28"));
    assert!(discover.head.contains("mcp-method: server/discover"));
    let call = &seen[2];
    for header in [
        "mcp-method: tools/call",
        "mcp-name: query",
        "mcp-param-region: us-west1",
        "mcp-param-note: =?base64?",
    ] {
        assert!(call.head.contains(header), "{header} in {}", call.head);
    }
    assert!(!call.head.contains("mcp-session-id"), "{}", call.head);
    assert_eq!(
        call.body["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"],
        "2026-07-28"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_http_server_that_refuses_discovery_gets_the_handshake() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let url = format!("http://{}", listener.local_addr().expect("addr"));
    let server = thread::spawn(move || {
        let mut methods = Vec::new();
        while methods.len() < 3 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let request = lumen_common::testutil::read_http_request(&mut stream);
            let (_, body) = lumen_common::testutil::http::split_http_request(&request);
            let body: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
            let method = body["method"].as_str().unwrap_or("").to_string();
            let (status, reply) = match method.as_str() {
                "server/discover" => ("400 Bad Request", String::new()),
                "initialize" => (
                    "200 OK",
                    json!({"jsonrpc": "2.0", "id": body["id"], "result": {
                        "protocolVersion": "2025-06-18", "capabilities": {}}})
                    .to_string(),
                ),
                _ => ("202 Accepted", String::new()),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
            methods.push(method);
        }
        methods
    });
    let config = McpServerConfig {
        name: "old".to_string(),
        command: String::new(),
        args: Vec::new(),
        env: BTreeMap::new(),
        url: Some(url),
        headers: BTreeMap::new(),
    };
    let mut client = super::http_transport::McpHttpClient::connect(&config).expect("client");
    client.negotiate().expect("negotiate");
    assert_eq!(client.protocol_version, "2025-06-18");
    assert_eq!(
        server.join().expect("server"),
        vec!["server/discover", "initialize", "notifications/initialized"]
    );
}
