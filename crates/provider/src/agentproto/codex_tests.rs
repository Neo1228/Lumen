use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};

use super::codex::{policy_for, run};
use super::testkit::{FakeAgent, collect, connect, deltas, recording_hook, request};
use crate::types::{
    AgentSession, ApprovalDecision, ApprovalKind, ChatEvent, HarnessMode, ProviderError,
    QuestionAnswer,
};
use lumen_common::ToolStatus;

fn respond(agent: &mut FakeAgent, id: &Value, result: Value) {
    agent.send(json!({"id": id, "result": result}));
}

fn notify(agent: &mut FakeAgent, method: &str, params: Value) {
    agent.send(json!({"method": method, "params": params}));
}

/// `initialize` / `initialized` / `thread/start` / `turn/start`; returns the turn/start params.
fn start(agent: &mut FakeAgent) -> Value {
    let init = agent.expect_method("initialize");
    assert_eq!(init["params"]["clientInfo"]["name"], "lumen");
    assert!(
        init.get("jsonrpc").is_none(),
        "codex messages carry no jsonrpc member"
    );
    respond(agent, &init["id"], json!({"userAgent": "codex/1.0"}));
    agent.expect_method("initialized");
    let thread = agent.expect_method("thread/start");
    assert_eq!(thread["params"]["approvalPolicy"], "on-request");
    respond(
        agent,
        &thread["id"],
        json!({"thread": {"id": "thr_1"}, "model": "gpt-5", "modelProvider": "openai", "cwd": "/w"}),
    );
    let turn = agent.expect_method("turn/start");
    assert_eq!(turn["params"]["threadId"], "thr_1");
    respond(
        agent,
        &turn["id"],
        json!({"turn": {"id": "turn_1", "status": "inProgress", "items": []}}),
    );
    turn["params"].clone()
}

fn completed(agent: &mut FakeAgent, status: &str) {
    notify(
        agent,
        "turn/completed",
        json!({"threadId": "thr_1", "turn": {"id": "turn_1", "status": status, "items": []}}),
    );
}

fn ask(agent: &mut FakeAgent, id: u64, method: &str, params: Value) -> Value {
    agent.send(json!({"id": id, "method": method, "params": params}));
    loop {
        let message = agent.read().expect("client hung up");
        if message.get("id") == Some(&json!(id)) && message.get("method").is_none() {
            return message;
        }
    }
}

#[test]
fn policy_table() {
    assert_eq!(policy_for(HarnessMode::Plan), ("on-request", "read-only"));
    assert_eq!(
        policy_for(HarnessMode::Build),
        ("on-request", "workspace-write")
    );
    assert_eq!(
        policy_for(HarnessMode::Full),
        ("never", "danger-full-access")
    );
}

