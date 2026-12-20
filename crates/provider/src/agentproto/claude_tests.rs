use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};

use super::claude::{Outcome, command_args, run, run_collecting};
use super::testkit::{FakeAgent, collect, connect, deltas, recording_hook, request};
use crate::types::{
    AgentSession, ApprovalDecision, ApprovalKind, ChatEvent, HarnessMode, ProviderError,
    QuestionAnswer,
};

fn read_user_message(agent: &mut FakeAgent) -> Value {
    let init = agent.expect_method_type("control_request");
    assert_eq!(init["request"]["subtype"], "initialize");
    agent.send(json!({"type": "control_response", "response": {
        "subtype": "success", "request_id": init["request_id"], "response": {}}}));
    let user = agent.expect_method_type("user");
    assert_eq!(user["message"]["role"], "user");
    user
}

fn init(agent: &mut FakeAgent) {
    agent.send(
        json!({"type": "system", "subtype": "init", "session_id": "sess-1",
        "model": "claude-sonnet", "tools": ["Bash", "Edit"]}),
    );
}

fn result(agent: &mut FakeAgent, text: &str) {
    agent.send(
        json!({"type": "result", "subtype": "success", "is_error": false,
        "result": text, "session_id": "sess-1", "total_cost_usd": 0.0123,
        "usage": {"input_tokens": 120, "output_tokens": 45,
                  "cache_read_input_tokens": 10, "cache_creation_input_tokens": 0}}),
    );
}

fn permission(agent: &mut FakeAgent, id: &str, tool: &str, input: Value, extra: Value) -> Value {
    let mut body = json!({"subtype": "can_use_tool", "tool_name": tool, "input": input,
        "tool_use_id": "toolu_1"});
    if let (Some(target), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            target.insert(key.clone(), value.clone());
        }
    }
    agent.send(json!({"type": "control_request", "request_id": id, "request": body}));
    loop {
        let message = agent.read().expect("client hung up");
        if message["type"] == "control_response" && message["response"]["request_id"] == id {
            return message["response"].clone();
        }
    }
}

#[test]
fn argv_uses_the_control_protocol_flags() {
    let mut req = request(HarnessMode::Build, None);
    req.model = "opus".into();
    let args = command_args(&req, Some("sess-9"));
    let joined = args.join(" ");
    assert!(joined.starts_with("-p --input-format stream-json --output-format stream-json"));
    assert!(joined.contains("--permission-prompt-tool stdio"));
    assert!(joined.contains("--permission-mode default"));
    assert!(joined.contains("--model opus"));
    assert!(joined.ends_with("--resume sess-9"));
    assert!(command_args(&req, None).iter().all(|a| a != "--resume"));
    req.mode = HarnessMode::Plan;
    assert!(
        command_args(&req, None)
            .join(" ")
            .contains("--permission-mode plan")
    );
    req.mode = HarnessMode::Full;
    assert!(
        command_args(&req, None)
            .join(" ")
            .contains("bypassPermissions")
    );
}

#[test]
fn permission_round_trip_streams_text_tools_and_usage() {
    let wire = connect(|mut agent| {
        let user = read_user_message(&mut agent);
        assert!(
            user["message"]["content"]
                .as_str()
                .unwrap()
                .contains("hello agent")
        );
        init(&mut agent);
        agent.send(
            json!({"type": "stream_event", "event": {"type": "content_block_delta",
            "delta": {"type": "text_delta", "text": "Running tests. "}}}),
        );
        let reply = permission(
            &mut agent,
            "req_a",
            "Bash",
            json!({"command": "npm test", "description": "Run the test suite"}),
            json!({"permission_suggestions": [{"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "npm test:*"}], "behavior": "allow", "destination": "session"}]}),
        );
        assert_eq!(reply["subtype"], "success");
        assert_eq!(reply["response"]["behavior"], "allow");
        assert_eq!(reply["response"]["updatedInput"]["command"], "npm test");
        agent.send(json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {"command": "npm test"}}]}}));
        agent.send(json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "toolu_1", "content": "42 passed", "is_error": false}]}}));
        agent.send(
            json!({"type": "stream_event", "event": {"type": "content_block_delta",
            "delta": {"type": "text_delta", "text": "All green."}}}),
        );
        result(&mut agent, "Running tests. All green.");
    });
    let (hook, seen) = recording_hook(|_| ApprovalDecision::Approve);
    let mut req = request(HarnessMode::Build, Some(hook));
    let slot = Arc::new(AgentSession::new(None));
    req.agent_session = Some(Arc::clone(&slot));
    let mut events = Vec::new();
    run(wire, &req, false, &mut collect(&mut events)).unwrap();
    assert_eq!(slot.id().as_deref(), Some("sess-1"));
    assert_eq!(deltas(&events), "Running tests. All green.");
    assert!(
        events.iter().any(
            |e| matches!(e, ChatEvent::Tool(t) if t.name == "Bash" && t.result == "42 passed")
        )
    );
    assert!(events.iter().any(|e| matches!(
        e,
        ChatEvent::Usage {
            input_tokens: 130,
            output_tokens: 45,
            cached_input_tokens: 10,
            ..
        }
    )));
    assert!(matches!(events.last(), Some(ChatEvent::Done { .. })));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].tool, "Bash");
    assert_eq!(seen[0].detail, "npm test");
    assert_eq!(
        seen[0].always_label.as_deref(),
        Some("Always allow npm commands")
    );
}

