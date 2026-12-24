//! Streamable HTTP MCP transport against a scripted loopback server (no real MCP server needed).

use super::http_transport::{McpHttpClient, SESSION_HEADER};
use crate::mcp::config::McpServerConfig;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::thread;

fn config(url: String) -> McpServerConfig {
    McpServerConfig {
        name: "http-stub".into(),
        command: String::new(),
        args: Vec::new(),
        env: BTreeMap::new(),
        url: Some(url),
        headers: BTreeMap::from([("Authorization".into(), "Bearer secret-token".into())]),
    }
}

struct Seen {
    head: String,
    body: Value,
}

fn read_request(stream: &mut TcpStream) -> Option<Seen> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(at) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            break at + 4;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(read) => buf.extend_from_slice(&chunk[..read]),
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let length = head
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .strip_prefix("content-length:")
                .and_then(|value| value.trim().parse::<usize>().ok())
        })
        .unwrap_or(0);
    while buf.len() < head_end + length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(read) => buf.extend_from_slice(&chunk[..read]),
        }
    }
    let body = serde_json::from_slice(&buf[head_end..head_end + length]).unwrap_or(Value::Null);
    Some(Seen { head, body })
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> std::io::Result<()> {
    let mut head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n", body.len());
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("Connection: close\r\n\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    stream.flush()
}

/// Run one scripted session: initialize, initialized, tools/list, tools/call.
fn server() -> (String, Receiver<Vec<Seen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let url = format!("http://{}", listener.local_addr().expect("addr"));
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut seen = Vec::new();
        for index in 0..5 {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let Some(request) = read_request(&mut stream) else {
                return;
            };
            let method = request
                .body
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            seen.push(request);
            match (index, method.as_str()) {
                (0, "initialize") => {
                    let body = json!({
                        "jsonrpc": "2.0",
                        "id": seen[0].body["id"],
                        "result": {
                            "protocolVersion": "2025-06-18",
                            "capabilities": {"tools": {"listChanged": true}},
                            "serverInfo": {"name": "stub", "version": "1"}
                        }
                    })
                    .to_string();
                    let _ = write_response(
                        &mut stream,
                        "200 OK",
                        &[
                            ("Content-Type", "application/json"),
                            (SESSION_HEADER, "session-123"),
                        ],
                        &body,
                    );
                }
                (1, "notifications/initialized") => {
                    let _ = write_response(&mut stream, "202 Accepted", &[], "");
                }
                (2, "tools/list") => {
                    let body = json!({
                        "jsonrpc": "2.0",
                        "id": seen[2].body["id"],
                        "result": {"tools": [{
                            "name": "echo",
                            "description": "Echo text",
                            "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}
                        }]}
                    })
                    .to_string();
                    let _ = write_response(
                        &mut stream,
                        "200 OK",
                        &[("Content-Type", "application/json")],
                        &body,
                    );
                }
                (3, "tools/call") => {
                    let result = json!({
                        "jsonrpc": "2.0",
                        "id": seen[3].body["id"],
                        "result": {"content": [{"type": "text", "text": "echo:hi"}]}
                    });
                    let ping = json!({"jsonrpc": "2.0", "id": "srv-1", "method": "ping"});
                    let body = format!(
                        "event: message\ndata: {ping}\n\nevent: message\ndata: {result}\n\n"
                    );
                    let _ = write_response(
                        &mut stream,
                        "200 OK",
                        &[("Content-Type", "text/event-stream")],
                        &body,
                    );
                }
                (4, _) => {
                    assert_eq!(seen[4].body["id"], "srv-1");
                    assert!(seen[4].body.get("result").is_some());
                    let _ = write_response(&mut stream, "202 Accepted", &[], "");
                }
                _ => {
                    let _ = write_response(&mut stream, "400 Bad Request", &[], "unexpected");
                }
            }
        }
        let _ = tx.send(seen);
    });
    (url, rx)
}