#[test]
fn streams_items_approvals_file_changes_and_usage() {
    let dir = std::env::temp_dir().join(format!("lumen-codex-fc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "old\n").unwrap();
    let file = dir.join("a.txt");
    let wire = {
        let file = file.clone();
        connect(move |mut agent| {
            let turn = start(&mut agent);
            assert_eq!(turn["input"][0]["type"], "text");
            assert!(
                turn["input"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains("hello agent")
            );
            notify(
                &mut agent,
                "item/started",
                json!({"threadId": "thr_1", "turnId": "turn_1", "startedAtMs": 1,
                "item": {"type": "agentMessage", "id": "msg1", "text": ""}}),
            );
            notify(
                &mut agent,
                "item/agentMessage/delta",
                json!({"threadId": "thr_1", "turnId": "turn_1", "itemId": "msg1", "delta": "Let me "}),
            );
            notify(
                &mut agent,
                "item/reasoning/summaryTextDelta",
                json!({"threadId": "thr_1", "turnId": "turn_1", "itemId": "r1", "delta": "plan"}),
            );
            notify(
                &mut agent,
                "item/started",
                json!({"threadId": "thr_1", "turnId": "turn_1", "startedAtMs": 2,
                "item": {"type": "commandExecution", "id": "cmd1", "command": "cargo test", "cwd": "/w", "status": "inProgress", "commandActions": []}}),
            );
            let reply = ask(
                &mut agent,
                7,
                "item/commandExecution/requestApproval",
                json!({
                "threadId": "thr_1", "turnId": "turn_1", "itemId": "cmd1", "startedAtMs": 3,
                "command": "cargo test", "cwd": "/w", "reason": "needs network",
                "proposedExecpolicyAmendment": ["cargo", "test"]}),
            );
            assert_eq!(reply["result"]["decision"], "acceptForSession");
            notify(
                &mut agent,
                "item/completed",
                json!({"threadId": "thr_1", "turnId": "turn_1",
                "item": {"type": "commandExecution", "id": "cmd1", "command": "cargo test", "status": "completed",
                         "aggregatedOutput": "ok. 3 passed", "exitCode": 0}}),
            );
            notify(
                &mut agent,
                "item/started",
                json!({"threadId": "thr_1", "turnId": "turn_1", "startedAtMs": 4,
                "item": {"type": "fileChange", "id": "fc1", "status": "inProgress",
                         "changes": [{"path": file.to_string_lossy(), "kind": {"type": "update"}, "diff": "@@"}]}}),
            );
            let approval = ask(
                &mut agent,
                8,
                "item/fileChange/requestApproval",
                json!({
                "threadId": "thr_1", "turnId": "turn_1", "itemId": "fc1", "startedAtMs": 5}),
            );
            assert_eq!(approval["result"]["decision"], "accept");
            std::fs::write(&file, "new\nlines\n").unwrap();
            notify(
                &mut agent,
                "item/completed",
                json!({"threadId": "thr_1", "turnId": "turn_1",
                "item": {"type": "fileChange", "id": "fc1", "status": "completed",
                         "changes": [{"path": file.to_string_lossy(), "kind": {"type": "update"}, "diff": "@@"}]}}),
            );
            notify(
                &mut agent,
                "item/agentMessage/delta",
                json!({"threadId": "thr_1", "turnId": "turn_1", "itemId": "msg1", "delta": "done."}),
            );
            notify(
                &mut agent,
                "thread/tokenUsage/updated",
                json!({"threadId": "thr_1", "turnId": "turn_1", "tokenUsage": {
                "total": {"totalTokens": 300, "inputTokens": 200, "cachedInputTokens": 50, "outputTokens": 100, "reasoningOutputTokens": 10},
                "last": {"totalTokens": 150, "inputTokens": 100, "cachedInputTokens": 25, "outputTokens": 50, "reasoningOutputTokens": 5},
                "modelContextWindow": 200000}}),
            );
            notify(
                &mut agent,
                "thread/tokenUsage/updated",
                json!({"threadId": "thr_1", "turnId": "turn_1", "tokenUsage": {
                "total": {"totalTokens": 450, "inputTokens": 300, "cachedInputTokens": 75, "outputTokens": 150, "reasoningOutputTokens": 15},
                "last": {"totalTokens": 150, "inputTokens": 100, "cachedInputTokens": 25, "outputTokens": 50, "reasoningOutputTokens": 5},
                "modelContextWindow": 200000}}),
            );
            completed(&mut agent, "completed");
        })
    };
    let step = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (hook, seen) = recording_hook(move |_| {
        if step.fetch_add(1, Ordering::SeqCst) == 0 {
            ApprovalDecision::ApproveAlways
        } else {
            ApprovalDecision::Approve
        }
    });
    let mut req = request(HarnessMode::Build, Some(hook));
    req.cwd = dir.clone();
    let slot = Arc::new(AgentSession::new(None));
    req.agent_session = Some(Arc::clone(&slot));
    let mut events = Vec::new();
    run(wire, &req, &mut collect(&mut events)).unwrap();
    assert_eq!(slot.id().as_deref(), Some("thr_1"));
    assert_eq!(deltas(&events), "Let me done.");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChatEvent::Thought(t) if t == "plan"))
    );
    let cmd: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::Tool(t) if t.name == "run_command" => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(cmd.len(), 2);
    assert_eq!(cmd[1].status, ToolStatus::Done);
    assert_eq!(cmd[1].result, "ok. 3 passed");
    let change = events
        .iter()
        .find_map(|e| match e {
            ChatEvent::FileChange(c) => Some(c),
            _ => None,
        })
        .expect("file change");
    assert_eq!(change.path, "a.txt");
    assert_eq!(change.before.as_deref(), Some(&b"old\n"[..]));
    assert_eq!(change.after.as_deref(), Some(&b"new\nlines\n"[..]));
    assert_eq!((change.added, change.removed), (2, 1));
    assert!(events.iter().any(|e| matches!(
        e,
        ChatEvent::Usage {
            input_tokens: 200,
            output_tokens: 100,
            cached_input_tokens: 50,
            ..
        }
    )));
    assert!(matches!(events.last(), Some(ChatEvent::Done { text }) if text == "Let me done."));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].tool, "run_command");
    assert_eq!(seen[0].detail, "cargo test");
    assert!(seen[0].always_label.is_some());
    assert_eq!(seen[1].tool, "edit");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn approval_decisions_map_to_codex_words() {
    let wire = connect(|mut agent| {
        start(&mut agent);
        for (id, expected) in [(1, "accept"), (2, "decline"), (3, "decline")] {
            let reply = ask(
                &mut agent,
                id,
                "item/commandExecution/requestApproval",
                json!({
                "threadId": "thr_1", "turnId": "turn_1", "itemId": "c", "startedAtMs": 0, "command": "ls"}),
            );
            assert_eq!(reply["result"]["decision"], expected);
        }
        completed(&mut agent, "completed");
    });
    let step = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (hook, _seen) = recording_hook(move |_| match step.fetch_add(1, Ordering::SeqCst) {
        0 => ApprovalDecision::Approve,
        1 => ApprovalDecision::Deny,
        _ => ApprovalDecision::DenyWith("no".into()),
    });
    let mut events = Vec::new();
    run(
        wire,
        &request(HarnessMode::Build, Some(hook)),
        &mut collect(&mut events),
    )
    .unwrap();
}

