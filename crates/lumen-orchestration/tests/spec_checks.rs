//! Check commands of a spec gate on every platform, without agent CLIs: the tasks are reported
//! done from outside, so only the checks run.

#![allow(clippy::expect_used, reason = "test assertions and fixtures")]

use std::path::Path;

use lumen_common::sandbox::{Level, Support, scoped_level, support};
use lumen_common::testutil::TestDir;
use lumen_orchestration::model::{AcceptanceSpec, Criterion, GateSpec, TaskSpec, TaskState};
use lumen_orchestration::{Orchestrator, Run};

/// A command of the system's own shell that ends with `code`.
fn exits(code: u8) -> Vec<String> {
    let (shell, flag) = if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("sh", "-c")
    };
    vec![shell.to_owned(), flag.to_owned(), format!("exit {code}")]
}

/// One task judged by `checks` and, when `approval` is set, one criterion without a command.
fn judged(tag: &str, checks: Vec<Vec<String>>, approval: bool) -> (Orchestrator, TestDir, Run) {
    let dir = TestDir::new(tag);
    let workspace = dir.join("work");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let mut criteria: Vec<Criterion> = checks
        .into_iter()
        .map(|check| Criterion {
            text: "the command ends well".to_owned(),
            check,
        })
        .collect();
    if approval {
        criteria.push(Criterion {
            text: "it reads well".to_owned(),
            check: Vec::new(),
        });
    }
    let spec = TaskSpec {
        id: "a".to_owned(),
        title: "Task a".to_owned(),
        prompt: "do it".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: vec![GateSpec::Spec(AcceptanceSpec {
            criteria,
            ..AcceptanceSpec::default()
        })],
        max_retries: Some(0),
        timeout_secs: None,
    };
    let mut orch = Orchestrator::open(&dir.join("data"));
    let id = orch
        .start_with_specs("goal", None, None, vec![spec], workspace)
        .expect("run")
        .meta
        .id;
    let run = orch.mark_done(&id, "a", true, None).expect("done");
    (orch, dir, run)
}

#[test]
fn a_check_passes_by_its_exit_code_and_the_approval_follows() {
    let (mut orch, _dir, run) = judged("checks-pass", vec![exits(0)], true);
    let task = run.task("a").expect("task");
    assert!(task.waits_for_person(), "{task:?}");
    assert!(task.judgement(1).is_some_and(|result| result.passed));
    let run = orch
        .gate_decision(&run.meta.id, "a", true, None)
        .expect("approve");
    assert_eq!(run.task("a").expect("task").state, TaskState::Passed);
}

#[test]
fn a_failing_check_or_a_rejection_fails_the_task() {
    let (_orch, _dir, run) = judged("checks-fail", vec![exits(0), exits(3)], true);
    let task = run.task("a").expect("task");
    assert_eq!(task.state, TaskState::Failed);
    assert_eq!(task.error.as_deref(), Some("spec gate failed: criteria 2"));

    let (mut orch, _dir, run) = judged("checks-rejected", vec![exits(0)], true);
    let run = orch
        .gate_decision(&run.meta.id, "a", false, Some("unclear"))
        .expect("reject");
    let task = run.task("a").expect("task");
    assert_eq!(task.state, TaskState::Failed);
    assert_eq!(task.error.as_deref(), Some("spec gate failed: criteria 2"));
}

#[test]
fn a_command_the_administrator_denies_does_not_run() {
    let _policy =
        lumen_common::admin_policy::scoped(lumen_common::admin_policy::AdminPolicy::parse(
            Path::new("/policy.json"),
            r#"{"version":1,"deniedCommands":["exit"]}"#,
        ));
    let (_orch, _dir, run) = judged("checks-denied", vec![exits(0)], false);
    let result = run.task("a").and_then(|task| task.judgement(1));
    assert!(
        result.is_some_and(|result| !result.passed && result.detail.contains("administrator")),
        "{result:?}"
    );
}

#[test]
fn a_check_does_not_run_when_the_chosen_sandbox_cannot_be_enforced() {
    if !matches!(support(), Support::Unavailable(_)) {
        return;
    }
    let _level = scoped_level(Level::Workspace);
    let (_orch, _dir, run) = judged("checks-unenforced", vec![exits(0)], false);
    let result = run.task("a").and_then(|task| task.judgement(1));
    assert!(
        result.is_some_and(|result| !result.passed && result.detail.contains("sandbox")),
        "{result:?}"
    );
}

/// A plugin that refuses every call whose command removes something.
#[cfg(unix)]
const NO_REMOVAL: &str = r#"#!/bin/sh
while IFS= read -r line; do
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
case "$line" in
*'"method":"exit"'*) exit 0 ;;
*'"method":"hook"'*'rm -r build'*) said='{"decision":"refuse","reason":"no removal"}' ;;
*) said='{"decision":"pass"}' ;;
esac
printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$said"
done
"#;

#[cfg(unix)]
#[test]
fn a_plugin_that_judges_calls_judges_check_commands() {
    use std::os::unix::fs::PermissionsExt as _;
    let shell = |line: &str| ["sh", "-c", line].map(str::to_owned).to_vec();
    for (line, passes) in [("true", true), ("rm -r build", false)] {
        let dir = TestDir::new("checks-plugin");
        let (data, workspace) = (dir.join("data"), dir.join("work"));
        std::fs::create_dir_all(workspace.join("build")).expect("workspace");
        let plugin = data.join("plugins/judge");
        std::fs::create_dir_all(&plugin).expect("plugin");
        let manifest = serde_json::json!({
            "manifestVersion": 2, "id": "judge", "name": "Judge", "version": "1.0.0",
            "execution": "command", "engines": {"lumen": ">=0.1.0"},
            "main": {"program": "./judge.sh"},
            "contributes": {"hooks": [{"event": "on_pre_tool_use", "onError": "deny"}]}
        });
        std::fs::write(plugin.join("lumen-plugin.json"), manifest.to_string()).expect("manifest");
        let program = plugin.join("judge.sh");
        std::fs::write(&program, NO_REMOVAL).expect("program");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("mode");
        let found = lumen_workspace::plugins::discover(&workspace, &data);
        lumen_workspace::plugins::v2::consent::grant_plugin(&data, &found[0]).expect("grant");
        let spec = TaskSpec {
            id: "a".to_owned(),
            title: "Task a".to_owned(),
            prompt: "do it".to_owned(),
            deps: Vec::new(),
            agent: String::new(),
            gates: vec![GateSpec::Spec(AcceptanceSpec {
                criteria: vec![Criterion {
                    text: "the command ends well".to_owned(),
                    check: shell(line),
                }],
                ..AcceptanceSpec::default()
            })],
            max_retries: Some(0),
            timeout_secs: None,
        };
        let mut orch = Orchestrator::open(&data);
        let run = orch.start_with_specs("goal", None, None, vec![spec], workspace.clone());
        let id = run.expect("run").meta.id;
        let run = orch.mark_done(&id, "a", true, None).expect("done");
        let task = run.task("a").expect("task");
        assert_eq!(task.state == TaskState::Passed, passes, "{task:?}");
        assert!(workspace.join("build").is_dir(), "nothing was removed");
        assert_eq!(
            format!("{task:?}").contains("no removal"),
            !passes,
            "{task:?}"
        );
    }
}
