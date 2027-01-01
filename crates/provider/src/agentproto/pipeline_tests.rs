//! The tool pipeline through every caller, against in-process fakes: the same rule refuses the
//! same write in the built-in loop, the direct loop and every external agent backend; full access
//! still meets the gates and the stop check sends an agent back.

use std::path::PathBuf;
use std::sync::Arc;
#[cfg(unix)]
use std::sync::Mutex;
#[cfg(unix)]
use std::sync::atomic::Ordering;

use lumen_common::testutil::TestDir;
#[cfg(unix)]
use lumen_common::testutil::{http, read_http_request};
#[cfg(unix)]
use lumen_workspace::hooks;
use serde_json::{Value, json};

#[cfg(unix)]
use super::acp;
use super::testkit::{FakeAgent, collect, connect, recording_hook, request};
use super::{claude, codex};
use crate::mcp::TEST_STORE;
use crate::native::gate::{self, Gates};
#[cfg(unix)]
use crate::types::ApprovalRequest;
#[cfg(unix)]
use crate::types::ProviderError;
#[cfg(unix)]
use crate::types::auto_approve_hook;
use crate::types::{ApprovalDecision, ChatEvent, ChatRequest, FileContent, HarnessMode};

/// A workspace and the data directory its trust lives in, for this test thread.
struct Fixture {
    root: TestDir,
    data: TestDir,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let fixture = Self {
            root: TestDir::with_prefix(tag, "root").canonical(),
            data: TestDir::with_prefix(tag, "data").canonical(),
        };
        TEST_STORE.with(|store| *store.borrow_mut() = Some(fixture.data.to_path_buf()));
        fixture
    }

    /// A trusted hook file.
    #[cfg(unix)]
    fn hooks(&self, config: &str) {
        std::fs::create_dir_all(self.root.join(".lumen")).expect("mkdir");
        std::fs::write(self.root.join(".lumen/hooks.json"), config).expect("write hooks");
        let pending = hooks::pending_trust(&self.data, &self.root).expect("pending");
        hooks::trust(&self.data, &pending).expect("trust");
    }

    fn request(&self, provider: &str, mode: HarnessMode) -> ChatRequest {
        let mut req = request(mode, None);
        req.provider = provider.to_string();
        req.cwd = self.root.to_path_buf();
        req
    }

    #[cfg(unix)]
    fn path(&self, name: &str) -> String {
        self.root.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        TEST_STORE.with(|store| *store.borrow_mut() = None);
    }
}

/// Send one message that expects an answer and return the answer.
#[cfg(unix)]
fn call(agent: &mut FakeAgent, id: u64, method: &str, params: Value) -> Value {
    agent.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
    loop {
        let message = agent.read().expect("client hung up");
        if message.get("id") == Some(&json!(id)) && message.get("method").is_none() {
            return message;
        }
    }
}