#[test]
fn request_user_input_becomes_a_question_card() {
    let wire = connect(|mut agent| {
        start(&mut agent);
        let reply = ask(
            &mut agent,
            11,
            "item/tool/requestUserInput",
            json!({
            "threadId": "thr_1", "turnId": "turn_1", "itemId": "q", "isBlocking": true,
            "questions": [{"id": "db", "header": "Database", "question": "Which database?", "isOther": true,
                           "isSecret": false, "options": [{"label": "Postgres", "description": "relational"},
                                                          {"label": "SQLite", "description": "embedded"}]}]}),
        );
        assert_eq!(
            reply["result"],
            json!({"answers": {"db": {"answers": ["SQLite"]}}})
        );
        completed(&mut agent, "completed");
    });
    let (hook, seen) = recording_hook(|request| {
        let ApprovalKind::Questions(questions) = &request.kind else {
            return ApprovalDecision::Deny;
        };
        ApprovalDecision::Answers(vec![QuestionAnswer {
            id: questions[0].id.clone(),
            question: questions[0].question.clone(),
            answers: vec!["SQLite".into()],
        }])
    });
    let mut events = Vec::new();
    run(
        wire,
        &request(HarnessMode::Build, Some(hook)),
        &mut collect(&mut events),
    )
    .unwrap();
    let seen = seen.lock().unwrap();
    let ApprovalKind::Questions(shown) = &seen[0].kind else {
        panic!("questions")
    };
    assert_eq!(shown[0].options.len(), 2);
    assert!(shown[0].allow_other);
}

