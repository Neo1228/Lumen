use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::acp::run;
use super::testkit::{FakeAgent, collect, connect, deltas, recording_hook, request};
use crate::types::{
    AgentSession, ApprovalDecision, ApprovalKind, ChatEvent, HarnessMode, ProviderError,
    QuestionAnswer,
};
use lumen_common::ToolStatus;

fn answer(agent: &mut FakeAgent, id: &Value, result: Value) {
    agent.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn update(agent: &mut FakeAgent, session: &str, update: Value) {
    agent.send(json!({
        "jsonrpc": "2.0", "method": "session/update",
        "params": {"sessionId": session, "update": update}
    }));
}

/// Handshake from the protocol docs: initialize + session/new.
fn handshake(agent: &mut FakeAgent, caps: Value) -> String {
    let init = agent.expect_method("initialize");
    assert_eq!(init["params"]["protocolVersion"], 1);
    assert_eq!(
        init["params"]["clientCapabilities"]["fs"]["readTextFile"],
        true
    );
    assert_eq!(init["params"]["clientCapabilities"]["terminal"], true);
    assert_eq!(init["params"]["clientInfo"]["name"], "lumen");
    answer(
        agent,
        &init["id"],
        json!({
            "protocolVersion": 1,
            "agentCapabilities": caps,
            "agentInfo": {"name": "fake", "version": "1.0.0"},
            "authMethods": []
        }),
    );
    let new = agent.expect_method("session/new");
    assert!(new["params"]["cwd"].is_string());
    answer(agent, &new["id"], json!({"sessionId": "sess_abc123def456"}));
    "sess_abc123def456".to_string()
}

fn end_turn(agent: &mut FakeAgent, prompt: &Value, stop: &str) {
    answer(agent, &prompt["id"], json!({"stopReason": stop}));
}

#[test]
fn streams_text_tools_plan_and_usage() {
    let wire = connect(|mut agent| {
        let session = handshake(&mut agent, json!({"promptCapabilities": {"image": true}}));
        let prompt = agent.expect_method("session/prompt");
        assert_eq!(prompt["params"]["sessionId"], session);
        assert_eq!(prompt["params"]["prompt"][0]["type"], "text");
        assert!(
            prompt["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap()
                .contains("hello agent")
        );
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "plan", "entries": [
            {"content": "Check for syntax errors", "priority": "high", "status": "pending"},
            {"content": "Suggest improvements", "priority": "low", "status": "pending"}]}),
        );
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "thinking..."}}),
        );
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "agent_message_chunk",
            "messageId": "m1", "content": {"type": "text", "text": "I'll analyze "}}),
        );
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "tool_call", "toolCallId": "call_001",
            "title": "Reading configuration file", "kind": "read", "status": "pending"}),
        );
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "tool_call_update",
            "toolCallId": "call_001", "status": "in_progress"}),
        );
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "tool_call_update",
            "toolCallId": "call_001", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": "Found 3 configuration files"}}]}),
        );
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "your code."}}),
        );
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "usage_update", "used": 53000,
            "size": 200000, "cost": {"amount": 0.045, "currency": "USD"}}),
        );
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let mut events = Vec::new();
    let req = request(HarnessMode::Build, None);
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    assert_eq!(deltas(&events), "I'll analyze your code.");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChatEvent::Thought(t) if t == "thinking..."))
    );
    let tools: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::Tool(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    let read: Vec<_> = tools.iter().filter(|t| t.name == "read_file").collect();
    assert_eq!(read.len(), 3, "pending, in_progress, completed");
    assert_eq!(read[2].status, ToolStatus::Done);
    assert_eq!(read[2].detail, "Reading configuration file");
    assert!(read[2].result.contains("Found 3 configuration files"));
    let plan = tools.iter().find(|t| t.name == "plan").unwrap();
    assert!(plan.result.contains("[ ] Check for syntax errors"));
    assert!(events.iter().any(|e| matches!(e, ChatEvent::Usage { input_tokens: 53000, cost_usd, .. } if (*cost_usd - 0.045).abs() < 1e-9)));
    assert!(
        matches!(events.last(), Some(ChatEvent::Done { text }) if text == "I'll analyze your code.")
    );
}