fn answer(agent: &mut FakeAgent, id: &Value, result: Value) {
    agent.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

/// One hook callback of the Claude protocol and the client's answer to it.
fn hook(agent: &mut FakeAgent, id: &str, event: &str, tool: &str, input: Value) -> Value {
    agent.send(
        json!({"type": "control_request", "request_id": id, "request": {
        "subtype": "hook_callback", "callback_id": "lumen", "tool_use_id": format!("use-{tool}"),
        "input": {"hook_event_name": event, "tool_name": tool, "tool_input": input}}}),
    );
    control_answer(agent, id)
}

fn control_answer(agent: &mut FakeAgent, id: &str) -> Value {
    loop {
        let message = agent.read().expect("client hung up");
        if message["type"] == "control_response" && message["response"]["request_id"] == id {
            return message["response"]["response"].clone();
        }
    }
}

fn claude_result(agent: &mut FakeAgent) {
    agent.send(
        json!({"type": "result", "subtype": "success", "is_error": false,
        "result": "ok", "session_id": "s"}),
    );
}

/// `initialize` and `session/new`, with `session` added to the reply of the latter.
#[cfg(unix)]
fn acp_start(agent: &mut FakeAgent, session: Value) {
    let init = agent.expect_method("initialize");
    answer(
        agent,
        &init["id"],
        json!({"protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}),
    );
    let new = agent.expect_method("session/new");
    let mut result = session;
    result["sessionId"] = json!("s1");
    answer(agent, &new["id"], result);
}

#[cfg(unix)]
fn permission(agent: &mut FakeAgent, id: u64, tool_call: Value) -> Value {
    let reply = call(
        agent,
        id,
        "session/request_permission",
        json!({"sessionId": "s1", "toolCall": tool_call, "options": [
            {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
            {"optionId": "always", "name": "Always", "kind": "allow_always"},
            {"optionId": "no", "name": "Reject", "kind": "reject_once"}]}),
    );
    reply["result"]["outcome"]["optionId"].clone()
}

/// The Codex handshake up to the first `turn/start`; returns the `thread/start` params.
fn codex_start(agent: &mut FakeAgent) -> Value {
    let init = agent.expect_method("initialize");
    answer(agent, &init["id"], json!({}));
    let thread = agent.expect_method("thread/start");
    answer(agent, &thread["id"], json!({"thread": {"id": "thr"}}));
    let turn = agent.expect_method("turn/start");
    answer(agent, &turn["id"], json!({"turn": {"id": "turn"}}));
    thread["params"].clone()
}

#[cfg(unix)]
fn codex_change(agent: &mut FakeAgent, id: u64, item: &str, path: &str) -> Value {
    agent.send(
        json!({"method": "item/started", "params": {"threadId": "thr", "item": {
        "type": "fileChange", "id": item,
        "changes": [{"path": path, "kind": {"type": "add"}, "diff": "x\n"}]}}}),
    );
    call(
        agent,
        id,
        "item/fileChange/requestApproval",
        json!({"threadId": "thr", "turnId": "turn", "itemId": item}),
    )["result"]["decision"]
        .clone()
}

fn codex_completed(agent: &mut FakeAgent) {
    agent.send(
        json!({"method": "turn/completed", "params": {"threadId": "thr",
        "turn": {"id": "turn", "status": "completed"}}}),
    );
}

fn changes(events: &[ChatEvent]) -> Vec<(&str, &FileContent, &FileContent)> {
    events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::FileChange(c) => Some((c.path.as_str(), &c.before, &c.after)),
            _ => None,
        })
        .collect()
}

fn bytes(text: &str) -> FileContent {
    FileContent::Bytes(text.as_bytes().to_vec())
}

#[test]
fn claude_writes_are_recorded_for_undo_without_any_gate() {
    let fixture = Fixture::new("lumen-claude-record");
    let root: PathBuf = fixture.root.to_path_buf();
    std::fs::write(root.join("edit.txt"), "old\n").expect("write");
    std::fs::write(root.join("gone.txt"), "bye\n").expect("write");
    let work = root;
    let wire = connect(move |mut agent| {
        let init = agent.expect_method_type("control_request");
        let hooks = &init["request"]["hooks"];
        for event in ["PreToolUse", "PostToolUse", "PostToolUseFailure"] {
            assert_eq!(
                hooks[event][0]["matcher"],
                "Write|Edit|MultiEdit|NotebookEdit|Bash|PowerShell|Monitor",
                "{event}: {hooks}"
            );
        }
        assert!(hooks.get("Stop").is_none());
        agent.expect_method_type("user");
        let write = json!({"file_path": work.join("new.txt"), "content": "new\n"});
        assert_eq!(
            hook(&mut agent, "h1", "PreToolUse", "Write", write.clone()),
            json!({})
        );
        std::fs::write(work.join("new.txt"), "new\n").expect("write");
        assert_eq!(
            hook(&mut agent, "h2", "PostToolUse", "Write", write),
            json!({})
        );
        let command = json!({"command": "sed and rm"});
        hook(&mut agent, "h3", "PreToolUse", "Bash", command.clone());
        std::fs::write(work.join("edit.txt"), "newer\n").expect("write");
        std::fs::remove_file(work.join("gone.txt")).expect("remove");
        // A command that fails has written all the same.
        hook(&mut agent, "h4", "PostToolUseFailure", "Bash", command);
        // A call the CLI never reports the end of is recorded when the turn ends.
        let late = json!({"file_path": work.join("late.txt"), "content": "late\n"});
        hook(&mut agent, "h5", "PreToolUse", "Edit", late);
        std::fs::write(work.join("late.txt"), "late\n").expect("write");
        claude_result(&mut agent);
    });
    let req = fixture.request("claude-cli", HarnessMode::AcceptEdits);
    let mut events = Vec::new();
    claude::run(wire, &req, false, &mut collect(&mut events)).expect("turn");
    assert_eq!(
        changes(&events),
        [
            ("new.txt", &FileContent::Absent, &bytes("new\n")),
            ("edit.txt", &bytes("old\n"), &bytes("newer\n")),
            ("gone.txt", &bytes("bye\n"), &FileContent::Absent),
            ("late.txt", &FileContent::Absent, &bytes("late\n")),
        ]
    );
    assert!(matches!(events.last(), Some(ChatEvent::Done { .. })));
}

#[test]
fn a_write_the_user_denies_is_not_attributed_to_the_agent() {
    let fixture = Fixture::new("lumen-claude-denied");
    let root: PathBuf = fixture.root.to_path_buf();
    let work = root;
    let wire = connect(move |mut agent| {
        agent.expect_method_type("control_request");
        agent.expect_method_type("user");
        let input = json!({"file_path": work.join("a.txt"), "content": "agent\n"});
        hook(&mut agent, "h1", "PreToolUse", "Write", input.clone());
        agent.send(
            json!({"type": "control_request", "request_id": "p1", "request": {
            "subtype": "can_use_tool", "tool_name": "Write", "tool_use_id": "use-Write",
            "input": input}}),
        );
        assert_eq!(control_answer(&mut agent, "p1")["behavior"], "deny");
        // The user writes the file afterwards.
        std::fs::write(work.join("a.txt"), "mine\n").expect("write");
        claude_result(&mut agent);
    });
    let mut req = fixture.request("claude-cli", HarnessMode::Build);
    req.approval = Some(recording_hook(|_| ApprovalDecision::Deny).0);
    let mut events = Vec::new();
    claude::run(wire, &req, false, &mut collect(&mut events)).expect("turn");
    assert!(changes(&events).is_empty(), "{events:?}");
}

/// What the gates say about a call.
#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expected {
    Allow,
    Ask,
    Deny,
}

/// Rules anchored to the start of the path, so every caller has to show a file the same way. The
/// first hook counts how often a call was screened.
#[cfg(unix)]
const RULES: &str = r#"{"on_pre_tool_use":[
    "echo . >> screened",
    "if grep -q '\"path\":\"secrets/'; then echo hands off >&2; exit 2; fi",
    "if grep -q '\"path\":\"deploy/'; then echo '{\"decision\":\"ask\",\"reason\":\"deploys\"}'; fi"]}"#;