#[test]
fn cancel_interrupts_the_turn_and_declines_pending_approvals() {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let wire = connect(move |mut agent| {
        start(&mut agent);
        agent.send(json!({"id": 5, "method": "item/commandExecution/requestApproval", "params": {
            "threadId": "thr_1", "turnId": "turn_1", "itemId": "c", "startedAtMs": 0, "command": "sleep 100"}}));
        tx.send(()).unwrap();
        let mut cancelled_reply = false;
        let mut interrupt = None;
        while !(cancelled_reply && interrupt.is_some()) {
            let message = agent.read().unwrap();
            if message.get("id") == Some(&json!(5)) {
                assert_eq!(message["result"]["decision"], "cancel");
                cancelled_reply = true;
            }
            if message["method"] == "turn/interrupt" {
                interrupt = Some(message);
            }
        }
        let interrupt = interrupt.unwrap();
        assert_eq!(
            interrupt["params"],
            json!({"threadId": "thr_1", "turnId": "turn_1"})
        );
        respond(&mut agent, &interrupt["id"], json!({}));
        completed(&mut agent, "interrupted");
    });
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
    let result = run(wire, &req, &mut collect(&mut events));
    assert!(matches!(result, Err(ProviderError::Cancelled)));
}

#[test]
fn failed_turn_reports_the_server_error_and_crash_is_detected() {
    let wire = connect(|mut agent| {
        start(&mut agent);
        notify(
            &mut agent,
            "error",
            json!({"threadId": "thr_1", "turnId": "turn_1", "willRetry": true,
            "error": {"message": "stream disconnected"}}),
        );
        notify(
            &mut agent,
            "turn/completed",
            json!({"threadId": "thr_1", "turn": {"id": "turn_1", "status": "failed",
            "error": {"message": "You've hit your usage limit"}}}),
        );
    });
    let mut events = Vec::new();
    let result = run(
        wire,
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    );
    assert!(matches!(result, Err(ProviderError::Api(ref m)) if m.contains("usage limit")));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChatEvent::Status(s) if s.contains("retrying")))
    );
    assert!(matches!(events.last(), Some(ChatEvent::Error(m)) if m.contains("usage limit")));

    let wire = connect(|mut agent| {
        start(&mut agent);
        // The process dies mid-turn.
    });
    let mut events = Vec::new();
    let result = run(
        wire,
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    );
    assert!(
        matches!(result, Err(ProviderError::Other(ref m)) if m.contains("Codex exited unexpectedly"))
    );
}

#[test]
fn resume_uses_thread_resume_and_falls_back_to_a_new_thread() {
    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        respond(&mut agent, &init["id"], json!({}));
        agent.expect_method("initialized");
        let resume = agent.expect_method("thread/resume");
        assert_eq!(resume["params"]["threadId"], "thr_old");
        assert_eq!(resume["params"]["sandbox"], "workspace-write");
        respond(
            &mut agent,
            &resume["id"],
            json!({"thread": {"id": "thr_old"}}),
        );
        let turn = agent.expect_method("turn/start");
        assert_eq!(turn["params"]["threadId"], "thr_old");
        assert_eq!(turn["params"]["input"][0]["text"], "second");
        respond(&mut agent, &turn["id"], json!({"turn": {"id": "turn_9"}}));
        notify(
            &mut agent,
            "turn/completed",
            json!({"threadId": "thr_old", "turn": {"id": "turn_9", "status": "completed"}}),
        );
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
            content: "a".into(),
            images: vec![],
        },
        crate::types::ChatMessage {
            role: crate::types::Role::User,
            content: "second".into(),
            images: vec![],
        },
    ];
    req.agent_session = Some(Arc::new(AgentSession::new(Some("thr_old".into()))));
    let mut events = Vec::new();
    run(wire, &req, &mut collect(&mut events)).unwrap();

    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        respond(&mut agent, &init["id"], json!({}));
        agent.expect_method("initialized");
        let resume = agent.expect_method("thread/resume");
        agent.send(
            json!({"id": resume["id"], "error": {"code": -32600, "message": "no rollout found"}}),
        );
        let thread = agent.expect_method("thread/start");
        assert_eq!(thread["params"]["developerInstructions"], "Be brief");
        respond(
            &mut agent,
            &thread["id"],
            json!({"thread": {"id": "thr_new"}}),
        );
        let turn = agent.expect_method("turn/start");
        respond(&mut agent, &turn["id"], json!({"turn": {"id": "t"}}));
        notify(
            &mut agent,
            "turn/completed",
            json!({"threadId": "thr_new", "turn": {"id": "t", "status": "completed"}}),
        );
    });
    let mut req = request(HarnessMode::Build, None);
    req.system = "Be brief".into();
    let slot = Arc::new(AgentSession::new(Some("thr_gone".into())));
    req.agent_session = Some(Arc::clone(&slot));
    let mut events = Vec::new();
    run(wire, &req, &mut collect(&mut events)).unwrap();
    assert_eq!(slot.id().as_deref(), Some("thr_new"));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChatEvent::Status(s) if s.contains("starting a new one")))
    );
}