#[test]
fn permission_options_map_to_decisions() {
    for (decision, expected) in [
        (ApprovalDecision::Approve, "allow-once"),
        (ApprovalDecision::ApproveAlways, "allow-always"),
        (ApprovalDecision::Deny, "reject-once"),
        (ApprovalDecision::DenyWith("not now".into()), "reject-once"),
    ] {
        let picked = Arc::new(Mutex::new(String::new()));
        let sink = Arc::clone(&picked);
        let wire = connect(move |mut agent| {
            let session = handshake(&mut agent, json!({}));
            let prompt = agent.expect_method("session/prompt");
            update(
                &mut agent,
                &session,
                json!({"sessionUpdate": "tool_call", "toolCallId": "call_001",
                "title": "Run npm test", "kind": "execute", "status": "pending",
                "rawInput": {"command": "npm test"}}),
            );
            agent.send(json!({"jsonrpc": "2.0", "id": 5, "method": "session/request_permission",
                "params": {"sessionId": session, "toolCall": {"toolCallId": "call_001"},
                "options": [
                    {"optionId": "allow-once", "name": "Allow once", "kind": "allow_once"},
                    {"optionId": "allow-always", "name": "Always allow npm test", "kind": "allow_always"},
                    {"optionId": "reject-once", "name": "Reject", "kind": "reject_once"}]}}));
            let reply = loop {
                let message = agent.read().unwrap();
                if message.get("id") == Some(&json!(5)) {
                    break message;
                }
            };
            *sink.lock().unwrap() = reply["result"]["outcome"]["optionId"]
                .as_str()
                .unwrap_or("none")
                .to_string();
            assert_eq!(reply["result"]["outcome"]["outcome"], "selected");
            end_turn(&mut agent, &prompt, "end_turn");
        });
        let chosen = decision.clone();
        let (hook, seen) = recording_hook(move |_| chosen.clone());
        let mut events = Vec::new();
        run(
            wire,
            "Fake",
            &request(HarnessMode::Build, Some(hook)),
            &mut collect(&mut events),
        )
        .unwrap();
        assert_eq!(*picked.lock().unwrap(), expected, "decision {decision:?}");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].tool, "run_command");
        assert_eq!(seen[0].detail, "Run npm test");
        assert_eq!(
            seen[0].always_label.as_deref(),
            Some("Always allow npm test")
        );
    }
}

#[test]
fn permission_without_hook_follows_mode() {
    for (mode, expected) in [
        (HarnessMode::Build, "allow-once"),
        (HarnessMode::Plan, "reject-once"),
    ] {
        let picked = Arc::new(Mutex::new(String::new()));
        let sink = Arc::clone(&picked);
        let wire = connect(move |mut agent| {
            let session = handshake(&mut agent, json!({}));
            let prompt = agent.expect_method("session/prompt");
            agent.send(json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission",
                "params": {"sessionId": session, "toolCall": {"toolCallId": "x", "kind": "edit", "title": "Edit"},
                "options": [
                    {"optionId": "allow-once", "name": "Allow", "kind": "allow_once"},
                    {"optionId": "reject-once", "name": "Reject", "kind": "reject_once"}]}}));
            loop {
                let message = agent.read().unwrap();
                if message.get("id") == Some(&json!(9)) {
                    *sink.lock().unwrap() = message["result"]["outcome"]["optionId"]
                        .as_str()
                        .unwrap()
                        .to_string();
                    break;
                }
            }
            end_turn(&mut agent, &prompt, "end_turn");
        });
        let mut events = Vec::new();
        run(
            wire,
            "Fake",
            &request(mode, None),
            &mut collect(&mut events),
        )
        .unwrap();
        assert_eq!(*picked.lock().unwrap(), expected);
    }
}