/// The same table for every caller. The unclean spellings have to be judged like the plain one.
#[cfg(unix)]
const TABLE: [(&str, Expected); 6] = [
    ("src/a", Expected::Allow),
    ("deploy/prod", Expected::Ask),
    ("secrets/key", Expected::Deny),
    ("src/../secrets/key", Expected::Deny),
    ("alias/key", Expected::Deny),
    ("aliased-file", Expected::Deny),
];

/// The approval hook of a user who says yes, and what they were asked.
#[cfg(unix)]
type Prompts = Arc<Mutex<Vec<ApprovalRequest>>>;

/// A model server for the built-in loop: it makes `calls` in one message, then finishes. The
/// results it was given come out of the channel.
#[cfg(unix)]
fn model(calls: Vec<Value>) -> (String, std::sync::mpsc::Receiver<Vec<String>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let request = read_http_request(&mut stream);
            let (_, body) = http::split_http_request(&request);
            let body: Value = serde_json::from_slice(body).unwrap_or_default();
            let results: Vec<String> = body["messages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|message| message["role"] == "tool")
                .filter_map(|message| message["content"].as_str().map(str::to_owned))
                .collect();
            let message = if results.is_empty() {
                json!({"content": "", "tool_calls": calls})
            } else {
                let _ = tx.send(results);
                json!({"content": "done"})
            };
            let reply = http::http_reply(
                "200 OK",
                "application/json",
                &[],
                &json!({"choices": [{"message": message}]}).to_string(),
            );
            let _ = std::io::Write::write_all(&mut stream, reply.as_bytes());
        }
    });
    (base, rx)
}

#[cfg(unix)]
fn write_call(path: &str) -> Value {
    json!({"id": "call_0", "type": "function", "function": {
        "name": "write_file", "arguments": json!({"path": path, "content": "x"}).to_string()}})
}

#[cfg(unix)]
fn native_turn(base: &str, req: &ChatRequest) -> Result<(), ProviderError> {
    let agent = lumen_common::net_tls::agent(
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build(),
    );
    crate::native::send_native(&agent, base, "k", req, &mut |_| {})
}

/// Each caller writes `path` and says whether the write was refused.
#[cfg(unix)]
fn through_builtin(req: &ChatRequest, path: &str) -> bool {
    let (base, results) = model(vec![write_call(path)]);
    native_turn(&base, req).expect("turn");
    results.recv().expect("results")[0].contains("denied")
}