#[test]
fn mcp_elicitation_unknown_requests_and_modes() {
    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        respond(&mut agent, &init["id"], json!({}));
        agent.expect_method("initialized");
        let thread = agent.expect_method("thread/start");
        assert_eq!(thread["params"]["approvalPolicy"], "never");
        assert_eq!(thread["params"]["sandbox"], "danger-full-access");
        respond(&mut agent, &thread["id"], json!({"thread": {"id": "t1"}}));
        let turn = agent.expect_method("turn/start");
        respond(&mut agent, &turn["id"], json!({"turn": {"id": "u1"}}));
        let elicit = ask(
            &mut agent,
            21,
            "mcpServer/elicitation/request",
            json!({
            "threadId": "t1", "turnId": "u1", "serverName": "docs", "mode": "form", "message": "Confirm?",
            "requestedSchema": {"type": "object", "properties": {"ok": {"type": "boolean", "title": "OK"}}}}),
        );
        assert_eq!(elicit["result"]["action"], "accept");
        assert_eq!(elicit["result"]["content"]["ok"], true);
        let unknown = ask(&mut agent, 22, "item/tool/call", json!({"tool": "x"}));
        assert_eq!(unknown["error"]["code"], -32601);
        notify(
            &mut agent,
            "turn/completed",
            json!({"threadId": "t1", "turn": {"id": "u1", "status": "completed"}}),
        );
    });
    let (hook, _seen) = recording_hook(|request| {
        let ApprovalKind::Questions(questions) = &request.kind else {
            return ApprovalDecision::Deny;
        };
        ApprovalDecision::Answers(vec![QuestionAnswer {
            id: questions[0].id.clone(),
            question: String::new(),
            answers: vec!["Yes".into()],
        }])
    });
    let mut events = Vec::new();
    run(
        wire,
        &request(HarnessMode::Full, Some(hook)),
        &mut collect(&mut events),
    )
    .unwrap();
}

/// A ten-line file with two edits far apart, as Codex would send them: one unified diff.
fn two_hunk_case(dir: &std::path::Path) -> (std::path::PathBuf, String, String, String) {
    let before: String = (1..=12).map(|n| format!("line{n}\n")).collect();
    let after: String = (1..=12)
        .map(|n| match n {
            2 => "line2 CHANGED\n".to_string(),
            11 => "line11 CHANGED\n".to_string(),
            n => format!("line{n}\n"),
        })
        .collect();
    let diff = "@@ -1,4 +1,4 @@\n line1\n-line2\n+line2 CHANGED\n line3\n line4\n@@ -9,4 +9,4 @@\n line9\n line10\n-line11\n+line11 CHANGED\n line12\n".to_string();
    let file = dir.join("b.txt");
    std::fs::write(&file, &before).unwrap();
    (file, before, after, diff)
}

fn change_item(file: &std::path::Path, diff: &str, status: &str) -> Value {
    json!({"type": "fileChange", "id": "fc1", "status": status,
        "changes": [{"path": file.to_string_lossy(), "kind": {"type": "update"}, "diff": diff}]})
}

