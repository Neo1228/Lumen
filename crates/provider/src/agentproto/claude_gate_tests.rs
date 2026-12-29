//! The workspace's gate hooks through Claude Code's hook protocol, against an in-process fake.

use lumen_common::testutil::TestDir;
use lumen_workspace::hooks;
use serde_json::{Value, json};

use super::claude::run;
use super::testkit::{FakeAgent, collect, connect, request};
use crate::mcp::TEST_STORE;
use crate::types::{ApprovalHook, HarnessMode, auto_approve_hook};

/// Send one control request and return the client's answer to it.
fn ask(agent: &mut FakeAgent, id: &str, body: Value) -> Value {
    agent.send(json!({"type": "control_request", "request_id": id, "request": body}));
    loop {
        let message = agent.read().expect("client hung up");
        if message["type"] == "control_response" && message["response"]["request_id"] == id {
            return message["response"]["response"].clone();
        }
    }
}

fn hook(agent: &mut FakeAgent, id: &str, event: &str, tool: &str, input: Value) -> Value {
    ask(
        agent,
        id,
        json!({"subtype": "hook_callback", "callback_id": "lumen", "input": {
            "hook_event_name": event, "tool_name": tool, "tool_input": input}}),
    )
}

#[test]
fn claude_takes_the_gates_as_hooks_and_cannot_skip_them() {
    let root = TestDir::with_prefix("lumen-claude-gate", "root").canonical();
    let data = TestDir::with_prefix("lumen-claude-gate", "data").canonical();
    std::fs::create_dir_all(root.join(".lumen")).expect("mkdir");
    std::fs::write(
        root.join(".lumen/hooks.json"),
        r#"{"on_pre_tool_use":[
            {"command":"echo not here >&2; exit 2","tools":["run_command"]},
            {"command":"echo '{\"decision\":\"ask\",\"reason\":\"r\"}'","tools":["web_fetch"]}],
          "on_stop":[{"command":"test -f done","retries":1}]}"#,
    )
    .expect("write");
    let pending = hooks::pending_trust(&data, &root).expect("pending");
    hooks::trust(&data, &pending).expect("trust");
    TEST_STORE.with(|store| *store.borrow_mut() = Some(data.to_path_buf()));

    let done = root.join("done");
    let wire = connect(move |mut agent| {
        let init = agent.expect_method_type("control_request");
        let hooks = &init["request"]["hooks"];
        assert!(hooks["PreToolUse"][0]["hookCallbackIds"][0].is_string());
        assert!(hooks["Stop"].is_array());
        agent.expect_method_type("user");
        // Claude's own name for the command tool is matched by the built-in one.
        let denied = hook(
            &mut agent,
            "h1",
            "PreToolUse",
            "Bash",
            json!({"command": "ls"}),
        );
        assert_eq!(denied["hookSpecificOutput"]["permissionDecision"], "deny");
        // "ask" is not answered by the approve-everything hook of unattended runs.
        let asked = hook(&mut agent, "h2", "PreToolUse", "WebFetch", json!({}));
        assert_eq!(asked["hookSpecificOutput"]["permissionDecision"], "deny");
        let quiet = hook(&mut agent, "h3", "PreToolUse", "Read", json!({}));
        assert_eq!(quiet, json!({}));
        let refused = hook(&mut agent, "h4", "Stop", "", json!({}));
        assert_eq!(refused["decision"], "block");
        std::fs::write(&done, "").expect("write");
        assert_eq!(hook(&mut agent, "h5", "Stop", "", json!({})), json!({}));
        agent.send(
            json!({"type": "result", "subtype": "success", "is_error": false,
            "result": "ok", "session_id": "s"}),
        );
    });
    let unattended: ApprovalHook = auto_approve_hook();
    let mut req = request(HarnessMode::Full, Some(unattended));
    req.cwd = root.to_path_buf();
    let mut events = Vec::new();
    run(wire, &req, false, &mut collect(&mut events)).expect("turn");
    TEST_STORE.with(|store| *store.borrow_mut() = None);
}