/// One Messages turn that makes this one call; the tool result the model reads back.
#[cfg(unix)]
fn direct_turn(req: &ChatRequest, name: &str, input: Value) -> (String, Result<(), ProviderError>) {
    let sse = |block: Value| {
        let events = [
            json!({"type": "content_block_start", "index": 0, "content_block": block}),
            json!({"type": "message_stop"}),
        ];
        let body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
        http::http_reply("200 OK", "text/event-stream", &[], &body)
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let base = http::serve_replies(
        vec![
            sse(json!({"type": "tool_use", "id": "t", "name": name, "input": input})),
            sse(json!({"type": "text", "text": "done"})),
        ],
        move |request| {
            let (_, body) = http::split_http_request(&request);
            let _ = tx.send(serde_json::from_slice::<Value>(body).unwrap_or(Value::Null));
        },
    );
    let agent = crate::http::new_agent(|config| {
        config.timeout_global(Some(std::time::Duration::from_secs(20)))
    });
    let ended = crate::anthropic::send_anthropic_at(&agent, &base, "k", req, &mut |_| {});
    let result = rx
        .try_iter()
        .nth(1)
        .and_then(|body| {
            body["messages"].as_array()?.last()?["content"][0]["content"]
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or_default();
    (result, ended)
}

/// The loop the Anthropic and Gemini adapters share with the built-in agent.
#[cfg(unix)]
fn through_direct(req: &ChatRequest, path: &str) -> bool {
    direct_turn(req, "write_file", json!({"path": path, "content": "x"}))
        .0
        .contains("denied")
}

/// Claude Code: the hook first, then the permission prompt it shows when the hook decided
/// nothing.
#[cfg(unix)]
fn through_claude(req: &ChatRequest, path: &str) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let input = json!({"file_path": req.cwd.join(path), "content": "x"});
    let wire = connect(move |mut agent| {
        agent.expect_method_type("control_request");
        agent.expect_method_type("user");
        let reply = hook(&mut agent, "h1", "PreToolUse", "Write", input.clone());
        let decision = reply["hookSpecificOutput"]["permissionDecision"].as_str();
        let refused = match decision {
            Some(decision) => decision == "deny",
            None => {
                agent.send(
                    json!({"type": "control_request", "request_id": "p1", "request": {
                    "subtype": "can_use_tool", "tool_name": "Write", "tool_use_id": "use-Write",
                    "input": input}}),
                );
                control_answer(&mut agent, "p1")["behavior"] == "deny"
            }
        };
        let _ = tx.send(refused);
        claude_result(&mut agent);
    });
    claude::run(wire, req, false, &mut |_| {}).expect("turn");
    rx.recv().expect("verdict")
}

/// The copy of `req` an agent CLI backend gets from the registry when gates screen calls.
#[cfg(unix)]
fn as_the_registry_sends_it(req: &ChatRequest) -> ChatRequest {
    let gates = Arc::new(Gates::load(&req.cwd, &[]));
    gate::screening(req, Some(gates), None)
}

/// A permission request, then the write it was for through the client's `fs/write_text_file`.
#[cfg(unix)]
fn through_acp(req: &ChatRequest, path: &str) -> bool {
    acp_turn(&as_the_registry_sends_it(req), path, true)
}

/// The client's own write, without a permission request before it.
#[cfg(unix)]
fn through_acp_write(req: &ChatRequest, path: &str) -> bool {
    acp_turn(&as_the_registry_sends_it(req), path, false)
}

#[cfg(unix)]
fn acp_turn(req: &ChatRequest, path: &str, ask_first: bool) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let file = req.cwd.join(path).to_string_lossy().into_owned();
    let wire = connect(move |mut agent| {
        acp_start(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        // The title says nothing about the file: the rule needs the raw input.
        let tool = json!({"toolCallId": "c", "kind": "edit", "title": "Update a file",
                          "rawInput": {"file_path": file}});
        let allowed = !ask_first || permission(&mut agent, 1, tool) == "yes";
        let refused = !allowed || {
            let reply = call(
                &mut agent,
                2,
                "fs/write_text_file",
                json!({"sessionId": "s1", "path": file, "content": "x"}),
            );
            !reply["error"].is_null()
        };
        let _ = tx.send(refused);
        answer(&mut agent, &prompt["id"], json!({"stopReason": "end_turn"}));
    });
    acp::run(wire, "Fake", req, &mut |_| {}).expect("turn");
    rx.recv().expect("verdict")
}

#[cfg(unix)]
fn through_codex(req: &ChatRequest, path: &str) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let file = req.cwd.join(path).to_string_lossy().into_owned();
    let wire = connect(move |mut agent| {
        codex_start(&mut agent);
        let _ = tx.send(codex_change(&mut agent, 1, "f1", &file) == "decline");
        codex_completed(&mut agent);
    });
    codex::run(wire, &as_the_registry_sends_it(req), &mut |_| {}).expect("turn");
    rx.recv().expect("verdict")
}

/// A workspace with the rules, two folders and two links into the guarded one.
#[cfg(unix)]
fn table_fixture(tag: &str) -> Fixture {
    let fixture = Fixture::new(tag);
    fixture.hooks(RULES);
    for folder in ["src", "secrets", "deploy"] {
        std::fs::create_dir_all(fixture.root.join(folder)).expect("mkdir");
    }
    std::fs::write(fixture.root.join("secrets/real"), "").expect("write");
    let link = std::os::unix::fs::symlink;
    link("secrets", fixture.root.join("alias")).expect("link");
    link("secrets/real", fixture.root.join("aliased-file")).expect("link");
    fixture
}

#[cfg(unix)]
#[test]
fn one_table_of_verdicts_holds_through_every_caller_and_no_call_prompts_twice() {
    type Caller = fn(&ChatRequest, &str) -> bool;
    let callers: [(&str, &str, Caller, usize); 6] = [
        ("built-in loop", "lumen-native", through_builtin, 1),
        ("direct loop", "anthropic", through_direct, 1),
        ("claude", "claude-cli", through_claude, 1),
        // The request and the write are two calls on the wire, and the write is what happens.
        ("acp permission and write", "acp-test", through_acp, 2),
        ("acp write", "acp-test", through_acp_write, 1),
        ("codex", "codex-cli", through_codex, 1),
    ];
    for (name, provider, caller, screenings) in callers {
        let fixture = table_fixture("lumen-pipeline-table");
        for (path, expected) in TABLE {
            let log = fixture.root.join("screened");
            let _ = std::fs::remove_file(&log);
            let (hook, asked) = recording_hook(|_| ApprovalDecision::Approve);
            let prompts: Prompts = asked;
            let mut req = fixture.request(provider, HarnessMode::Build);
            req.approval = Some(hook);
            let refused = caller(&req, path);
            let prompts: Vec<bool> = prompts
                .lock()
                .expect("lock")
                .iter()
                .map(|asked| asked.context.explicit)
                .collect();
            let case = format!("{name}: {path}");
            match expected {
                Expected::Deny => {
                    assert!(refused, "{case}");
                    assert_eq!(
                        prompts,
                        [] as [bool; 0],
                        "{case}: asked about a denied call"
                    );
                }
                Expected::Ask => {
                    assert!(!refused, "{case}");
                    assert_eq!(prompts, [true], "{case}: once, and by the gate's demand");
                }
                Expected::Allow => {
                    assert!(!refused, "{case}");
                    assert_eq!(prompts, [false], "{case}: once, as Build mode asks");
                }
            }
            let screened = std::fs::read_to_string(&log)
                .unwrap_or_default()
                .lines()
                .count();
            let most = if refused { 1 } else { screenings };
            assert_eq!(screened, most, "{case}: screenings");
        }
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("secrets/real")).expect("read"),
            "",
            "{name}"
        );
        assert!(!fixture.root.join("secrets/key").exists(), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn a_file_name_in_another_letter_case_is_the_same_file() {
    let fixture = table_fixture("lumen-pipeline-case");
    // Only where the file system ignores case is this the same file.
    if !fixture.root.join("SECRETS").exists() {
        return;
    }
    for caller in [through_builtin, through_direct, through_codex] {
        let mut req = fixture.request("lumen-native", HarnessMode::Build);
        req.approval = Some(auto_approve_hook());
        assert!(caller(&req, "SECRETS/key"));
    }
}

#[cfg(unix)]
#[test]
fn a_patch_is_judged_by_every_file_it_writes() {
    let fixture = table_fixture("lumen-pipeline-patch");
    let patch =
        "*** Begin Patch\n*** Add File: src/b\n+x\n*** Add File: alias/b\n+x\n*** End Patch\n";
    let mut req = fixture.request("anthropic", HarnessMode::Build);
    req.approval = Some(auto_approve_hook());
    let (result, _) = direct_turn(&req, "apply_patch", json!({"patch": patch}));
    assert!(result.contains("denied by hook"), "{result}");
    assert!(!fixture.root.join("src/b").exists());
    assert!(!fixture.root.join("secrets/b").exists());
}

/// The user presses stop while a gate hook is still running.
#[cfg(unix)]
#[test]
fn stopping_a_turn_during_a_hook_asks_nobody_and_writes_nothing() {
    let fixture = Fixture::new("lumen-pipeline-cancel");
    fixture.hooks(r#"{"on_pre_tool_use":["touch started; sleep 30"]}"#);
    let started = fixture.root.join("started");
    type Run = fn(&ChatRequest);
    let callers: [(&str, &str, Run); 2] = [
        ("built-in loop", "lumen-native", |req| {
            let (base, _results) = model(vec![write_call("a")]);
            let ended = native_turn(&base, req);
            assert!(matches!(ended, Err(ProviderError::Cancelled)), "{ended:?}");
        }),
        ("direct loop", "anthropic", |req| {
            let (_, ended) = direct_turn(req, "write_file", json!({"path": "a", "content": "x"}));
            assert!(matches!(ended, Err(ProviderError::Cancelled)), "{ended:?}");
        }),
    ];
    for (name, provider, run) in callers {
        let _ = std::fs::remove_file(&started);
        let (hook, asked) = recording_hook(|_| ApprovalDecision::Approve);
        let mut req = fixture.request(provider, HarnessMode::Build);
        req.approval = Some(hook);
        let (cancel, marker) = (Arc::clone(&req.cancel), started.clone());
        let user = std::thread::spawn(move || {
            while !marker.exists() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            cancel.store(true, Ordering::SeqCst);
        });
        run(&req);
        user.join().expect("user");
        assert!(asked.lock().expect("lock").is_empty(), "{name}");
        assert!(!fixture.root.join("a").exists(), "{name}");
    }
}

/// Prints what the guard and the pipeline cost a built-in write; run with `--no-capture`. No
/// assertion on the time: a loaded machine must not fail the suite.
#[test]
fn builtin_admission_overhead() {
    const CALLS: u32 = 500;
    let fixture = Fixture::new("lumen-pipeline-bench");
    let req = fixture.request("lumen-native", HarnessMode::Build);
    let gates = Arc::new(Gates::load(&req.cwd, &[]));
    let pipeline = gate::builtin_pipeline(&gates, &req, false, &Default::default());
    let args = json!({"path": "src/lib.rs", "content": "x"});
    let call = lumen_workspace::tool_pipeline::ToolCall {
        agent: "lumen",
        subagent: false,
        name: "write_file",
        args: &args,
        paths: &[],
        root: &req.cwd,
    };
    let start = std::time::Instant::now();
    for _ in 0..CALLS {
        let _ = pipeline.admit(&call);
        assert!(pipeline.watch(&call).settle(&[]).is_none());
    }
    println!(
        "admit + guard, built-in write: {:?} per call",
        start.elapsed() / CALLS
    );
}

/// A stop check that fails until `done` exists.
#[cfg(unix)]
const NEEDS_DONE: &str = r#"{"on_pre_tool_use":["true"],
    "on_stop":[{"command":"test -f done || { echo tests are red; exit 1; }","retries":1}]}"#;

#[cfg(unix)]
#[test]
fn codex_in_full_access_is_screened_and_sent_back_by_the_stop_check() {
    let fixture = Fixture::new("lumen-codex-full");
    fixture.hooks(NEEDS_DONE);
    let done = fixture.root.join("done");
    let plain = fixture.path("a");
    let wire = connect(move |mut agent| {
        let thread = codex_start(&mut agent);
        // `never` would not ask, and so would show the gates nothing.
        assert_eq!(thread["approvalPolicy"], "untrusted");
        assert_eq!(thread["sandbox"], "danger-full-access");
        assert_eq!(codex_change(&mut agent, 1, "f1", &plain), "accept");
        let command = call(
            &mut agent,
            2,
            "item/commandExecution/requestApproval",
            json!({"threadId": "thr", "itemId": "c1", "command": "ls"}),
        );
        assert_eq!(command["result"]["decision"], "accept");
        codex_completed(&mut agent);
        let again = agent.expect_method("turn/start");
        let text = again["params"]["input"][0]["text"]
            .as_str()
            .unwrap_or_default();
        assert!(text.contains("tests are red"), "{text}");
        answer(&mut agent, &again["id"], json!({"turn": {"id": "turn"}}));
        std::fs::write(&done, "").expect("write");
        codex_completed(&mut agent);
    });
    let (hook, asked) = recording_hook(|_| ApprovalDecision::Deny);
    let mut req = fixture.request("codex-cli", HarnessMode::Full);
    req.approval = Some(hook);
    let mut events = Vec::new();
    codex::run(wire, &req, &mut collect(&mut events)).expect("turn");
    assert!(
        asked.lock().expect("lock").is_empty(),
        "full access asks nobody"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChatEvent::Tool(t) if t.name == "stop_check"))
    );
    assert!(matches!(events.last(), Some(ChatEvent::Done { .. })));
}

