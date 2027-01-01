use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};

use super::claude::{Outcome, run, run_collecting};
use super::testkit::{FakeAgent, collect, connect, deltas, recording_hook, request};
use crate::types::{
    AgentSession, ApprovalDecision, ApprovalKind, ChatEvent, HarnessMode, ProviderError,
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
        Some("Always allow this exact command in this session")
    );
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

#[cfg(unix)]
#[test]
fn an_agent_that_ignores_the_interrupt_is_killed_once_the_app_is_out_of_time() {
    use lumen_common::testutil::{TestDir, is_pid_alive, wait_for};

    let dir = TestDir::with_prefix("lumen-agent", "out-of-time");
    let mut command = lumen_common::proc::command("sh");
    // A child in the agent's group and one outside it.
    let script = "trap '' TERM; sleep 600 & a=$!; set -m; sleep 600 & b=$!; set +m; \
                  echo \"$$ $a $b\" > pids.new; mv pids.new pids; while :; do sleep 0.05; done";
    command.args(["-c", script]).current_dir(&*dir);
    let wire = super::wire::Wire::spawn(command).unwrap();
    let pids = || -> Vec<u32> {
        std::fs::read_to_string(dir.join("pids"))
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|pid| pid.parse().ok())
            .collect()
    };
    wait_for("the agent", || pids().len() == 3);
    let req = request(HarnessMode::Build, None);
    req.cancel.store(true, Ordering::Relaxed);
    lumen_common::proc::leave_by(Some(std::time::Instant::now()));
    let started = std::time::Instant::now();
    let result = run(wire, &req, false, &mut collect(&mut Vec::new()));
    lumen_common::proc::leave_by(None);
    assert!(matches!(result, Err(ProviderError::Cancelled)));
    assert!(
        started.elapsed() < super::CANCEL_GRACE,
        "it waited for the agent to leave"
    );
    wait_for("the agent and its children to be gone", || {
        !pids().into_iter().any(is_pid_alive)
    });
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

/// The CLI suggests a prefix, a whole tool or a mode; "always" grants the command, the domain or the
/// MCP tool its label names.
#[test]
fn always_grants_the_command_shown_not_what_the_cli_suggests() {
    let rule = |tool: &str, content: &str| {
        json!([{"type": "addRules", "behavior": "allow", "destination": "localSettings",
            "rules": [{"toolName": tool, "ruleContent": content}]}])
    };
    let wire = connect(move |mut agent| {
        read_user_message(&mut agent);
        for (id, tool, input, suggested, granted) in [
            (
                "a",
                "Bash",
                json!({"command": "npm test"}),
                rule("Bash", "npm:*"),
                Some(json!({"toolName": "Bash", "ruleContent": "npm test"})),
            ),
            (
                "b",
                "Bash",
                json!({"command": "ls *.rs"}),
                rule("Bash", "ls:*"),
                None,
            ),
            (
                "c",
                "WebFetch",
                json!({"url": "https://A.test:8443/x?y=https://b.test"}),
                rule("WebFetch", "domain:*"),
                Some(json!({"toolName": "WebFetch", "ruleContent": "domain:a.test"})),
            ),
            (
                "d",
                "Bash",
                json!({"command": "npm test"}),
                json!([{"type": "setMode", "mode": "acceptEdits", "destination": "session"}]),
                None,
            ),
            (
                "e",
                "WebFetch",
                json!({"url": "https://a.test@b.test/"}),
                rule("WebFetch", "domain:a.test"),
                None,
            ),
            (
                "f",
                "mcp__files__list",
                json!({"path": "."}),
                rule("mcp__files", ""),
                Some(json!({"toolName": "mcp__files__list"})),
            ),
            (
                "g",
                "mcp__files__delete_all",
                json!({}),
                rule("mcp__files__delete_all", ""),
                None,
            ),
            (
                "h",
                "Edit",
                json!({"file_path": "a.txt", "old_string": "", "new_string": "x"}),
                rule("Edit", ""),
                None,
            ),
        ] {
            let reply = permission(
                &mut agent,
                id,
                tool,
                input,
                json!({"permission_suggestions": suggested}),
            );
            let rules = &reply["response"]["updatedPermissions"];
            match granted {
                Some(rule) => {
                    assert_eq!(rules[0]["rules"], json!([rule]), "{id}");
                    assert_eq!(rules.as_array().map(Vec::len), Some(1), "{id}");
                }
                None => assert!(rules.is_null(), "{id}: {rules}"),
            }
        }
        result(&mut agent, "ok");
    });
    let (hook, seen) = recording_hook(|_| ApprovalDecision::ApproveAlways);
    let req = request(HarnessMode::Build, Some(hook));
    run(wire, &req, false, &mut |_| {}).unwrap();
    let seen = seen.lock().unwrap();
    let labels: Vec<Option<&str>> = seen.iter().map(|one| one.always_label.as_deref()).collect();
    assert_eq!(
        labels,
        [
            Some("Always allow this exact command in this project"),
            None,
            Some("Always allow reading a.test in this project"),
            None,
            None,
            Some("Always allow every call of files / list in this project"),
            None,
            None,
        ]
    );
}