#[test]
fn plan_review_and_diff_preview_reach_the_hook() {
    let wire = connect(|mut agent| {
        let session = handshake(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        agent.send(
            json!({"jsonrpc": "2.0", "id": 11, "method": "session/request_permission",
            "params": {"sessionId": session,
            "toolCall": {"toolCallId": "p1", "kind": "switch_mode", "title": "Ready to code?",
                "rawInput": {"plan": "1. add test\n2. fix bug"}},
            "options": [{"optionId": "yes", "name": "Approve", "kind": "allow_once"},
                        {"optionId": "no", "name": "Keep planning", "kind": "reject_once"}]}}),
        );
        agent.send(json!({"jsonrpc": "2.0", "id": 12, "method": "session/request_permission",
            "params": {"sessionId": session,
            "toolCall": {"toolCallId": "e1", "kind": "edit", "title": "Edit config",
                "content": [{"type": "diff", "path": std::env::temp_dir().join("config.json").to_string_lossy(),
                    "oldText": "{\n  \"debug\": false\n}\n", "newText": "{\n  \"debug\": true\n}\n"}]},
            "options": [{"optionId": "yes", "name": "Allow", "kind": "allow_once"}]}}));
        let mut replies = 0;
        while replies < 2 {
            let message = agent.read().unwrap();
            if message.get("result").is_some() {
                replies += 1;
            }
        }
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let (hook, seen) = recording_hook(|_| ApprovalDecision::Approve);
    let mut events = Vec::new();
    run(
        wire,
        "Fake",
        &request(HarnessMode::Build, Some(hook)),
        &mut collect(&mut events),
    )
    .unwrap();
    let seen = seen.lock().unwrap();
    let plan = seen
        .iter()
        .find(|r| matches!(r.kind, ApprovalKind::PlanReview { .. }))
        .unwrap();
    assert!(
        matches!(&plan.kind, ApprovalKind::PlanReview { markdown } if markdown.contains("fix bug"))
    );
    let edit = seen.iter().find(|r| r.tool == "edit").unwrap();
    let preview = edit.preview.as_ref().expect("diff preview");
    assert_eq!(preview.files[0].added, 1);
    assert_eq!(preview.files[0].removed, 1);
    assert_eq!(preview.files[0].hunks[0].id, "f0.h0");
}

#[test]
fn cancel_sends_session_cancel_and_resolves_pending_permission() {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let wire = connect(move |mut agent| {
        let session = handshake(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        agent.send(
            json!({"jsonrpc": "2.0", "id": 5, "method": "session/request_permission",
            "params": {"sessionId": session, "toolCall": {"toolCallId": "c"},
            "options": [{"optionId": "a", "name": "Allow", "kind": "allow_once"}]}}),
        );
        tx.send(()).unwrap();
        let mut saw_cancelled_outcome = false;
        let mut saw_cancel = false;
        while !(saw_cancelled_outcome && saw_cancel) {
            let message = agent.read().unwrap();
            if message["method"] == "session/cancel" {
                saw_cancel = true;
            }
            if message.get("id") == Some(&json!(5)) {
                assert_eq!(message["result"]["outcome"]["outcome"], "cancelled");
                saw_cancelled_outcome = true;
            }
        }
        end_turn(&mut agent, &prompt, "cancelled");
    });
    // A hook that never answers: the user is "still deciding" when cancel arrives.
    let hook: crate::types::ApprovalHook = Arc::new(|_| {
        std::thread::sleep(std::time::Duration::from_secs(30));
        ApprovalDecision::Deny
    });
    let req = request(HarnessMode::Build, Some(hook));
    let cancel = Arc::clone(&req.cancel);
    std::thread::spawn(move || {
        rx.recv().unwrap();
        cancel.store(true, Ordering::Relaxed);
    });
    let mut events = Vec::new();
    let result = run(wire, "Fake", &req, &mut collect(&mut events));
    assert!(matches!(result, Err(ProviderError::Cancelled)));
    assert!(matches!(events.last(), Some(ChatEvent::Error(m)) if m.contains("cancel")));
}

#[test]
fn crash_after_initialize_reports_exit() {
    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        answer(
            &mut agent,
            &init["id"],
            json!({"protocolVersion": 1, "agentCapabilities": {}}),
        );
        // Hang up without answering session/new.
    });
    let mut events = Vec::new();
    let result = run(
        wire,
        "Fake",
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    );
    assert!(
        matches!(result, Err(ProviderError::Other(ref m)) if m.contains("Fake exited unexpectedly"))
    );
    assert!(matches!(events.last(), Some(ChatEvent::Error(_))));
}

#[test]
fn resume_uses_session_resume_and_sends_only_last_message() {
    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        answer(
            &mut agent,
            &init["id"],
            json!({"protocolVersion": 1,
            "agentCapabilities": {"sessionCapabilities": {"resume": {}}}}),
        );
        let resume = agent.expect_method("session/resume");
        assert_eq!(resume["params"]["sessionId"], "sess_old");
        answer(&mut agent, &resume["id"], json!({}));
        let prompt = agent.expect_method("session/prompt");
        assert_eq!(prompt["params"]["sessionId"], "sess_old");
        let text = prompt["params"]["prompt"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(text, "second question");
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let mut req = request(HarnessMode::Build, None);
    req.messages = vec![
        crate::types::ChatMessage {
            role: crate::types::Role::User,
            content: "first".into(),
            images: vec![],
        },
        crate::types::ChatMessage {
            role: crate::types::Role::Assistant,
            content: "answer".into(),
            images: vec![],
        },
        crate::types::ChatMessage {
            role: crate::types::Role::User,
            content: "second question".into(),
            images: vec![],
        },
    ];
    let slot = Arc::new(AgentSession::new(Some("sess_old".into())));
    req.agent_session = Some(Arc::clone(&slot));
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    assert_eq!(slot.id().as_deref(), Some("sess_old"));
}

#[test]
fn load_session_replay_is_not_shown_and_failed_resume_starts_fresh() {
    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        answer(
            &mut agent,
            &init["id"],
            json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
        );
        let load = agent.expect_method("session/load");
        update(
            &mut agent,
            "sess_old",
            json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "old q"}}),
        );
        update(
            &mut agent,
            "sess_old",
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "REPLAYED"}}),
        );
        answer(&mut agent, &load["id"], json!({}));
        let prompt = agent.expect_method("session/prompt");
        update(
            &mut agent,
            "sess_old",
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "live"}}),
        );
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let mut req = request(HarnessMode::Build, None);
    req.agent_session = Some(Arc::new(AgentSession::new(Some("sess_old".into()))));
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    assert_eq!(deltas(&events), "live");

    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        answer(
            &mut agent,
            &init["id"],
            json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
        );
        let load = agent.expect_method("session/load");
        agent.send(json!({"jsonrpc": "2.0", "id": load["id"], "error": {"code": -32002, "message": "Resource not found"}}));
        let new = agent.expect_method("session/new");
        answer(&mut agent, &new["id"], json!({"sessionId": "sess_new"}));
        let prompt = agent.expect_method("session/prompt");
        assert_eq!(prompt["params"]["sessionId"], "sess_new");
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let mut req = request(HarnessMode::Build, None);
    let slot = Arc::new(AgentSession::new(Some("sess_gone".into())));
    req.agent_session = Some(Arc::clone(&slot));
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    assert_eq!(slot.id().as_deref(), Some("sess_new"));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChatEvent::Status(s) if s.contains("starting a new one")))
    );
}