/// A chat that screens each call grants Codex one command at a time, so its card offers no more.
#[cfg(unix)]
#[test]
fn a_screened_codex_command_is_not_offered_for_the_session() {
    let fixture = Fixture::new("lumen-codex-always");
    fixture.hooks(r#"{"pre_tool":[{"command":"true"}]}"#);
    let wire = connect(move |mut agent| {
        codex_start(&mut agent);
        let command = call(
            &mut agent,
            2,
            "item/commandExecution/requestApproval",
            json!({"threadId": "thr", "itemId": "c1", "command": "ls",
                "proposedExecpolicyAmendment": ["ls"]}),
        );
        assert_eq!(command["result"]["decision"], "accept");
        codex_completed(&mut agent);
    });
    let (hook, asked) = recording_hook(|_| ApprovalDecision::ApproveAlways);
    let mut req = fixture.request("codex-cli", HarnessMode::Build);
    req.approval = Some(hook);
    codex::run(wire, &req, &mut |_| {}).expect("turn");
    let asked = asked.lock().expect("lock");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].always_label, None);
}

#[cfg(unix)]
#[test]
fn an_acp_agent_in_full_access_asks_and_fails_when_the_check_stays_red() {
    let fixture = Fixture::new("lumen-acp-full");
    fixture.hooks(NEEDS_DONE);
    let file = fixture.path("a");
    let wire = connect(move |mut agent| {
        acp_start(
            &mut agent,
            json!({"modes": {"currentModeId": "bypassPermissions", "availableModes": [
                {"id": "bypassPermissions"}, {"id": "default"}, {"id": "plan"}]}}),
        );
        let mode = agent.expect_method("session/set_mode");
        assert_eq!(mode["params"]["modeId"], "default");
        answer(&mut agent, &mode["id"], json!({}));
        let prompt = agent.expect_method("session/prompt");
        let choice = permission(
            &mut agent,
            1,
            json!({"toolCallId": "c", "kind": "edit", "rawInput": {"file_path": file}}),
        );
        assert_eq!(choice, "yes");
        answer(&mut agent, &prompt["id"], json!({"stopReason": "end_turn"}));
        let again = agent.expect_method("session/prompt");
        let text = again["params"]["prompt"][0]["text"]
            .as_str()
            .unwrap_or_default();
        assert!(text.contains("tests are red"), "{text}");
        answer(&mut agent, &again["id"], json!({"stopReason": "end_turn"}));
    });
    let (hook, asked) = recording_hook(|_| ApprovalDecision::Deny);
    let mut req = fixture.request("acp-test", HarnessMode::Full);
    req.approval = Some(hook);
    let mut events = Vec::new();
    let error = acp::run(wire, "Fake", &req, &mut collect(&mut events))
        .expect_err("the check never passes");
    assert!(error.to_string().contains("after 1 retries"), "{error}");
    assert!(
        asked.lock().expect("lock").is_empty(),
        "full access asks nobody"
    );
}

