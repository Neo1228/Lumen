//! The behaviour changes of `docs/architecture/policy.md`: the administrator's rules reach every
//! Codex and ACP call, and nothing runs that needs an answer nobody can give.

use std::path::Path;
use std::sync::mpsc;

use lumen_common::admin_policy::{AdminPolicy, scoped};
use serde_json::{Value, json};

use super::codex::run;
use super::testkit::{FakeAgent, collect, connect, request};
use crate::types::{ApprovalDecision, ApprovalRequest, HarnessMode};

fn deny_curl() -> AdminPolicy {
    AdminPolicy::parse(
        Path::new("/policy.json"),
        r#"{"version":1,"deniedCommands":["curl"]}"#,
    )
}

fn respond(agent: &mut FakeAgent, id: &Value, result: Value) {
    agent.send(json!({"id": id, "result": result}));
}

/// The approval policy Lumen starts a Codex thread with.
fn thread_approval(mode: HarnessMode) -> Value {
    let (tx, rx) = mpsc::channel();
    let wire = connect(move |mut agent| {
        let init = agent.expect_method("initialize");
        respond(&mut agent, &init["id"], json!({"userAgent": "codex/1.0"}));
        agent.expect_method("initialized");
        let thread = agent.expect_method("thread/start");
        let _ = tx.send(thread["params"]["approvalPolicy"].clone());
    });
    let mut events = Vec::new();
    let _ = run(wire, &request(mode, None), &mut collect(&mut events));
    rx.recv().unwrap()
}

/// The default approval choice, "Ask before tools run", with no gate hook or admin rule.
#[test]
fn codex_asks_before_it_edits_the_workspace() {
    for mode in [HarnessMode::Build, HarnessMode::AcceptEdits] {
        assert_eq!(thread_approval(mode), "untrusted", "{mode:?}");
    }
}

#[test]
fn codex_full_access_asks_when_commands_are_denied() {
    let _policy = scoped(deny_curl());
    assert_eq!(thread_approval(HarnessMode::Full), "untrusted");
}

#[test]
fn codex_build_asks_when_commands_are_denied() {
    let _policy = scoped(deny_curl());
    assert_eq!(thread_approval(HarnessMode::Build), "untrusted");
}

#[test]
fn acp_full_access_is_not_granted_on_the_command_line_when_commands_are_denied() {
    let _policy = scoped(deny_curl());
    let agent = super::acp::AcpAgent {
        label: "Antigravity".to_owned(),
        command: "agy".into(),
        args: vec!["acp".to_owned()],
        env: Vec::new(),
        quirks: super::acp_quirks::for_agent("antigravity"),
    };
    let args = super::acp::launch_args(&agent, &request(HarnessMode::Full, None));
    assert_eq!(args, ["acp"]);
}

#[test]
fn codex_declines_a_command_nobody_can_approve() {
    let (tx, rx) = mpsc::channel();
    let wire = connect(move |mut agent| {
        let init = agent.expect_method("initialize");
        respond(&mut agent, &init["id"], json!({"userAgent": "codex/1.0"}));
        agent.expect_method("initialized");
        let thread = agent.expect_method("thread/start");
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
        agent.send(
            json!({"id": 7, "method": "item/commandExecution/requestApproval",
            "params": {"threadId": "thr_1", "turnId": "turn_1", "itemId": "cmd1",
            "startedAtMs": 1, "command": "cargo test", "cwd": "/w"}}),
        );
        while let Some(message) = agent.read() {
            if message.get("id") == Some(&json!(7)) && message.get("method").is_none() {
                let _ = tx.send(message["result"]["decision"].clone());
                break;
            }
        }
        agent.send(
            json!({"method": "turn/completed", "params": {"threadId": "thr_1",
            "turn": {"id": "turn_1", "status": "completed", "items": []}}}),
        );
    });
    let mut events = Vec::new();
    let _ = run(
        wire,
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    );
    assert_eq!(rx.recv().unwrap(), "decline");
}

#[test]
fn a_screened_codex_turn_without_a_hook_refuses_tool_calls() {
    let policy = std::sync::Arc::new(deny_curl());
    let mut turn = request(HarnessMode::Build, None);
    turn.provider = "codex-cli".to_owned();
    let hook = crate::native::gate::screening(&turn, None, Some(policy))
        .approval
        .unwrap();
    let answer = hook(ApprovalRequest::tool(
        "run_command",
        "cargo test".to_owned(),
    ));
    assert!(matches!(answer, ApprovalDecision::Deny));
}

#[cfg(unix)]
#[test]
fn codex_exec_without_a_hook_does_not_run_in_build_mode() {
    let mut events = Vec::new();
    let turn = request(HarnessMode::Build, None);
    let program = Path::new("/usr/bin/true");
    let error = crate::codex::send_codex(program, &turn, &mut collect(&mut events)).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("cannot ask for approval per call"),
        "{error}"
    );
}

/// Without a hook, one-shot Claude Code would edit unasked (`--permission-mode acceptEdits`).
#[cfg(unix)]
#[test]
fn claude_without_a_hook_runs_only_in_plan_and_full_access() {
    for mode in [HarnessMode::Build, HarnessMode::AcceptEdits] {
        let mut events = Vec::new();
        let program = Path::new("/usr/bin/true");
        let turn = request(mode, None);
        let error =
            crate::claude::send_claude(program, &turn, &mut collect(&mut events)).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("cannot ask for approval per call"),
            "{mode:?}: {error}"
        );
    }
}

/// Managed Codex requirements can disallow `untrusted`, also with no gate hook or admin rule.
#[test]
fn a_refused_untrusted_policy_is_explained_and_the_turn_does_not_start() {
    let refusal = "invalid value for `approval_policy`: `UnlessTrusted` is not in the allowed set \
                   [OnRequest]";
    for reply in [
        json!({"error": {"code": -32600, "message": refusal}}),
        json!({"result": {"thread": {"id": "thr_1"}, "approvalPolicy": "on-request"}}),
    ] {
        let wire = connect(move |mut agent| {
            let init = agent.expect_method("initialize");
            respond(&mut agent, &init["id"], json!({"userAgent": "codex/1.0"}));
            agent.expect_method("initialized");
            let thread = agent.expect_method("thread/start");
            let mut reply = reply.clone();
            reply["id"] = thread["id"].clone();
            agent.send(reply);
            assert!(agent.read().is_none(), "no turn may start");
        });
        let mut events = Vec::new();
        let turn = request(HarnessMode::Build, None);
        let error = run(wire, &turn, &mut collect(&mut events)).unwrap_err();
        assert!(
            error.to_string().contains("ask before tools run"),
            "{error}"
        );
    }
}
