use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};

use super::codex::run;
use super::testkit::{FakeAgent, collect, connect, deltas, recording_hook, request};
use crate::types::{AgentSession, ApprovalDecision, ChatEvent, Effort, HarnessMode, ProviderError};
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
    assert_eq!(thread["params"]["approvalPolicy"], "untrusted");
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
fn streams_items_approvals_file_changes_and_usage() {
    let dir = std::env::temp_dir().join(format!("lumen-codex-fc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "old\n").unwrap();
    let file = dir.join("a.txt");
    let wire = {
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
    assert_eq!(change.before.bytes(), Some(&b"old\n"[..]));
    assert_eq!(change.after.bytes(), Some(&b"new\nlines\n"[..]));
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
    assert_eq!(
        seen[0].always_label.as_deref(),
        Some("Always allow this exact command in this session")
    );
    assert_eq!(seen[1].tool, "edit");
    let _ = std::fs::remove_dir_all(&dir);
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
        let (file, after, diff) = (file.clone(), after.clone(), diff);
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
            // A second name for what Codex wrote: the revert must replace the file whole, not
            // rewrite it in place.
            std::fs::hard_link(&file, std::path::Path::new(&file).with_extension("kept")).unwrap();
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
    let kept = std::fs::read_to_string(std::path::Path::new(&file).with_extension("kept")).unwrap();
    assert_eq!(kept, after);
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
    assert_eq!(change.after.bytes(), Some(on_disk.as_bytes()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_partial_pick_reverts_a_marked_file_in_its_own_encoding() {
    use lumen_common::text_encoding::{Encoding, decode, encode};
    for encoding in [Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Utf8Bom] {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-codex", "marked").canonical();
        let (file, before, after, diff) = two_hunk_case(&dir);
        std::fs::write(&file, encode(&before, encoding)).unwrap();
        let wire = {
            let file = file.clone();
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
                std::fs::write(&file, encode(&after, encoding)).unwrap();
                notify(
                    &mut agent,
                    "item/completed",
                    json!({"threadId": "thr_1", "turnId": "turn_1", "item": change_item(&file, &diff, "completed")}),
                );
                agent.expect_method("turn/steer");
                completed(&mut agent, "completed");
            })
        };
        let (hook, _seen) = recording_hook(|request| {
            let preview = request.preview.as_ref().expect("a preview of the change");
            ApprovalDecision::ApproveHunks(vec![preview.files[0].hunks[0].id.clone()])
        });
        let mut req = request(HarnessMode::Build, Some(hook));
        req.cwd = dir.to_path_buf();
        let mut events = Vec::new();
        run(wire, &req, &mut collect(&mut events)).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        let wanted = before.replace("line2\n", "line2 CHANGED\n");
        assert_eq!(decode(&bytes), Ok((wanted, encoding)));
        let change = events
            .iter()
            .find_map(|event| match event {
                ChatEvent::FileChange(change) => Some(change),
                _ => None,
            })
            .expect("file change");
        assert_eq!((change.added, change.removed), (1, 1), "{encoding:?}");
    }
}

/// A change that moves a file onto a name that already exists: the card names both paths, shows
/// the source going away and what the destination holds now, and offers no per-hunk pick.
#[test]
fn a_move_onto_an_existing_file_shows_the_destination_and_what_it_replaces() {
    let dir = std::env::temp_dir().join(format!("lumen-codex-move-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (file, _before, _after, diff) = two_hunk_case(&dir);
    let dest = dir.join("kept.txt");
    std::fs::write(&dest, "the user's own notes\n").unwrap();
    let item = |status: &str| {
        json!({"type": "fileChange", "id": "fc1", "status": status,
            "changes": [{"path": file.to_string_lossy(),
                "kind": {"type": "update", "move_path": dest.to_string_lossy()}, "diff": diff}]})
    };
    let wire = {
        let started = item("inProgress");
        connect(move |mut agent| {
            start(&mut agent);
            notify(
                &mut agent,
                "item/started",
                json!({"threadId": "thr_1", "turnId": "turn_1", "item": started}),
            );
            let reply = ask(
                &mut agent,
                9,
                "item/fileChange/requestApproval",
                json!({"threadId": "thr_1", "turnId": "turn_1", "itemId": "fc1"}),
            );
            assert_eq!(reply["result"]["decision"], "decline");
            completed(&mut agent, "completed");
        })
    };
    let (hook, seen) = recording_hook(|request| {
        assert!(
            request.detail.contains("b.txt") && request.detail.contains("kept.txt"),
            "the card names the source and the destination: {}",
            request.detail
        );
        let preview = request.preview.as_ref().expect("a preview of the move");
        let paths: Vec<&str> = preview.files.iter().map(|f| f.path.as_str()).collect();
        assert!(paths.iter().any(|p| p.ends_with("b.txt")), "{paths:?}");
        assert!(paths.iter().any(|p| p.ends_with("kept.txt")), "{paths:?}");
        let dest_file = preview
            .files
            .iter()
            .find(|f| f.path.ends_with("kept.txt"))
            .expect("destination side");
        let shown: String = dest_file
            .hunks
            .iter()
            .flat_map(|h| h.lines.iter().map(|l| l.text.clone()))
            .collect();
        assert!(
            shown.contains("the user's own notes"),
            "the card shows what the move replaces: {shown}"
        );
        ApprovalDecision::Deny
    });
    let mut req = request(HarnessMode::Build, Some(hook));
    req.cwd = dir.clone();
    let mut events = Vec::new();
    run(wire, &req, &mut collect(&mut events)).unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

fn tool_rows(events: &[ChatEvent]) -> Vec<crate::types::ToolActivity> {
    events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Tool(tool) => Some(tool.clone()),
            _ => None,
        })
        .collect()
}

/// A spawned thread's calls and words go under the spawn call, stay out of the reply and do not
/// end the turn; at its token cap it is interrupted.
#[test]
fn subagent_threads_are_grouped_and_capped() {
    let wire = connect(|mut agent| {
        start(&mut agent);
        let from = |thread: &str, mut params: Value| {
            params["threadId"] = json!(thread);
            params
        };
        notify(
            &mut agent,
            "item/started",
            from(
                "thr_1",
                json!({"item": {"type": "collabAgentToolCall", "id": "call_1", "tool": "spawnAgent",
                "status": "inProgress", "senderThreadId": "thr_1", "receiverThreadIds": [],
                "prompt": "find the bug\nand report", "agentsStates": {}}}),
            ),
        );
        notify(
            &mut agent,
            "turn/started",
            from("thr_2", json!({"turn": {"id": "turn_2"}})),
        );
        notify(
            &mut agent,
            "item/started",
            from(
                "thr_2",
                json!({"item": {"type": "commandExecution", "id": "cmd1", "command": "ls"}}),
            ),
        );
        notify(
            &mut agent,
            "item/completed",
            from(
                "thr_2",
                json!({"item": {"type": "agentMessage", "id": "msg_c", "text": "found it"}}),
            ),
        );
        notify(
            &mut agent,
            "item/agentMessage/delta",
            from("thr_2", json!({"itemId": "msg_c", "delta": "child words"})),
        );
        notify(
            &mut agent,
            "thread/tokenUsage/updated",
            from(
                "thr_2",
                json!({"turnId": "turn_2", "tokenUsage": {
                    "last": {"inputTokens": 900, "outputTokens": 200, "cachedInputTokens": 0},
                    "total": {"inputTokens": 900, "outputTokens": 200}}}),
            ),
        );
        let interrupt = agent.expect_method("turn/interrupt");
        assert_eq!(interrupt["params"]["threadId"], "thr_2");
        assert_eq!(interrupt["params"]["turnId"], "turn_2");
        notify(
            &mut agent,
            "turn/completed",
            from(
                "thr_2",
                json!({"turn": {"id": "turn_2", "status": "interrupted"}}),
            ),
        );
        notify(
            &mut agent,
            "item/completed",
            from(
                "thr_1",
                json!({"item": {"type": "agentMessage", "id": "msg_p", "text": "main reply"}}),
            ),
        );
        completed(&mut agent, "completed");
    });
    let mut events = Vec::new();
    let mut req = request(HarnessMode::Build, None);
    req.budget.subagent = 1_000;
    run(wire, &req, &mut collect(&mut events)).unwrap();

    assert_eq!(deltas(&events), "main reply");
    let rows = tool_rows(&events);
    let spawn = rows.iter().rfind(|row| row.id == "call_1").unwrap();
    assert_eq!(spawn.name, "Agent");
    assert_eq!(spawn.detail, "find the bug");
    assert_eq!(spawn.status, ToolStatus::Error);
    assert_eq!(spawn.result, "found it");
    let under: Vec<&str> = rows
        .iter()
        .filter(|row| row.parent == "call_1")
        .map(|row| row.name.as_str())
        .collect();
    assert_eq!(
        under,
        [
            "run_command",
            crate::SUBAGENT_MESSAGE,
            crate::SUBAGENT_BUDGET
        ]
    );
    assert!(events.iter().any(|event| matches!(
        event,
        ChatEvent::Usage {
            input_tokens: 900,
            output_tokens: 200,
            ..
        }
    )));
}

#[test]
fn the_chosen_effort_is_sent_as_it_is() {
    for effort in [Effort::Max, Effort::Ultra, Effort::Persistent] {
        let wire = connect(move |mut agent| {
            let turn = start(&mut agent);
            assert_eq!(turn["effort"], effort.as_str());
            completed(&mut agent, "completed");
        });
        let mut req = request(HarnessMode::Build, None);
        req.effort = effort;
        let mut events = Vec::new();
        run(wire, &req, &mut collect(&mut events)).unwrap();
    }
}