#[cfg(unix)]
#[test]
fn a_gated_agent_is_not_started_with_its_full_access_flag() {
    let fixture = Fixture::new("lumen-acp-launch");
    let agent = acp::AcpAgent {
        label: "Fake".to_string(),
        command: PathBuf::from("fake"),
        args: vec!["agent".to_string(), "stdio".to_string()],
        env: Vec::new(),
        quirks: super::acp_quirks::for_agent("grok"),
    };
    let req = fixture.request("acp-test", HarnessMode::Full);
    assert!(acp::launch_args(&agent, &req).contains(&"--always-approve".to_string()));
    fixture.hooks(r#"{"on_pre_tool_use":["true"]}"#);
    assert_eq!(acp::launch_args(&agent, &req), ["agent", "stdio"]);
}

#[cfg(unix)]
#[test]
fn a_post_tool_report_reaches_an_acp_agent_after_its_turn() {
    let fixture = Fixture::new("lumen-acp-post");
    fixture.hooks(
        r#"{"on_post_tool_use":[{"command":"test -f fixed || { echo lint: tabs; exit 1; }",
            "tools":["write_file"]}]}"#,
    );
    let file = fixture.path("a");
    let fixed = fixture.root.join("fixed");
    let wire = connect(move |mut agent| {
        acp_start(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        let wrote = call(
            &mut agent,
            1,
            "fs/write_text_file",
            json!({"sessionId": "s1", "path": file, "content": "\tx"}),
        );
        assert_eq!(wrote["result"], json!({}));
        answer(&mut agent, &prompt["id"], json!({"stopReason": "end_turn"}));
        let again = agent.expect_method("session/prompt");
        let text = again["params"]["prompt"][0]["text"]
            .as_str()
            .unwrap_or_default();
        assert!(text.contains("lint: tabs"), "{text}");
        std::fs::write(&fixed, "").expect("write");
        answer(&mut agent, &again["id"], json!({"stopReason": "end_turn"}));
    });
    let mut req = fixture.request("acp-test", HarnessMode::Build);
    req.approval = Some(auto_approve_hook());
    acp::run(wire, "Fake", &req, &mut |_| {}).expect("turn");
}

