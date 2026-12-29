//! A whole turn against a fake model server with a large MCP server: what each request carries with
//! and without on-demand loading, and a loaded tool being called.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::TcpListener;
use std::sync::mpsc;

use lumen_common::testutil::{TestDir, http, read_http_request};
use serde_json::{Value, json};

use super::send_native;
use crate::mcp::{McpServerConfig, TEST_DEFER_OFF, TEST_STORE};
use crate::model_table::ModelFamily;
use crate::tokens::estimate_for_family;
use crate::types::{ChatEvent, ChatMessage, ChatRequest, HarnessMode, Role, auto_approve_hook};

const STUB: &str = include_str!("../mcp/stub_server.py");

/// A model that answers with `replies` in turn and hands every request body back.
fn serve(replies: Vec<Value>) -> (String, mpsc::Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for reply in replies {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let request = read_http_request(&mut stream);
            let (_, body) = http::split_http_request(&request);
            let _ = tx.send(serde_json::from_slice(body).unwrap_or(Value::Null));
            let body = json!({"choices": [{"message": reply}]}).to_string();
            let _ = stream
                .write_all(http::http_reply("200 OK", "application/json", &[], &body).as_bytes());
        }
    });
    (base, rx)
}

fn calls(name: &str, arguments: Value) -> Value {
    json!({"content": "", "tool_calls": [{"id": "c", "type": "function",
           "function": {"name": name, "arguments": arguments.to_string()}}]})
}

/// Run one turn and return each request body and the results of the tool rows.
fn turn(dir: &TestDir, prompt: &str, replies: Vec<Value>) -> (Vec<Value>, Vec<String>) {
    let (base, bodies) = serve(replies);
    let server = McpServerConfig {
        name: "big".to_string(),
        command: "python3".to_string(),
        args: vec![dir.join("stub.py").display().to_string()],
        env: BTreeMap::new(),
        url: None,
        headers: BTreeMap::new(),
    };
    let request = ChatRequest {
        provider: "lumen-native".into(),
        mode: HarnessMode::Build,
        cwd: dir.to_path_buf(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: prompt.into(),
            images: Vec::new(),
            rounds: Vec::new(),
        }],
        mcp_servers: vec![server],
        approval: Some(auto_approve_hook()),
        ..ChatRequest::for_test()
    };
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut results = Vec::new();
    let done = send_native(&agent, &base, "k", &request, &mut |event| {
        if let ChatEvent::Tool(row) = event
            && !row.result.is_empty()
        {
            results.push(row.result);
        }
    });
    assert!(done.is_ok(), "{done:?}");
    (bodies.try_iter().collect(), results)
}

fn names(body: &Value) -> Vec<&str> {
    body["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|def| def["function"]["name"].as_str())
        .collect()
}

fn tokens(body: &Value) -> usize {
    estimate_for_family(ModelFamily::Generic, &body["tools"].to_string())
}

#[test]
fn on_demand_loading_shrinks_the_request_and_the_loaded_tool_is_called() {
    let dir = TestDir::with_prefix("lumen-mcp-turn", "deferred").canonical();
    std::fs::write(dir.join("stub.py"), STUB).expect("stub");
    let filler = "Does one thing to a record and reports it. ".repeat(12);
    let tools: Vec<Value> = (0..80)
        .map(|n| {
            json!({"name": format!("tool_{n:02}"),
                   "description": format!("Record step {n}. {filler}"),
                   "inputSchema": {"type": "object", "properties": {
                       "id": {"type": "string", "description": "Record id."},
                       "note": {"type": "string", "description": "Why it is done."}}}})
        })
        .collect();
    std::fs::write(dir.join("tools.json"), json!(tools).to_string()).expect("tools");
    TEST_STORE.with(|store| *store.borrow_mut() = Some(dir.join("data")));

    TEST_DEFER_OFF.with(|off| off.set(true));
    let (before, _) = turn(&dir, "send everything", vec![json!({"content": "done"})]);
    TEST_DEFER_OFF.with(|off| off.set(false));

    let (after, results) = turn(
        &dir,
        "run record step 41",
        vec![
            calls("tool_search", json!({"query": "mcp__big__tool_41"})),
            calls("mcp__big__tool_41", json!({"id": "1"})),
            json!({"content": "done"}),
        ],
    );
    TEST_STORE.with(|store| *store.borrow_mut() = None);

    let resident = names(&after[0]);
    assert!(resident.contains(&"read_file") && resident.contains(&"tool_search"));
    assert!(
        !resident.iter().any(|name| name.starts_with("mcp__")),
        "{resident:?}"
    );
    // The search only appends: what was sent before is still the start of the list.
    let (first, second) = (
        after[0]["tools"].as_array().expect("tools"),
        after[1]["tools"].as_array().expect("tools"),
    );
    assert_eq!(second.len(), first.len() + 1);
    assert_eq!(&second[..first.len()], &first[..]);
    assert_eq!(names(&after[1]).last(), Some(&"mcp__big__tool_41"));
    assert_eq!(after[2]["tools"], after[1]["tools"]);
    assert!(results.iter().any(|r| r == "called:tool_41"), "{results:?}");

    let (all, deferred, loaded) = (tokens(&before[0]), tokens(&after[0]), tokens(&after[1]));
    println!(
        "tool definitions, estimated tokens: all {all} ({} tools), deferred {deferred} ({} tools), one loaded {loaded}",
        names(&before[0]).len(),
        resident.len()
    );
    assert!(deferred * 2 < all, "{deferred} vs {all}");
}