#[test]
fn decisions_map_to_behaviors() {
    let wire = connect(|mut agent| {
        read_user_message(&mut agent);
        let always = permission(
            &mut agent,
            "r1",
            "Bash",
            json!({"command": "ls"}),
            json!({"permission_suggestions": [{"type": "addRules", "rules": [{"toolName": "Bash"}], "behavior": "allow", "destination": "session"}]}),
        );
        assert_eq!(always["response"]["behavior"], "allow");
        assert_eq!(
            always["response"]["updatedPermissions"][0]["type"],
            "addRules"
        );
        let denied = permission(
            &mut agent,
            "r2",
            "Bash",
            json!({"command": "rm -rf /"}),
            json!({}),
        );
        assert_eq!(denied["response"]["behavior"], "deny");
        assert!(
            denied["response"]["message"]
                .as_str()
                .unwrap()
                .contains("use trash instead")
        );
        let plain = permission(
            &mut agent,
            "r3",
            "Bash",
            json!({"command": "pwd"}),
            json!({}),
        );
        assert_eq!(plain["response"]["behavior"], "deny");
        assert!(!plain["response"]["message"].as_str().unwrap().is_empty());
        result(&mut agent, "ok");
    });
    let step = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (hook, _seen) = recording_hook(move |_| match step.fetch_add(1, Ordering::SeqCst) {
        0 => ApprovalDecision::ApproveAlways,
        1 => ApprovalDecision::DenyWith("use trash instead".into()),
        _ => ApprovalDecision::Deny,
    });
    let mut events = Vec::new();
    run(
        wire,
        &request(HarnessMode::Build, Some(hook)),
        false,
        &mut collect(&mut events),
    )
    .unwrap();
}

#[test]
fn ask_user_question_returns_answers_keyed_by_question_text() {
    let questions = json!({"questions": [
        {"question": "How should I format the output?", "header": "Format", "multiSelect": false,
         "options": [{"label": "Summary", "description": "Brief overview of key points"},
                     {"label": "Detailed", "description": "Full explanation with detail"}]},
        {"question": "Which sections should I include?", "header": "Sections", "multiSelect": true,
         "options": [{"label": "Introduction", "description": "Opening context"},
                     {"label": "Conclusion", "description": "Final summary"}]}]});
    let sent = questions.clone();
    let wire = connect(move |mut agent| {
        read_user_message(&mut agent);
        let reply = permission(&mut agent, "q1", "AskUserQuestion", sent.clone(), json!({}));
        assert_eq!(reply["response"]["behavior"], "allow");
        let updated = &reply["response"]["updatedInput"];
        assert_eq!(updated["questions"], sent["questions"]);
        assert_eq!(
            updated["answers"]["How should I format the output?"],
            "Summary"
        );
        assert_eq!(
            updated["answers"]["Which sections should I include?"],
            "Introduction, Conclusion"
        );
        let freeform = permission(&mut agent, "q2", "AskUserQuestion", sent.clone(), json!({}));
        assert_eq!(
            freeform["response"]["updatedInput"]["response"],
            "just do the simple one"
        );
        let dismissed = permission(&mut agent, "q3", "AskUserQuestion", sent.clone(), json!({}));
        assert_eq!(dismissed["response"]["behavior"], "deny");
        result(&mut agent, "done");
    });
    let step = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (hook, seen) = recording_hook(move |request| {
        let ApprovalKind::Questions(questions) = &request.kind else {
            return ApprovalDecision::Deny;
        };
        match step.fetch_add(1, Ordering::SeqCst) {
            0 => ApprovalDecision::Answers(vec![
                QuestionAnswer {
                    id: questions[0].id.clone(),
                    question: questions[0].question.clone(),
                    answers: vec!["Summary".into()],
                },
                QuestionAnswer {
                    id: questions[1].id.clone(),
                    question: questions[1].question.clone(),
                    answers: vec!["Introduction".into(), "Conclusion".into()],
                },
            ]),
            1 => ApprovalDecision::DenyWith("just do the simple one".into()),
            _ => ApprovalDecision::Deny,
        }
    });
    let mut events = Vec::new();
    run(
        wire,
        &request(HarnessMode::Build, Some(hook)),
        false,
        &mut collect(&mut events),
    )
    .unwrap();
    let seen = seen.lock().unwrap();
    let ApprovalKind::Questions(shown) = &seen[0].kind else {
        panic!("questions")
    };
    assert_eq!(shown.len(), 2);
    assert!(shown[1].multi_select);
    assert_eq!(shown[0].header, "Format");
}

