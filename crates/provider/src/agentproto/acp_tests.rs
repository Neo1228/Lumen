use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::acp::run;
use super::testkit::{FakeAgent, collect, connect, deltas, recording_hook, request};
use crate::types::{ApprovalDecision, ChatEvent, HarnessMode};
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
        answer(
            &mut agent,
            &prompt["id"],
            json!({"stopReason": "end_turn",
                "usage": {"inputTokens": 900, "outputTokens": 120, "totalTokens": 1020}}),
        );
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
    assert!(events.iter().any(|e| matches!(e, ChatEvent::Usage { input_tokens: 900, output_tokens: 120, cost_usd, .. } if (*cost_usd - 0.045).abs() < 1e-9)));
    assert!(
        matches!(events.last(), Some(ChatEvent::Done { text }) if text == "I'll analyze your code.")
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
    // "Approve" covers the change shown, not the writes that follow it.
    assert_eq!(seen.lock().unwrap().len(), 2);
    assert!(
        events.iter().any(
            |e| matches!(e, ChatEvent::FileChange(c) if c.path == "new/b.txt" && c.added == 1)
        )
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn fs_methods_and_reported_diffs_keep_a_files_encoding() {
    use lumen_common::text_encoding::{Encoding, encode};
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-acp", "utf16").canonical();
    let le = |text: &str| encode(text, Encoding::Utf16Le);
    std::fs::write(dir.join("a.txt"), le("alpha\nbeta\n")).unwrap();
    // Changed by the agent itself, which reports the edit as a diff.
    std::fs::write(dir.join("d.txt"), le("new line\n")).unwrap();
    let root_str = dir.to_string_lossy().to_string();
    let wire = {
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
            let path = format!("{root_str}/a.txt");
            let read = rpc(
                &mut agent,
                "fs/read_text_file",
                json!({"sessionId": session, "path": path}),
            );
            assert_eq!(read["result"]["content"], "alpha\nbeta\n");
            let write = rpc(
                &mut agent,
                "fs/write_text_file",
                json!({"sessionId": session, "path": path, "content": "alpha\ngamma\n"}),
            );
            assert_eq!(write["result"], json!({}));
            update(
                &mut agent,
                &session,
                json!({"sessionUpdate": "tool_call", "toolCallId": "e1", "title": "Edit",
                    "kind": "edit", "status": "completed",
                    "content": [{"type": "diff", "path": format!("{root_str}/d.txt"),
                        "oldText": "old line\n", "newText": "new line\n"}]}),
            );
            end_turn(&mut agent, &prompt, "end_turn");
        })
    };
    let (hook, _seen) = recording_hook(|request| {
        let preview = request.preview.as_ref().expect("preview");
        assert_eq!((preview.files[0].added, preview.files[0].removed), (1, 1));
        ApprovalDecision::Approve
    });
    let mut req = request(HarnessMode::Build, Some(hook));
    req.cwd = dir.to_path_buf();
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    assert_eq!(
        std::fs::read(dir.join("a.txt")).unwrap(),
        le("alpha\ngamma\n")
    );
    for (name, before, after) in [
        ("a.txt", "alpha\nbeta\n", "alpha\ngamma\n"),
        ("d.txt", "old line\n", "new line\n"),
    ] {
        let change = events
            .iter()
            .find_map(|event| match event {
                ChatEvent::FileChange(change) if change.path == name => Some(change),
                _ => None,
            })
            .expect("file change");
        assert_eq!(change.before.bytes(), Some(&le(before)[..]), "{name}");
        assert_eq!(change.after.bytes(), Some(&le(after)[..]), "{name}");
    }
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

#[test]
fn the_agent_reports_its_models_commands_and_window() {
    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        answer(
            &mut agent,
            &init["id"],
            json!({"protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}),
        );
        let new = agent.expect_method("session/new");
        answer(
            &mut agent,
            &new["id"],
            json!({"sessionId": "s", "models": {"currentModelId": "big-model",
                "availableModels": [{"modelId": "big-model", "name": "Big"}]}}),
        );
        let prompt = agent.expect_method("session/prompt");
        assert_eq!(prompt["params"]["prompt"][0]["text"], "/compact now");
        update(
            &mut agent,
            "s",
            json!({"sessionUpdate": "available_commands_update",
                "availableCommands": [{"name": "compact", "description": "Shorten history"}]}),
        );
        update(
            &mut agent,
            "s",
            json!({"sessionUpdate": "usage_update", "used": 10, "size": 1_000_000}),
        );
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let mut events = Vec::new();
    let mut req = request(HarnessMode::Build, None);
    req.provider = "acp-reports".to_string();
    req.messages[0].content = "/compact now".to_string();
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    assert_eq!(crate::context_window("acp-reports", "default"), 1_000_000);
    assert_eq!(crate::context_window("acp-reports", "big-model"), 1_000_000);
    let commands = crate::agent_commands("acp-reports");
    assert_eq!(commands[0].name, "compact");
}

/// Updates an adapter marks as a subagent's are listed under its call, not added to the reply.
#[test]
fn subagent_updates_are_grouped_under_their_call() {
    let wire = connect(|mut agent| {
        let session = handshake(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        let child = json!({"claudeCode": {"parentToolUseId": "task_1"}});
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "tool_call", "toolCallId": "task_1", "title": "Task",
            "kind": "think", "status": "pending",
            "rawInput": {"description": "look around"},
            "_meta": {"claudeCode": {"toolName": "Task"}}}),
        );
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "tool_call", "toolCallId": "read_1", "title": "Read a.rs",
            "kind": "read", "status": "completed", "_meta": child}),
        );
        for chunk in ["child ", "report"] {
            update(
                &mut agent,
                &session,
                json!({"sessionUpdate": "agent_message_chunk", "messageId": "c1",
                "content": {"type": "text", "text": chunk}, "_meta": child}),
            );
        }
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "plan", "entries": [{"content": "child step"}],
            "_meta": child}),
        );
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "done"}}),
        );
        update(
            &mut agent,
            &session,
            json!({"sessionUpdate": "tool_call", "toolCallId": "call_2", "title": "spawnAgent",
            "kind": "other", "status": "completed",
            "rawInput": {"receiverThreadIds": ["t2"], "prompt": "write tests"}}),
        );
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let mut events = Vec::new();
    let req = request(HarnessMode::Build, None);
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    assert_eq!(deltas(&events), "done");
    let rows: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Tool(tool) => Some(tool.clone()),
            _ => None,
        })
        .collect();
    let task = rows.iter().find(|row| row.id == "task_1").unwrap();
    assert_eq!(
        (task.name.as_str(), task.detail.as_str()),
        ("Agent", "look around")
    );
    let said = rows
        .iter()
        .rfind(|row| row.name == crate::SUBAGENT_MESSAGE)
        .unwrap();
    assert_eq!(
        (said.parent.as_str(), said.result.as_str()),
        ("task_1", "child report")
    );
    assert!(
        rows.iter()
            .any(|row| row.id == "read_1" && row.parent == "task_1")
    );
    assert!(!rows.iter().any(|row| row.name == "plan"));
    let spawn = rows.iter().find(|row| row.id == "call_2").unwrap();
    assert_eq!(
        (spawn.name.as_str(), spawn.detail.as_str()),
        ("Agent", "write tests")
    );
}

