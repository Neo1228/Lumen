//! The administrator policy against the ways around it: turns, tools, hooks and servers.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use lumen_common::admin_policy::{AdminPolicy, scoped};
use lumen_common::testutil::TestDir;
use serde_json::json;

use crate::native::{ToolOutcome, execute_tool, request_approval};
use crate::{
    ApprovalDecision, ApprovalHook, ApprovalRequest, ChatEvent, ChatRequest, Effort, HarnessMode,
    ModelSpec, ProviderRegistry,
};

fn policy(body: &str) -> AdminPolicy {
    let policy = AdminPolicy::parse(Path::new("/policy.json"), body);
    assert_eq!(policy.warning(), None, "{body}");
    policy
}

fn fake(provider: &str, responder: crate::FakeResponder) -> (TestDir, ProviderRegistry) {
    let dir = TestDir::with_prefix("lumen-admin", "registry");
    let mut registry = ProviderRegistry::discover_in(&dir.join("data"));
    let spec = ModelSpec {
        provider: provider.to_string(),
        provider_label: provider.to_string(),
        id: "policy-model".to_string(),
        label: "policy-model".to_string(),
        efforts: Effort::for_provider(provider),
        available: true,
        note: String::new(),
        agentic: true,
    };
    registry.add_fake_model(spec, responder);
    (dir, registry)
}

fn turn(provider: &str, mode: HarnessMode) -> ChatRequest {
    ChatRequest {
        provider: provider.to_string(),
        model: "policy-model".to_string(),
        mode,
        ..ChatRequest::for_test()
    }
}

#[test]
fn a_refused_provider_or_mode_never_reaches_the_model() {
    let _policy = scoped(policy(
        r#"{"version":1,"providers":["claude-cli"],"permissionModes":["plan","build"]}"#,
    ));
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let responder: crate::FakeResponder = Arc::new(move |_, _| {
        seen.fetch_add(1, Ordering::SeqCst);
    });
    for (provider, mode) in [
        ("claude-cli", HarnessMode::Full),
        ("claude-cli", HarnessMode::AcceptEdits),
        ("codex-cli", HarnessMode::Plan),
    ] {
        let (_dir, registry) = fake(provider, Arc::clone(&responder));
        let mut errors = Vec::new();
        let result = registry.send(&turn(provider, mode), &mut |event| {
            if let ChatEvent::Error(text) = event {
                errors.push(text.message);
            }
        });
        assert!(result.is_err(), "{provider} {mode:?}");
        assert!(errors[0].contains("administrator"), "{errors:?}");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let (_dir, registry) = fake("claude-cli", responder);
    let answered = ChatRequest {
        approval: Some(crate::auto_approve_hook()),
        ..turn("claude-cli", HarnessMode::Build)
    };
    let allowed = registry.send(&answered, &mut |_| {});
    assert!(allowed.is_ok(), "{allowed:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn an_agent_cli_cannot_be_approved_past_the_policy() {
    let _policy = scoped(policy(r#"{"version":1,"deniedCommands":["curl"]}"#));
    let answers = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&answers);
    let responder: crate::FakeResponder = Arc::new(move |request: &ChatRequest, _| {
        let hook = request.approval.as_ref().unwrap();
        let ask = |detail: &str| hook(ApprovalRequest::tool("Bash", detail));
        sink.lock()
            .unwrap()
            .push((ask("/usr/bin/curl x"), ask("npm test")));
    });
    let (_dir, registry) = fake("claude-cli", responder);
    let always: ApprovalHook = Arc::new(|_| ApprovalDecision::ApproveAlways);
    // A hook that says yes to everything, and no hook at all in the bypass mode.
    for approval in [Some(always), None] {
        let request = ChatRequest {
            approval,
            ..turn("claude-cli", HarnessMode::Full)
        };
        registry.send(&request, &mut |_| {}).unwrap();
    }
    for (denied, other) in answers.lock().unwrap().iter() {
        assert!(
            matches!(denied, ApprovalDecision::DenyWith(_)),
            "{denied:?}"
        );
        // "Always allow" would let later calls skip the question.
        assert_eq!(*other, ApprovalDecision::Approve);
    }
    assert_eq!(answers.lock().unwrap().len(), 2);
}

#[test]
fn the_built_in_agent_refuses_without_asking_even_with_full_access() {
    let _policy = scoped(policy(
        r#"{"version":1,"deniedCommands":["touch"],"deniedTools":["write_file"]}"#,
    ));
    let dir = TestDir::with_prefix("lumen-admin", "tools");
    let root = dir.canonical();
    let root: &Path = &root;
    for (tool, args) in [
        ("run_command", json!({"command": "touch marker"})),
        ("run_command", json!({"command": "sh -c 'tou''ch marker'"})),
        ("write_file", json!({"path": "marker", "content": "x"})),
        // Another tool that writes files is the same thing.
        ("edit", json!({"path": "marker", "content": "x"})),
    ] {
        let outcome = execute_tool(root, HarnessMode::Full, tool, &args);
        assert!(
            matches!(&outcome, ToolOutcome::Denied(reason) if reason.contains("administrator")),
            "{tool} {args}"
        );
    }
    assert!(!root.join("marker").exists());
    let hook: ApprovalHook = Arc::new(|_| panic!("a denied tool must not be offered"));
    assert!(
        request_approval(
            HarnessMode::Build,
            "write_file",
            &json!({}),
            "d".into(),
            None,
            Some(&hook),
            None
        )
        .is_err()
    );
}

#[test]
fn unlisted_mcp_servers_are_neither_started_nor_handed_to_agent_clis() {
    let _policy = scoped(policy(
        r#"{"version":1,"mcpServers":[{"name":"files","command":"/opt/files"}]}"#,
    ));
    // The allowed name with another program.
    let parsed = crate::parse_mcp_config(
        r#"{"mcpServers":{"files":{"command":"/tmp/files"},"other":{"url":"http://127.0.0.1:1"}}}"#,
    );
    assert_eq!(parsed.servers.len(), 2);
    let request = ChatRequest {
        mode: HarnessMode::Build,
        mcp_servers: parsed.servers.clone(),
        ..ChatRequest::for_test()
    };
    assert!(crate::agentproto::lumen_mcp::servers_in(None, &request).is_empty());
    let manager = crate::mcp::McpManager::start_with_config(&std::env::temp_dir(), parsed);
    assert!(
        manager
            .warnings()
            .iter()
            .filter(|warning| warning.contains("administrator"))
            .count()
            == 2,
        "{:?}",
        manager.warnings()
    );
}

/// Screening installs a hook, which moves an agent CLI from its one-shot call to its
/// interactive protocol: a call that only reads and has nobody to ask keeps the one-shot.
#[test]
fn a_deny_rule_leaves_side_calls_and_unattended_plan_turns_without_a_hook() {
    let _policy = scoped(policy(r#"{"version":1,"deniedCommands":["curl"]}"#));
    let hooked = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&hooked);
    let responder: crate::FakeResponder = Arc::new(move |request: &ChatRequest, _| {
        seen.lock().unwrap().push(request.approval.is_some());
    });
    let (_dir, registry) = fake("codex-cli", responder);
    let side = ChatRequest {
        side: true,
        ..turn("codex-cli", HarnessMode::Plan)
    };
    for request in [
        side,
        turn("codex-cli", HarnessMode::Plan),
        turn("codex-cli", HarnessMode::Full),
    ] {
        let _ = registry.send_recorded(&request, &Default::default(), &mut |_| {});
    }
    assert_eq!(*hooked.lock().unwrap(), [false, false, true]);
}