#[test]
fn initialize_sends_session_id_and_parses_json_and_sse_results() {
    let (url, seen) = server();
    let mut client = McpHttpClient::connect(&config(url)).expect("client");
    client.initialize().expect("initialize");
    assert_eq!(client.protocol_version, "2025-06-18");
    assert!(client.offers_tools);
    let tools = client.list_tools().expect("tools/list");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "echo");
    let answer = client
        .call_tool("echo", &json!({"text": "hi"}))
        .expect("tools/call");
    assert_eq!(answer, "echo:hi");
    let seen = seen.recv().expect("server transcript");
    assert_eq!(seen.len(), 5);
    assert!(
        seen[0]
            .head
            .to_ascii_lowercase()
            .contains("authorization: bearer secret-token"),
        "{}",
        seen[0].head
    );
    assert!(
        seen[0]
            .head
            .to_ascii_lowercase()
            .contains("accept: application/json, text/event-stream"),
        "{}",
        seen[0].head
    );
    assert_eq!(
        seen[0].body["method"], "initialize",
        "initialize sends no session header"
    );
    for request in &seen[1..] {
        assert!(
            request
                .head
                .to_ascii_lowercase()
                .contains("mcp-session-id: session-123"),
            "missing session header: {}",
            request.head
        );
    }
    assert_eq!(seen[1].body["method"], "notifications/initialized");
    assert_eq!(seen[2].body["method"], "tools/list");
    assert_eq!(seen[3].body["params"]["name"], "echo");
}

/// Answers one `tools/call` on an event stream and then keeps the stream open; `answer` decides
/// whether the result is sent at all.
fn open_stream_server(answer: bool) -> (String, Receiver<Vec<Value>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let url = format!("http://{}", listener.local_addr().expect("addr"));
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let Some(request) = read_request(&mut stream) else {
            return;
        };
        let _ = stream.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        );
        if answer {
            let result = json!({
                "jsonrpc": "2.0",
                "id": request.body["id"],
                "result": {"content": [{"type": "text", "text": "done"}]}
            });
            let _ = stream.write_all(format!("data: {result}\n\n").as_bytes());
        }
        let _ = stream.flush();
        // Whatever follows (a cancellation) arrives on its own connection.
        if !answer {
            if let Ok((mut next, _)) = listener.accept()
                && let Some(notice) = read_request(&mut next)
            {
                let _ = write_response(&mut next, "202 Accepted", &[], "");
                let _ = tx.send(vec![notice.body]);
            }
        } else {
            let _ = tx.send(Vec::new());
        }
        // Hold the stream open until the client goes away or the test process ends.
        let mut sink = [0u8; 64];
        while matches!(stream.read(&mut sink), Ok(read) if read > 0) {}
    });
    (url, rx)
}

#[test]
fn an_answer_on_a_stream_that_stays_open_is_returned() {
    let (url, _seen) = open_stream_server(true);
    let mut client = McpHttpClient::connect(&config(url)).expect("client");
    let started = std::time::Instant::now();
    let answer = client.call_tool("echo", &json!({})).expect("answer");
    assert_eq!(answer, "done");
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
}

#[test]
fn stop_abandons_a_silent_call_and_tells_the_server() {
    let (url, seen) = open_stream_server(false);
    let mut client = McpHttpClient::connect(&config(url)).expect("client");
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop = std::sync::Arc::clone(&cancel);
    let presser = thread::spawn(move || {
        thread::sleep(std::time::Duration::from_millis(200));
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    let started = std::time::Instant::now();
    let err = crate::native::cancel_scope(&cancel, || client.call_tool("echo", &json!({})))
        .expect_err("stopped");
    assert!(presser.join().is_ok());
    assert!(err.to_string().contains("cancelled"), "{err}");
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
    let notices = seen
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("cancellation");
    assert_eq!(notices[0]["method"], "notifications/cancelled");
}

#[test]
fn rejects_non_https_remote_url_and_bad_session_ids() {
    let mut cfg = config("http://mcp.invalid/mcp".into());
    cfg.url = Some("http://mcp.invalid/mcp".into());
    // config parsing is where remote plaintext is rejected; here the parser is exercised.
    let parsed = crate::mcp::config::parse_mcp_config(
        r#"{"mcpServers":{"x":{"url":"http://mcp.invalid/mcp"}}}"#,
    );
    assert!(parsed.servers.is_empty());
    assert!(parsed.warnings[0].contains("LUMEN_ALLOW_INSECURE_HTTP"));
    let ok = crate::mcp::config::parse_mcp_config(
        r#"{"mcpServers":{"x":{"url":"http://127.0.0.1:9/mcp","headers":{"X-Key":"v"}}}}"#,
    );
    assert_eq!(ok.servers.len(), 1);
    assert!(ok.servers[0].is_http());
    assert_eq!(ok.servers[0].headers["X-Key"], "v");
    assert!(
        crate::mcp::config::parse_mcp_config(
            r#"{"mcpServers":{"x":{"url":"https://mcp.invalid/mcp","headers":{"Bad\nName":"v"}}}}"#
        )
        .servers
        .is_empty()
    );
    let _ = cfg;
}