#[test]
fn exit_plan_mode_is_a_plan_review() {
    let wire = connect(|mut agent| {
        read_user_message(&mut agent);
        let plan = json!({"plan": "# Plan\n1. Add the failing test\n2. Fix the bug"});
        let approved = permission(&mut agent, "p1", "ExitPlanMode", plan.clone(), json!({}));
        assert_eq!(approved["response"]["behavior"], "allow");
        let kept = permission(&mut agent, "p2", "ExitPlanMode", plan, json!({}));
        assert_eq!(kept["response"]["behavior"], "deny");
        assert!(
            kept["response"]["message"]
                .as_str()
                .unwrap()
                .contains("split step 2")
        );
        result(&mut agent, "ok");
    });
    let step = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (hook, seen) = recording_hook(move |_| {
        if step.fetch_add(1, Ordering::SeqCst) == 0 {
            ApprovalDecision::Approve
        } else {
            ApprovalDecision::DenyWith("split step 2".into())
        }
    });
    let mut events = Vec::new();
    run(
        wire,
        &request(HarnessMode::Plan, Some(hook)),
        false,
        &mut collect(&mut events),
    )
    .unwrap();
    let seen = seen.lock().unwrap();
    assert!(
        matches!(&seen[0].kind, ApprovalKind::PlanReview { markdown } if markdown.contains("Fix the bug"))
    );
}