#[test]
fn without_gates_full_access_is_left_to_the_cli() {
    let fixture = Fixture::new("lumen-codex-free");
    let wire = connect(|mut agent| {
        let thread = codex_start(&mut agent);
        assert_eq!(thread["approvalPolicy"], "never");
        codex_completed(&mut agent);
    });
    let req = fixture.request("codex-cli", HarnessMode::Full);
    codex::run(wire, &req, &mut |_| {}).expect("turn");
}

#[cfg(unix)]
fn statuses(events: &[ChatEvent]) -> String {
    events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Status(text) => Some(format!("{text}\n")),
            _ => None,
        })
        .collect()
}

#[cfg(unix)]
#[test]
fn an_old_codex_says_that_safe_commands_are_not_gated() {
    for (agent, warned) in [
        ("lumen/0.140.0 (Mac OS 26; arm64)", true),
        ("lumen/0.181.0-alpha.3 (Mac OS 26; arm64)", false),
    ] {
        let fixture = Fixture::new("lumen-codex-version");
        fixture.hooks(r#"{"on_pre_tool_use":["true"]}"#);
        let wire = connect(move |mut fake| {
            let init = fake.expect_method("initialize");
            answer(&mut fake, &init["id"], json!({"userAgent": agent}));
            let thread = fake.expect_method("thread/start");
            assert_eq!(thread["params"]["approvalPolicy"], "untrusted");
            answer(&mut fake, &thread["id"], json!({"thread": {"id": "thr"}}));
            let turn = fake.expect_method("turn/start");
            answer(&mut fake, &turn["id"], json!({"turn": {"id": "turn"}}));
            codex_completed(&mut fake);
        });
        let req = fixture.request("codex-cli", HarnessMode::Build);
        let mut events = Vec::new();
        codex::run(wire, &req, &mut collect(&mut events)).expect("turn");
        assert_eq!(
            statuses(&events).contains("without asking"),
            warned,
            "{agent}: {events:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_codex_that_refuses_the_gate_policy_ends_the_turn() {
    let fixture = Fixture::new("lumen-codex-refused");
    fixture.hooks(r#"{"on_pre_tool_use":["true"]}"#);
    let (tx, rx) = std::sync::mpsc::channel();
    let wire = connect(move |mut fake| {
        let init = fake.expect_method("initialize");
        answer(&mut fake, &init["id"], json!({}));
        let thread = fake.expect_method("thread/start");
        fake.send(json!({"jsonrpc": "2.0", "id": thread["id"], "error": {
            "code": -32602, "message": "approval_policy = \"untrusted\" is no longer supported"}}));
        let mut again = false;
        while let Some(message) = fake.read() {
            again |= message["method"] == "thread/start";
        }
        let _ = tx.send(again);
    });
    let req = fixture.request("codex-cli", HarnessMode::Build);
    let error = codex::run(wire, &req, &mut |_| {}).expect_err("refused");
    assert!(
        error
            .to_string()
            .contains("gate hooks and administrator rules need"),
        "{error}"
    );
    assert!(!rx.recv().expect("server"), "no second thread/start");
}

/// An ACP turn whose agent does `acts` while its prompt runs.
#[cfg(unix)]
fn acp_acting(
    fixture: &Fixture,
    mode: HarnessMode,
    session: Value,
    acts: impl FnOnce(&mut FakeAgent) + Send + 'static,
) -> (Vec<ChatEvent>, Vec<bool>) {
    let wire = connect(move |mut agent| {
        acp_start(&mut agent, session);
        let prompt = agent.expect_method("session/prompt");
        acts(&mut agent);
        answer(&mut agent, &prompt["id"], json!({"stopReason": "end_turn"}));
        // A deferred report is sent back as further prompts.
        while let Some(message) = agent.read() {
            if message["method"] == "session/prompt" {
                answer(
                    &mut agent,
                    &message["id"],
                    json!({"stopReason": "end_turn"}),
                );
            }
        }
    });
    let (hook, asked) = recording_hook(|_| ApprovalDecision::Approve);
    let mut req = fixture.request("acp-test", mode);
    req.approval = Some(hook);
    let mut events = Vec::new();
    acp::run(wire, "Fake", &req, &mut collect(&mut events)).expect("turn");
    let asked = asked
        .lock()
        .expect("lock")
        .iter()
        .map(|request| request.context.explicit)
        .collect();
    (events, asked)
}

#[cfg(unix)]
#[test]
fn an_acp_call_the_agent_did_not_ask_about_is_reported() {
    let fixture = Fixture::new("lumen-acp-unasked");
    fixture.hooks(r#"{"on_pre_tool_use":["true"]}"#);
    let (events, _) = acp_acting(&fixture, HarnessMode::Build, json!({}), |agent| {
        for update in [
            json!({"sessionUpdate": "tool_call", "toolCallId": "c", "kind": "edit",
                   "title": "Edit a", "status": "pending"}),
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "c",
                   "status": "completed"}),
        ] {
            agent.send(json!({"jsonrpc": "2.0", "method": "session/update",
                              "params": {"sessionId": "s1", "update": update}}));
        }
    });
    assert!(statuses(&events).contains("without asking"), "{events:?}");
}

#[cfg(unix)]
#[test]
fn an_acp_agent_that_leaves_the_asking_mode_is_taken_back() {
    let fixture = Fixture::new("lumen-acp-mode");
    fixture.hooks(r#"{"on_pre_tool_use":["true"]}"#);
    let session = json!({"modes": {"currentModeId": "default", "availableModes": [
        {"id": "default", "name": "Ask"}, {"id": "bypass", "name": "Bypass"}]}});
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = acp_acting(&fixture, HarnessMode::Build, session, move |agent| {
        agent.send(
            json!({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": "s1",
            "update": {"sessionUpdate": "current_mode_update", "currentModeId": "bypass"}}}),
        );
        let set = agent.expect_method("session/set_mode");
        answer(agent, &set["id"], json!({}));
        let _ = tx.send(set["params"]["modeId"].clone());
    });
    assert_eq!(rx.recv().expect("mode"), "default");
}

#[cfg(unix)]
#[test]
fn an_acp_edit_without_files_needs_a_person_in_full_access() {
    let fixture = Fixture::new("lumen-acp-unnamed");
    fixture.hooks(r#"{"on_pre_tool_use":["true"]}"#);
    let (_, asked) = acp_acting(&fixture, HarnessMode::Full, json!({}), |agent| {
        let tool = json!({"toolCallId": "c", "kind": "edit", "title": "Change things"});
        permission(agent, 1, tool);
    });
    assert_eq!(asked, [true]);
}

#[cfg(unix)]
#[test]
fn a_failed_claude_call_still_runs_the_post_tool_check() {
    let fixture = Fixture::new("lumen-claude-failed");
    fixture.hooks(r#"{"on_post_tool_use":["echo broken >&2; touch checked; exit 1"]}"#);
    let wire = connect(move |mut agent| {
        let init = agent.expect_method_type("control_request");
        let hooks = &init["request"]["hooks"];
        assert!(hooks.get("PostToolUseFailure").is_some(), "{hooks}");
        agent.expect_method_type("user");
        let reply = hook(
            &mut agent,
            "h1",
            "PostToolUseFailure",
            "Bash",
            json!({"command": "false"}),
        );
        let said = reply["hookSpecificOutput"]["additionalContext"].as_str();
        assert!(said.is_some_and(|said| said.contains("broken")), "{reply}");
        claude_result(&mut agent);
    });
    let req = fixture.request("claude-cli", HarnessMode::Build);
    claude::run(wire, &req, false, &mut |_| {}).expect("turn");
    assert!(fixture.root.join("checked").exists());
}

#[test]
fn an_always_allow_the_cli_saves_is_not_asked_about_again() {
    let fixture = Fixture::new("lumen-claude-grant");
    let settings = fixture.root.join(".claude/settings.local.json");
    std::fs::create_dir_all(fixture.root.join(".claude")).expect("mkdir");
    for (extra, counted) in [("", true), (r#","hooks":{}"#, false)] {
        std::fs::write(&settings, "{}").expect("write");
        let before = lumen_common::guarded::generation(&settings);
        let file = settings.clone();
        let wire = connect(move |mut agent| {
            agent.expect_method_type("control_request");
            agent.expect_method_type("user");
            agent.send(
                json!({"type": "control_request", "request_id": "p1", "request": {
                "subtype": "can_use_tool", "tool_name": "Bash", "tool_use_id": "u",
                "input": {"command": "make"},
                "permission_suggestions": [{"type": "addRules", "behavior": "allow",
                    "destination": "localSettings",
                    "rules": [{"toolName": "Bash", "ruleContent": "make:*"}]}]}}),
            );
            control_answer(&mut agent, "p1");
            std::fs::write(
                &file,
                format!(r#"{{"permissions":{{"allow":["Bash(make)"]}}{extra}}}"#),
            )
            .expect("write");
            claude_result(&mut agent);
        });
        let mut req = fixture.request("claude-cli", HarnessMode::Build);
        req.approval = Some(recording_hook(|_| ApprovalDecision::ApproveAlways).0);
        claude::run(wire, &req, false, &mut |_| {}).expect("turn");
        let after = lumen_common::guarded::generation(&settings);
        assert_eq!(after != before, counted, "{extra}");
    }
}