fn steer_text(message: &Value) -> String {
    message["params"]["input"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn a_file_change_card_carries_the_hunks_and_a_partial_pick_reverts_the_rest() {
    let dir = std::env::temp_dir().join(format!("lumen-codex-hunks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (file, before, after, diff) = two_hunk_case(&dir);
    let steer_seen = Arc::new(std::sync::Mutex::new(String::new()));
    let sink = Arc::clone(&steer_seen);
    let wire = {
        let (file, after, diff) = (file.clone(), after.clone(), diff.clone());
        connect(move |mut agent| {
            start(&mut agent);
            notify(
                &mut agent,
                "item/started",
                json!({"threadId": "thr_1", "turnId": "turn_1", "item": change_item(&file, &diff, "inProgress")}),
            );
            let reply = ask(
                &mut agent,
                9,
                "item/fileChange/requestApproval",
                json!({"threadId": "thr_1", "turnId": "turn_1", "itemId": "fc1"}),
            );
            assert_eq!(reply["result"]["decision"], "accept");
            // Codex applies the whole change.
            std::fs::write(&file, &after).unwrap();
            notify(
                &mut agent,
                "item/completed",
                json!({"threadId": "thr_1", "turnId": "turn_1", "item": change_item(&file, &diff, "completed")}),
            );
            let steer = agent.expect_method("turn/steer");
            assert_eq!(steer["params"]["threadId"], "thr_1");
            assert_eq!(steer["params"]["expectedTurnId"], "turn_1");
            *sink.lock().unwrap() = steer_text(&steer);
            completed(&mut agent, "completed");
        })
    };
    let (hook, seen) = recording_hook(|request| {
        let preview = request.preview.as_ref().expect("a preview of the change");
        assert_eq!(preview.files.len(), 1);
        assert_eq!(preview.files[0].hunks.len(), 2, "two separate hunks");
        // Keep the first hunk, decline the second.
        ApprovalDecision::ApproveHunks(vec![preview.files[0].hunks[0].id.clone()])
    });
    let mut req = request(HarnessMode::Build, Some(hook));
    req.cwd = dir.clone();
    let mut events = Vec::new();
    run(wire, &req, &mut collect(&mut events)).unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1);
    let on_disk = std::fs::read_to_string(&file).unwrap();
    assert!(on_disk.contains("line2 CHANGED"), "{on_disk}");
    assert!(
        on_disk.contains("line11\n"),
        "the declined hunk is back: {on_disk}"
    );
    assert!(!on_disk.contains("line11 CHANGED"));
    assert_ne!(on_disk, before);
    assert!(steer_seen.lock().unwrap().contains("accepted only some"));
    assert!(events.iter().any(
        |e| matches!(e, ChatEvent::Status(s) if s.contains("Reverted the declined hunks in b.txt"))
    ));
    // The checkpoint records what is really on disk.
    let change = events
        .iter()
        .find_map(|e| match e {
            ChatEvent::FileChange(c) => Some(c),
            _ => None,
        })
        .expect("file change");
    assert_eq!(change.after.as_deref(), Some(on_disk.as_bytes()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_hunk_picked_reverts_nothing_and_a_file_edited_since_is_left_alone() {
    let dir = std::env::temp_dir().join(format!("lumen-codex-hunks2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (file, _, after, diff) = two_hunk_case(&dir);
    for (pick_all, edit_after_apply) in [(true, false), (false, true)] {
        std::fs::write(
            &file,
            (1..=12).map(|n| format!("line{n}\n")).collect::<String>(),
        )
        .unwrap();
        let wire = {
            let (file, after, diff) = (file.clone(), after.clone(), diff.clone());
            connect(move |mut agent| {
                start(&mut agent);
                notify(
                    &mut agent,
                    "item/started",
                    json!({"threadId": "thr_1", "turnId": "turn_1", "item": change_item(&file, &diff, "inProgress")}),
                );
                ask(
                    &mut agent,
                    9,
                    "item/fileChange/requestApproval",
                    json!({"threadId": "thr_1", "turnId": "turn_1", "itemId": "fc1"}),
                );
                let mut written = after.clone();
                if edit_after_apply {
                    written.push_str("someone else\n");
                }
                std::fs::write(&file, &written).unwrap();
                notify(
                    &mut agent,
                    "item/completed",
                    json!({"threadId": "thr_1", "turnId": "turn_1", "item": change_item(&file, &diff, "completed")}),
                );
                completed(&mut agent, "completed");
            })
        };
        let (hook, _) = recording_hook(move |request| {
            let hunks = &request.preview.as_ref().unwrap().files[0].hunks;
            if pick_all {
                ApprovalDecision::ApproveHunks(hunks.iter().map(|h| h.id.clone()).collect())
            } else {
                ApprovalDecision::ApproveHunks(vec![hunks[0].id.clone()])
            }
        });
        let mut req = request(HarnessMode::Build, Some(hook));
        req.cwd = dir.clone();
        let mut events = Vec::new();
        run(wire, &req, &mut collect(&mut events)).unwrap();
        let on_disk = std::fs::read_to_string(&file).unwrap();
        if pick_all {
            assert_eq!(on_disk, after);
        } else {
            assert!(on_disk.contains("line11 CHANGED"), "left alone: {on_disk}");
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e, ChatEvent::Status(s) if s.contains("changed again")))
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_denial_reason_reaches_codex_as_a_steering_message() {
    let steer_seen = Arc::new(std::sync::Mutex::new(String::new()));
    let sink = Arc::clone(&steer_seen);
    let wire = connect(move |mut agent| {
        start(&mut agent);
        let reply = ask(
            &mut agent,
            3,
            "item/commandExecution/requestApproval",
            json!({"threadId": "thr_1", "turnId": "turn_1", "itemId": "c", "command": "rm -rf build"}),
        );
        assert_eq!(reply["result"]["decision"], "decline");
        let steer = agent.expect_method("turn/steer");
        *sink.lock().unwrap() = steer_text(&steer);
        // A plain denial adds no steering message.
        let reply = ask(
            &mut agent,
            4,
            "item/commandExecution/requestApproval",
            json!({"threadId": "thr_1", "turnId": "turn_1", "itemId": "c2", "command": "ls"}),
        );
        assert_eq!(reply["result"]["decision"], "decline");
        completed(&mut agent, "completed");
    });
    let step = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (hook, _) = recording_hook(move |_| {
        if step.fetch_add(1, Ordering::SeqCst) == 0 {
            ApprovalDecision::DenyWith("keep the build folder, it is cached".into())
        } else {
            ApprovalDecision::Deny
        }
    });
    let mut events = Vec::new();
    run(
        wire,
        &request(HarnessMode::Build, Some(hook)),
        &mut collect(&mut events),
    )
    .unwrap();
    let text = steer_seen.lock().unwrap().clone();
    assert!(text.contains("keep the build folder"), "{text}");
    assert!(text.contains("rm -rf build"), "{text}");
}

#[test]
fn lumen_mcp_servers_are_passed_as_thread_config_overrides() {
    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        respond(&mut agent, &init["id"], json!({"userAgent": "codex/1.0"}));
        agent.expect_method("initialized");
        let thread = agent.expect_method("thread/start");
        let config = &thread["params"]["config"];
        assert_eq!(config["mcp_servers.files"]["command"], "node");
        assert_eq!(config["mcp_servers.files"]["env"]["TOKEN"], "t");
        assert_eq!(config["mcp_servers.remote"]["url"], "https://mcp.test/v1");
        respond(
            &mut agent,
            &thread["id"],
            json!({"thread": {"id": "thr_1"}}),
        );
        let turn = agent.expect_method("turn/start");
        respond(
            &mut agent,
            &turn["id"],
            json!({"turn": {"id": "turn_1", "status": "inProgress", "items": []}}),
        );
        completed(&mut agent, "completed");
    });
    let mut req = request(HarnessMode::Build, None);
    req.mcp_servers = vec![
        crate::mcp::McpServerConfig {
            name: "files".into(),
            command: "node".into(),
            args: vec!["srv.js".into()],
            env: std::collections::BTreeMap::from([("TOKEN".to_string(), "t".to_string())]),
            url: None,
            headers: std::collections::BTreeMap::new(),
        },
        crate::mcp::McpServerConfig {
            name: "remote".into(),
            command: String::new(),
            args: Vec::new(),
            env: std::collections::BTreeMap::new(),
            url: Some("https://mcp.test/v1".into()),
            headers: std::collections::BTreeMap::new(),
        },
    ];
    let mut events = Vec::new();
    run(wire, &req, &mut collect(&mut events)).unwrap();
}