#[test]
fn one_approval_covers_one_command_only() {
    let root = std::env::temp_dir().join(format!("lumen-acp-once-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let wire = connect(move |mut agent| {
        let session = handshake(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        for (id, command) in [(70, "first"), (71, "second")] {
            agent.send(
                json!({"jsonrpc": "2.0", "id": id, "method": "terminal/create",
                "params": {"sessionId": session, "command": command}}),
            );
            while agent.read().unwrap().get("id") != Some(&json!(id)) {}
        }
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let (hook, seen) = recording_hook(|request| {
        if request.detail == "first" {
            ApprovalDecision::Approve
        } else {
            ApprovalDecision::Deny
        }
    });
    let mut req = request(HarnessMode::Build, Some(hook));
    req.cwd = root.clone();
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    assert_eq!(seen.lock().unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn reading_a_secret_path_asks_first() {
    let root = lumen_common::testutil::temp_dir("acp-secret-read");
    std::fs::write(root.join(".env"), "A=1\n").unwrap();
    let path = root.join(".env").to_string_lossy().to_string();
    let wire = connect(move |mut agent| {
        let session = handshake(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        for (id, allowed) in [(101, false), (102, true)] {
            agent.send(
                json!({"jsonrpc": "2.0", "id": id, "method": "fs/read_text_file",
                "params": {"sessionId": session, "path": path}}),
            );
            let reply = loop {
                let message = agent.read().unwrap();
                if message.get("id") == Some(&json!(id)) {
                    break message;
                }
            };
            if allowed {
                assert_eq!(reply["result"]["content"], "A=1\n", "{reply}");
            } else {
                assert!(reply["error"].is_object(), "{reply}");
            }
        }
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let answers = Mutex::new(vec![ApprovalDecision::Approve, ApprovalDecision::Deny]);
    let (hook, seen) = recording_hook(move |_| {
        answers
            .lock()
            .ok()
            .and_then(|mut list| list.pop())
            .unwrap_or(ApprovalDecision::Deny)
    });
    let mut req = request(HarnessMode::Full, Some(hook));
    req.cwd = root.to_path_buf();
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "even full access asks");
    assert!(
        seen.iter()
            .all(|r| r.detail == ".env" && r.context.explicit)
    );
}

/// "Always" on a command is that command: the next one of the same kind is a card again, in a
/// permission request as in a terminal the agent opens, and the agent hears "once".
#[test]
fn always_covers_the_approved_command_and_no_other() {
    let root = lumen_common::testutil::temp_dir("acp-always");
    let wire = connect(move |mut agent| {
        let session = handshake(&mut agent, json!({}));
        let prompt = agent.expect_method("session/prompt");
        let mut reply_to = |id: u64, method: &str, params: Value| {
            agent.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
            loop {
                let message = agent.read().unwrap();
                if message.get("id") == Some(&json!(id)) {
                    return message;
                }
            }
        };
        let ask = |raw: Value| {
            json!({"sessionId": session,
                "toolCall": {"toolCallId": "c", "kind": "execute", "title": "Run", "rawInput": raw},
                "options": [
                    {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                    {"optionId": "always", "name": "Always allow echo tested", "kind": "allow_always"},
                    {"optionId": "no", "name": "Reject", "kind": "reject_once"}]})
        };
        for (id, raw, expected) in [
            (1, json!({"command": "echo tested"}), "yes"),
            (2, json!({"command": "echo tested"}), "yes"),
            (3, json!({"command": "rm -rf build"}), "no"),
            (
                4,
                json!({"command": "echo tested", "args": ["--force"]}),
                "yes",
            ),
        ] {
            let reply = reply_to(id, "session/request_permission", ask(raw));
            assert_eq!(reply["result"]["outcome"]["optionId"], expected, "{id}");
        }
        for (id, command, args, runs) in [
            (11, "rm", json!(["-rf", "build"]), false),
            (12, "rm", json!(["echo tested"]), false),
            (13, "sh", json!(["-c", "echo tested; rm -rf build"]), false),
            (14, "sh", json!(["-c", "echo tested"]), true),
        ] {
            let reply = reply_to(
                id,
                "terminal/create",
                json!({"sessionId": session, "command": command, "args": args}),
            );
            assert_eq!(reply.get("result").is_some(), runs, "{id}: {reply}");
        }
        end_turn(&mut agent, &prompt, "end_turn");
    });
    let (hook, seen) = recording_hook(|request| {
        if request.detail == "echo tested" {
            ApprovalDecision::ApproveAlways
        } else {
            ApprovalDecision::Deny
        }
    });
    let mut req = request(HarnessMode::Build, Some(hook));
    req.cwd = root.to_path_buf();
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
    let seen = seen.lock().unwrap();
    let asked: Vec<&str> = seen.iter().map(|one| one.detail.as_str()).collect();
    assert_eq!(
        asked[..3],
        ["echo tested", "rm -rf build", "echo tested"],
        "the second identical call is no card; the one with arguments is"
    );
    assert_eq!(asked.len(), 6);
    assert_eq!(
        seen[0].always_label.as_deref(),
        Some("Always allow this exact command in this turn")
    );
    assert_eq!(seen[2].always_label, None, "its words do not say it all");
}

/// Only its plan mode keeps an agent that asks about nothing from changing files.
#[test]
fn a_plan_turn_needs_an_agent_that_takes_a_plan_mode() {
    let option = json!([{"id": "level", "category": "mode", "type": "select",
        "currentValue": "normal",
        "options": [{"value": "normal"}, {"value": "plan"}]}]);
    let modes = json!({"currentModeId": "ask", "availableModes": [
        {"id": "ask", "name": "Ask"}, {"id": "plan", "name": "Plan"}]});
    for (session, takes_it, starts) in [
        (json!({}), true, false),
        (
            json!({"modes": {"currentModeId": "ask", "availableModes": [{"id": "ask"}]}}),
            true,
            false,
        ),
        (json!({"modes": modes}), true, true),
        (json!({"modes": modes}), false, false),
        (json!({"configOptions": option}), true, true),
        (json!({"configOptions": option}), false, false),
    ] {
        let what = format!("{session} taken: {takes_it}");
        let wire = connect(move |mut agent| {
            let init = agent.expect_method("initialize");
            answer(
                &mut agent,
                &init["id"],
                json!({"protocolVersion": 1, "agentCapabilities": {}}),
            );
            let new = agent.expect_method("session/new");
            let mut opened = session.clone();
            opened["sessionId"] = json!("s");
            answer(&mut agent, &new["id"], opened);
            while let Some(message) = agent.read() {
                match message["method"].as_str() {
                    Some("session/prompt") => end_turn(&mut agent, &message, "end_turn"),
                    Some("session/set_mode" | "session/set_config_option") if !takes_it => {
                        agent.send(json!({"jsonrpc": "2.0", "id": message["id"],
                            "error": {"code": -32600, "message": "no"}}));
                    }
                    Some(_) if message.get("id").is_some() => {
                        answer(&mut agent, &message["id"], json!({}));
                    }
                    _ => {}
                }
            }
        });
        let (hook, _) = recording_hook(|_| ApprovalDecision::Deny);
        let req = request(HarnessMode::Plan, Some(hook));
        let ended = run(wire, "Fake", &req, &mut |_| {});
        match ended {
            Ok(()) => assert!(starts, "{what}"),
            Err(err) => {
                assert!(!starts, "{what}: {err}");
                let text = err.to_string();
                assert!(
                    text.contains("Fake has no plan mode") && text.contains("Choose Ask first"),
                    "{text}"
                );
            }
        }
    }
}