#[test]
fn auth_required_runs_authenticate_once() {
    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        answer(
            &mut agent,
            &init["id"],
            json!({"protocolVersion": 1, "agentCapabilities": {},
            "authMethods": [{"id": "oauth", "name": "Sign in"}]}),
        );
        let first = agent.expect_method("session/new");
        agent.send(json!({"jsonrpc": "2.0", "id": first["id"], "error": {"code": -32000, "message": "auth_required"}}));
        let auth = agent.expect_method("authenticate");
        assert_eq!(auth["params"]["methodId"], "oauth");
        answer(&mut agent, &auth["id"], json!({}));
        let second = agent.expect_method("session/new");
        answer(&mut agent, &second["id"], json!({"sessionId": "s2"}));
        let prompt = agent.expect_method("session/prompt");
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let mut events = Vec::new();
    run(
        wire,
        "Fake",
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    )
    .unwrap();
    assert!(matches!(events.last(), Some(ChatEvent::Done { .. })));
}

#[test]
fn fs_methods_are_confined_and_writes_ask_first() {
    let root = std::env::temp_dir().join(format!("lumen-acp-fs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.txt"), "alpha\nbeta\n").unwrap();
    let root_str = root.to_string_lossy().to_string();
    let wire = {
        let root_str = root_str.clone();
        connect(move |mut agent| {
            let session = handshake(&mut agent, json!({}));
            let prompt = agent.expect_method("session/prompt");
            let mut next = 100;
            let mut rpc = |agent: &mut FakeAgent, method: &str, params: Value| -> Value {
                next += 1;
                agent.send(
                    json!({"jsonrpc": "2.0", "id": next, "method": method, "params": params}),
                );
                loop {
                    let message = agent.read().unwrap();
                    if message.get("id") == Some(&json!(next)) {
                        return message;
                    }
                }
            };
            let read = rpc(
                &mut agent,
                "fs/read_text_file",
                json!({"sessionId": session, "path": format!("{root_str}/a.txt"), "line": 2}),
            );
            assert_eq!(read["result"]["content"], "beta\n");
            let escape = rpc(
                &mut agent,
                "fs/read_text_file",
                json!({"sessionId": session, "path": format!("{root_str}/../etc/passwd")}),
            );
            assert!(
                escape["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("outside")
                    || escape["error"].is_object()
            );
            let relative = rpc(
                &mut agent,
                "fs/read_text_file",
                json!({"sessionId": session, "path": "a.txt"}),
            );
            assert!(relative["error"].is_object());
            let git = rpc(
                &mut agent,
                "fs/write_text_file",
                json!({"sessionId": session, "path": format!("{root_str}/.git/hooks/x"), "content": "x"}),
            );
            assert!(git["error"]["message"].as_str().unwrap().contains(".git"));
            let write = rpc(
                &mut agent,
                "fs/write_text_file",
                json!({"sessionId": session, "path": format!("{root_str}/new/b.txt"), "content": "hello\n"}),
            );
            assert_eq!(write["result"], json!({}));
            let second = rpc(
                &mut agent,
                "fs/write_text_file",
                json!({"sessionId": session, "path": format!("{root_str}/c.txt"), "content": "again\n"}),
            );
            assert_eq!(second["result"], json!({}));
            end_turn(&mut agent, &prompt, "end_turn");
        })
    };
    let calls = Arc::new(Mutex::new(0));
    let counter = Arc::clone(&calls);
    let (hook, seen) = recording_hook(move |_| {
        let mut n = counter.lock().unwrap();
        *n += 1;
        let _ = *n;
        ApprovalDecision::Approve
    });
    let mut req = request(HarnessMode::Build, Some(hook));
    req.cwd = root.clone();
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("new/b.txt")).unwrap(),
        "hello\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("c.txt")).unwrap(),
        "again\n"
    );
    // Approving the first write marks edits allowed for the turn, so the next write is not asked.
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(
        events.iter().any(
            |e| matches!(e, ChatEvent::FileChange(c) if c.path == "new/b.txt" && c.added == 1)
        )
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn terminal_lifecycle_runs_through_the_client() {
    let root = std::env::temp_dir().join(format!("lumen-acp-term-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let wire = connect(|mut agent| {
        let session = handshake(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        let mut next = 200;
        let mut rpc = |agent: &mut FakeAgent, method: &str, params: Value| -> Value {
            next += 1;
            agent.send(json!({"jsonrpc": "2.0", "id": next, "method": method, "params": params}));
            loop {
                let message = agent.read().unwrap();
                if message.get("id") == Some(&json!(next)) {
                    return message;
                }
            }
        };
        let created = rpc(
            &mut agent,
            "terminal/create",
            json!({"sessionId": session, "command": "echo", "args": ["tests passed"]}),
        );
        let term = created["result"]["terminalId"]
            .as_str()
            .unwrap()
            .to_string();
        let exit = rpc(
            &mut agent,
            "terminal/wait_for_exit",
            json!({"sessionId": session, "terminalId": term}),
        );
        assert_eq!(exit["result"]["exitCode"], 0);
        std::thread::sleep(std::time::Duration::from_millis(60));
        let out = rpc(
            &mut agent,
            "terminal/output",
            json!({"sessionId": session, "terminalId": term}),
        );
        assert_eq!(out["result"]["output"], "tests passed\n");
        let released = rpc(
            &mut agent,
            "terminal/release",
            json!({"sessionId": session, "terminalId": term}),
        );
        assert_eq!(released["result"], json!({}));
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let (hook, seen) = recording_hook(|_| ApprovalDecision::Approve);
    let mut req = request(HarnessMode::Build, Some(hook));
    req.cwd = root.clone();
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].tool, "run_command");
    assert_eq!(seen[0].detail, "echo tests passed");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn elicitation_form_becomes_a_question_card() {
    let wire = connect(|mut agent| {
        let session = handshake(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        agent.send(
            json!({"jsonrpc": "2.0", "id": 31, "method": "elicitation/create", "params": {
            "sessionId": session, "mode": "form", "message": "Pick a color",
            "requestedSchema": {"type": "object", "properties": {
                "color": {"type": "string", "title": "Color", "enum": ["red", "green"]}}}}}),
        );
        let reply = loop {
            let message = agent.read().unwrap();
            if message.get("id") == Some(&json!(31)) {
                break message;
            }
        };
        assert_eq!(reply["result"]["action"], "accept");
        assert_eq!(reply["result"]["content"]["color"], "green");
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let (hook, seen) = recording_hook(|request| {
        let ApprovalKind::Questions(questions) = &request.kind else {
            return ApprovalDecision::Deny;
        };
        ApprovalDecision::Answers(vec![QuestionAnswer {
            id: questions[0].id.clone(),
            question: questions[0].question.clone(),
            answers: vec!["green".into()],
        }])
    });
    let mut events = Vec::new();
    run(
        wire,
        "Fake",
        &request(HarnessMode::Build, Some(hook)),
        &mut collect(&mut events),
    )
    .unwrap();
    let seen = seen.lock().unwrap();
    let ApprovalKind::Questions(questions) = &seen[0].kind else {
        panic!("questions expected");
    };
    assert_eq!(questions[0].options.len(), 2);
    assert!(questions[0].question.starts_with("Pick a color"));
}

#[test]
fn unknown_agent_request_gets_method_not_found_and_noise_is_ignored() {
    let wire = connect(|mut agent| {
        let session = handshake(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        agent.raw("agent starting...\n{not json\n");
        agent.send(json!({"jsonrpc": "2.0", "id": 77, "method": "vendor/weird", "params": {}}));
        let reply = loop {
            let message = agent.read().unwrap();
            if message.get("id") == Some(&json!(77)) {
                break message;
            }
        };
        assert_eq!(reply["error"]["code"], -32601);
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "ok"}}),
        );
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let mut events = Vec::new();
    run(
        wire,
        "Fake",
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    )
    .unwrap();
    assert_eq!(deltas(&events), "ok");
}

#[test]
fn refusal_is_an_error_and_max_tokens_notes_status() {
    let wire = connect(|mut agent| {
        let _ = handshake(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        end_turn(&mut agent, &prompt, "refusal");
    });
    let mut events = Vec::new();
    let result = run(
        wire,
        "Fake",
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    );
    assert!(matches!(result, Err(ProviderError::Api(ref m)) if m.contains("refused")));

    let wire = connect(|mut agent| {
        let _ = handshake(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        end_turn(&mut agent, &prompt, "max_tokens");
    });
    let mut events = Vec::new();
    run(
        wire,
        "Fake",
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    )
    .unwrap();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChatEvent::Status(s) if s.contains("token limit")))
    );
}

#[test]
fn plan_mode_and_model_are_applied_when_the_agent_offers_them() {
    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        answer(
            &mut agent,
            &init["id"],
            json!({"protocolVersion": 1, "agentCapabilities": {}}),
        );
        let new = agent.expect_method("session/new");
        answer(
            &mut agent,
            &new["id"],
            json!({"sessionId": "s",
            "modes": {"currentModeId": "default", "availableModes": [
                {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]},
            "models": {"currentModelId": "m1", "availableModels": [
                {"modelId": "m1", "name": "One"}, {"modelId": "m2", "name": "Two"}]}}),
        );
        let mode = agent.expect_method("session/set_mode");
        assert_eq!(mode["params"]["modeId"], "plan");
        answer(&mut agent, &mode["id"], json!({}));
        let model = agent.expect_method("session/set_model");
        assert_eq!(model["params"]["modelId"], "m2");
        answer(&mut agent, &model["id"], json!({}));
        let prompt = agent.expect_method("session/prompt");
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let mut req = request(HarnessMode::Plan, None);
    req.model = "m2".into();
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
}

#[test]
fn denied_write_is_an_error_to_the_agent_and_touches_nothing() {
    let root = std::env::temp_dir().join(format!("lumen-acp-deny-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let target = root.join("x.txt").to_string_lossy().to_string();
    let wire = connect(move |mut agent| {
        let session = handshake(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        agent.send(
            json!({"jsonrpc": "2.0", "id": 60, "method": "fs/write_text_file",
            "params": {"sessionId": session, "path": target, "content": "secret"}}),
        );
        let reply = loop {
            let message = agent.read().unwrap();
            if message.get("id") == Some(&json!(60)) {
                break message;
            }
        };
        assert!(
            reply["error"]["message"]
                .as_str()
                .unwrap()
                .contains("denied")
        );
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let (hook, _seen) = recording_hook(|_| ApprovalDecision::Deny);
    let mut req = request(HarnessMode::Build, Some(hook));
    req.cwd = root.clone();
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    assert!(!root.join("x.txt").exists());
    assert!(!events.iter().any(|e| matches!(e, ChatEvent::FileChange(_))));
    let _ = std::fs::remove_dir_all(&root);
}
