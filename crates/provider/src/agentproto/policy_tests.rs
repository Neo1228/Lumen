//! The behaviour changes of `docs/architecture/policy.md`: the administrator's rules reach every
//! Codex and ACP call, and nothing runs that needs an answer nobody can give.

use std::path::Path;
use std::sync::mpsc;

use lumen_common::admin_policy::{AdminPolicy, scoped};
use serde_json::{Value, json};

use super::codex::run;
use super::testkit::{FakeAgent, collect, connect, recording_hook, request};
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

/// Who sends a turn with no window on screen, the hook they send and what happens. Orchestrated
/// tasks start the agent programs themselves (`lumen-orchestration`), not through this registry.
#[test]
fn headless_surfaces_are_refused_at_the_start_or_not_at_all() {
    use crate::{ChatRequest, ModelSpec, ProviderRegistry, auto_approve_hook, deny_all_hook};

    let approve = || Some(auto_approve_hook());
    let deny = || Some(deny_all_hook());
    let surfaces = [
        (
            "automation, approvals auto",
            approve(),
            HarnessMode::Build,
            true,
        ),
        (
            "`lumen ask` and remote stdio, approvals deny",
            deny(),
            HarnessMode::Build,
            true,
        ),
        ("bot nobody is watching", deny(), HarnessMode::Build, true),
        ("caller with no hook, Plan", None, HarnessMode::Plan, true),
        (
            "caller with no hook, full access",
            None,
            HarnessMode::Full,
            true,
        ),
        (
            "caller with no hook, Build",
            None,
            HarnessMode::Build,
            false,
        ),
        (
            "caller with no hook, Accept edits",
            None,
            HarnessMode::AcceptEdits,
            false,
        ),
    ];
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-headless", "registry");
    for provider in ["codex-cli", "claude-cli", "acp-fake"] {
        let mut registry = ProviderRegistry::discover_in(&dir);
        let spec = ModelSpec {
            provider: provider.to_owned(),
            provider_label: provider.to_owned(),
            id: "headless".to_owned(),
            label: "headless".to_owned(),
            efforts: vec![crate::Effort::Medium],
            available: true,
            note: String::new(),
            agentic: true,
        };
        registry.add_fake_model(spec, std::sync::Arc::new(|_: &ChatRequest, _| {}));
        for (surface, approval, mode, starts) in &surfaces {
            let turn = ChatRequest {
                provider: provider.to_owned(),
                model: "headless".to_owned(),
                mode: *mode,
                approval: approval.clone(),
                ..ChatRequest::for_test()
            };
            let result = registry.send(&turn, &mut |_| {});
            assert_eq!(result.is_ok(), *starts, "{provider}: {surface}: {result:?}");
            if let Err(error) = result {
                assert!(
                    error.to_string().contains("Set approvals to auto"),
                    "{error}"
                );
            }
        }
    }
}

/// Parity with the built-in agent, which asks about every shell command in Build mode, `ls`
/// included (it reads files with tools of its own, which do not ask).
#[test]
fn a_read_only_command_is_asked_about_by_codex_as_by_the_built_in_agent() {
    let (hook, asked) = recording_hook(|_| ApprovalDecision::Approve);
    let args = json!({"command": "ls"});
    let native = crate::native::request_approval(
        HarnessMode::Build,
        "run_command",
        &args,
        "run_command ls".to_owned(),
        None,
        Some(&hook),
        None,
    );
    assert!(native.is_ok());
    assert_eq!(asked.lock().unwrap().len(), 1, "the built-in agent asks");

    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        respond(
            &mut agent,
            &init["id"],
            json!({"userAgent": "codex/0.149.0"}),
        );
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
            "startedAtMs": 1, "command": "ls", "cwd": "/w"}}),
        );
        while let Some(message) = agent.read() {
            if message.get("id") == Some(&json!(7)) {
                assert_eq!(message["result"]["decision"], "accept");
                break;
            }
        }
        agent.send(
            json!({"method": "turn/completed", "params": {"threadId": "thr_1",
            "turn": {"id": "turn_1", "status": "completed", "items": []}}}),
        );
    });
    let mut events = Vec::new();
    let turn = request(HarnessMode::Build, Some(hook));
    run(wire, &turn, &mut collect(&mut events)).unwrap();
    assert_eq!(asked.lock().unwrap().len(), 2, "Codex asks too");
}

/// `untrusted` is what makes Codex ask. It left Codex's config files in 0.149; this fails when
/// the installed app server drops it as well. Run by `scripts/real-tools.sh`.
#[test]
#[ignore = "needs an installed codex"]
fn the_installed_codex_app_server_still_accepts_untrusted() {
    let Some(codex) = crate::config::find_on_path("codex") else {
        eprintln!("skipped: no codex on PATH");
        return;
    };
    let out = lumen_common::testutil::TestDir::with_prefix("lumen-codex", "schema");
    let status = lumen_common::proc::command(codex)
        .args(["app-server", "generate-json-schema", "--out"])
        .arg(out.to_path_buf())
        .status()
        .unwrap();
    assert!(status.success(), "{status}");
    let schema = std::fs::read_to_string(out.join("v2/ThreadStartParams.json")).unwrap();
    let schema: Value = serde_json::from_str(&schema).unwrap();
    let policies = schema["definitions"]["AskForApproval"].to_string();
    assert!(policies.contains("\"untrusted\""), "{policies}");
}