#[test]
fn edit_gets_a_diff_preview_and_partial_hunks_rewrite_the_input() {
    let dir = std::env::temp_dir().join(format!("lumen-claude-edit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("f.txt");
    let original: String = (1..=40).map(|n| format!("line {n}\n")).collect();
    std::fs::write(&file, &original).unwrap();
    let path = file.to_string_lossy().to_string();
    let wire = {
        let path = path.clone();
        connect(move |mut agent| {
            read_user_message(&mut agent);
            let content: String = (1..=40)
                .map(|n| {
                    if n == 2 || n == 39 {
                        format!("LINE {n}\n")
                    } else {
                        format!("line {n}\n")
                    }
                })
                .collect();
            let reply = permission(
                &mut agent,
                "e1",
                "Write",
                json!({"file_path": path, "content": content}),
                json!({}),
            );
            let kept = reply["response"]["updatedInput"]["content"]
                .as_str()
                .unwrap()
                .to_string();
            assert!(kept.contains("LINE 2\n"), "selected hunk applied");
            assert!(
                kept.contains("line 39\n") && !kept.contains("LINE 39"),
                "other hunk left alone"
            );
            result(&mut agent, "ok");
        })
    };
    let (hook, seen) = recording_hook(|request| {
        let preview = request.preview.as_ref().expect("preview");
        assert_eq!(preview.files[0].hunks.len(), 2);
        ApprovalDecision::ApproveHunks(vec![preview.files[0].hunks[0].id.clone()])
    });
    let mut req = request(HarnessMode::Build, Some(hook));
    req.cwd = dir.clone();
    let mut events = Vec::new();
    run(wire, &req, false, &mut collect(&mut events)).unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        original,
        "the client never writes the file itself"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancel_sends_interrupt_and_denies_pending_prompts() {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let wire = connect(move |mut agent| {
        read_user_message(&mut agent);
        agent.send(
            json!({"type": "control_request", "request_id": "pend", "request": {
            "subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "sleep 100"}}}),
        );
        tx.send(()).unwrap();
        let mut denied = false;
        let mut interrupted = false;
        while !(denied && interrupted) {
            let message = agent.read().unwrap();
            if message["type"] == "control_response" && message["response"]["request_id"] == "pend"
            {
                assert_eq!(message["response"]["response"]["behavior"], "deny");
                assert_eq!(message["response"]["response"]["interrupt"], true);
                denied = true;
            }
            if message["type"] == "control_request" && message["request"]["subtype"] == "interrupt"
            {
                interrupted = true;
            }
        }
        agent.send(json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "result": ""}));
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
    let result = run(wire, &req, false, &mut collect(&mut events));
    assert!(matches!(result, Err(ProviderError::Cancelled)));
}

#[test]
fn crash_before_result_is_reported() {
    let wire = connect(|mut agent| {
        read_user_message(&mut agent);
        init(&mut agent);
    });
    let mut events = Vec::new();
    let result = run(
        wire,
        &request(HarnessMode::Build, None),
        false,
        &mut collect(&mut events),
    );
    assert!(
        matches!(result, Err(ProviderError::Other(ref m)) if m.contains("Claude Code exited unexpectedly"))
    );
}

#[test]
fn unknown_control_requests_get_an_error_response() {
    let wire = connect(|mut agent| {
        read_user_message(&mut agent);
        agent.send(
            json!({"type": "control_request", "request_id": "h1", "request": {
            "subtype": "mystery", "callback_id": "x", "input": {}}}),
        );
        let reply = loop {
            let message = agent.read().unwrap();
            if message["type"] == "control_response" && message["response"]["request_id"] == "h1" {
                break message;
            }
        };
        assert_eq!(reply["response"]["subtype"], "error");
        result(&mut agent, "ok");
    });
    let mut events = Vec::new();
    run(
        wire,
        &request(HarnessMode::Build, None),
        false,
        &mut collect(&mut events),
    )
    .unwrap();
}

#[test]
fn a_missing_conversation_on_resume_asks_the_caller_to_start_fresh() {
    let wire = connect(|mut agent| {
        read_user_message(&mut agent);
        agent.send(
            json!({"type": "result", "subtype": "error_during_execution", "is_error": true,
            "result": "No conversation found with session ID: sess-old", "session_id": "x"}),
        );
    });
    let mut req = request(HarnessMode::Build, None);
    req.agent_session = Some(Arc::new(AgentSession::new(Some("sess-old".into()))));
    let mut events = Vec::new();
    let outcome = run_collecting(wire, &req, true, &mut collect(&mut events));
    assert!(matches!(outcome, Outcome::ResumeFailed));
    assert!(
        !events.iter().any(|e| matches!(e, ChatEvent::Error(_))),
        "the failed resume is retried, not shown as an error"
    );

    // The same text without --resume is an ordinary error.
    let wire = connect(|mut agent| {
        read_user_message(&mut agent);
        agent.send(
            json!({"type": "result", "subtype": "error_during_execution", "is_error": true,
            "result": "No conversation found with session ID: sess-old"}),
        );
    });
    let mut events = Vec::new();
    let outcome = run_collecting(
        wire,
        &request(HarnessMode::Build, None),
        false,
        &mut collect(&mut events),
    );
    assert!(matches!(outcome, Outcome::Finished(Err(_))));
    assert!(events.iter().any(|e| matches!(e, ChatEvent::Error(_))));
}

fn control_reply(agent: &mut FakeAgent, id: &str, request: Value) -> Value {
    agent.send(json!({"type": "control_request", "request_id": id, "request": request}));
    loop {
        let message = agent.read().expect("client hung up");
        if message["type"] == "control_response" && message["response"]["request_id"] == id {
            return message["response"].clone();
        }
    }
}

#[test]
fn a_hook_callback_gets_the_carry_on_answer() {
    let wire = connect(|mut agent| {
        read_user_message(&mut agent);
        let reply = control_reply(
            &mut agent,
            "h1",
            json!({"subtype": "hook_callback", "callback_id": "cb_0", "input": {"hook_event_name": "PreToolUse"}}),
        );
        assert_eq!(reply["subtype"], "success");
        assert_eq!(reply["response"], json!({}));
        result(&mut agent, "ok");
    });
    let mut events = Vec::new();
    run(
        wire,
        &request(HarnessMode::Build, None),
        false,
        &mut collect(&mut events),
    )
    .unwrap();
}

#[test]
fn an_mcp_form_becomes_a_question_card_and_the_answer_is_typed() {
    let (hook, seen) = recording_hook(|_| {
        ApprovalDecision::Answers(vec![
            QuestionAnswer {
                id: "env".into(),
                question: String::new(),
                answers: vec!["staging".into()],
            },
            QuestionAnswer {
                id: "dry".into(),
                question: String::new(),
                answers: vec!["Yes".into()],
            },
        ])
    });
    let wire = connect(|mut agent| {
        read_user_message(&mut agent);
        let reply = control_reply(
            &mut agent,
            "e1",
            json!({"subtype": "elicitation", "mcp_server_name": "deploy", "message": "Pick a target",
            "mode": "form", "requested_schema": {"type": "object", "properties": {
                "env": {"type": "string", "enum": ["staging", "prod"]},
                "dry": {"type": "boolean"}}}}),
        );
        assert_eq!(reply["subtype"], "success");
        assert_eq!(reply["response"]["action"], "accept");
        assert_eq!(reply["response"]["content"]["env"], "staging");
        assert_eq!(reply["response"]["content"]["dry"], true);
        result(&mut agent, "ok");
    });
    let mut events = Vec::new();
    run(
        wire,
        &request(HarnessMode::Build, Some(hook)),
        false,
        &mut collect(&mut events),
    )
    .unwrap();
    let asked = seen.lock().unwrap();
    assert_eq!(asked.len(), 1);
    let ApprovalKind::Questions(questions) = &asked[0].kind else {
        panic!("expected a question card, got {:?}", asked[0].kind);
    };
    assert_eq!(questions.len(), 2);
    assert!(questions[0].question.contains("Pick a target"));
}

#[test]
fn a_field_less_mcp_form_is_a_yes_no_and_a_link_request_shows_its_url() {
    for (request_body, answer, expected_action, expect_in_question) in [
        (
            json!({"subtype": "elicitation", "mcp_server_name": "db", "message": "Run the migration?",
                "mode": "form", "requested_schema": {"type": "object", "properties": {}}}),
            "Accept",
            "accept",
            "Run the migration?",
        ),
        (
            json!({"subtype": "elicitation", "mcp_server_name": "db", "message": "Run the migration?"}),
            "Decline",
            "decline",
            "Run the migration?",
        ),
        (
            json!({"subtype": "elicitation", "mcp_server_name": "auth", "message": "Sign in",
                "mode": "url", "url": "https://auth.test/login", "elicitation_id": "x1"}),
            "Accept",
            "accept",
            "https://auth.test/login",
        ),
    ] {
        let (hook, seen) = recording_hook(move |_| {
            ApprovalDecision::Answers(vec![QuestionAnswer {
                id: "confirm".into(),
                question: String::new(),
                answers: vec![answer.into()],
            }])
        });
        let wire = connect(move |mut agent| {
            read_user_message(&mut agent);
            let reply = control_reply(&mut agent, "e1", request_body);
            assert_eq!(reply["response"]["action"], expected_action);
            result(&mut agent, "ok");
        });
        let mut events = Vec::new();
        run(
            wire,
            &request(HarnessMode::Build, Some(hook)),
            false,
            &mut collect(&mut events),
        )
        .unwrap();
        let asked = seen.lock().unwrap();
        let ApprovalKind::Questions(questions) = &asked[0].kind else {
            panic!("expected a question card");
        };
        assert!(
            questions[0].question.contains(expect_in_question),
            "{}",
            questions[0].question
        );
        assert_eq!(questions[0].options.len(), 2);
    }
}

#[test]
fn elicitations_without_anyone_to_ask_or_after_dismissal_are_declined_or_cancelled() {
    // No approval hook: decline.
    let wire = connect(|mut agent| {
        read_user_message(&mut agent);
        let reply = control_reply(
            &mut agent,
            "e1",
            json!({"subtype": "elicitation", "mcp_server_name": "x", "message": "hi", "mode": "form"}),
        );
        assert_eq!(reply["response"]["action"], "decline");
        // A mode this client does not know.
        let reply = control_reply(
            &mut agent,
            "e2",
            json!({"subtype": "elicitation", "mcp_server_name": "x", "message": "hi", "mode": "telepathy"}),
        );
        assert_eq!(reply["response"]["action"], "decline");
        result(&mut agent, "ok");
    });
    let mut events = Vec::new();
    run(
        wire,
        &request(HarnessMode::Build, None),
        false,
        &mut collect(&mut events),
    )
    .unwrap();
    // Dismissed card: cancel.
    let (hook, _) = recording_hook(|_| ApprovalDecision::Approve);
    let wire = connect(|mut agent| {
        read_user_message(&mut agent);
        let reply = control_reply(
            &mut agent,
            "e1",
            json!({"subtype": "elicitation", "mcp_server_name": "x", "message": "ok?", "mode": "form"}),
        );
        assert_eq!(reply["response"]["action"], "cancel");
        result(&mut agent, "ok");
    });
    let mut events = Vec::new();
    run(
        wire,
        &request(HarnessMode::Build, Some(hook)),
        false,
        &mut collect(&mut events),
    )
    .unwrap();
}
