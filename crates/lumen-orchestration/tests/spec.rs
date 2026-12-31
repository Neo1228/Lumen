//! The spec gate with fake agent CLIs: bound checks, approvals by a person or a verification
//! session, the run's evidence ledger, and the policy, hook gates and sandbox around checks.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_common::testutil::TestDir;
use lumen_orchestration::model::{
    AcceptanceSpec, AgentConfig, Criterion, CriterionJudge, GateSpec, OrchestrationConfig, Run,
    RunState, SpecVerifier, TaskSpec, TaskState,
};
use lumen_orchestration::{Orchestrator, ledger, parse_plan};

const OK: &str = "echo '{\"status\":\"ok\",\"summary\":\"done\"}'";

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    lumen_common::testutil::write_script(&path, &format!("#!/bin/sh\n{body}\n"));
    path
}

fn agent(program: &Path) -> AgentConfig {
    AgentConfig {
        program: program.to_string_lossy().into_owned(),
        args: Vec::new(),
    }
}

/// An engine over its own data folder with a separate workspace for the tasks.
fn engine(
    tag: &str,
    worker: &str,
    reviewer: &str,
    retries: u32,
) -> (Orchestrator, TestDir, PathBuf) {
    let dir = TestDir::new(tag);
    let workspace = dir.join("work");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let data = dir.join("data");
    let mut orch = Orchestrator::open(&data);
    orch.save_config(OrchestrationConfig {
        worker_agent: agent(&script(&dir, "fake-worker", worker)),
        reviewer_agent: agent(&script(&dir, "fake-reviewer", reviewer)),
        max_retries: retries,
        timeout_secs: 30,
        ..OrchestrationConfig::default()
    })
    .expect("config");
    (orch, dir, workspace)
}

fn criterion(text: &str, check: &[&str]) -> Criterion {
    Criterion {
        text: text.to_owned(),
        check: check.iter().map(|word| (*word).to_owned()).collect(),
    }
}

fn task(criteria: Vec<Criterion>, verify: SpecVerifier) -> TaskSpec {
    TaskSpec {
        id: "a".to_owned(),
        title: "Task a".to_owned(),
        prompt: "make the file".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: vec![GateSpec::Spec(AcceptanceSpec {
            goal: "the file exists".to_owned(),
            non_goals: vec!["renaming anything".to_owned()],
            criteria,
            verify,
        })],
        max_retries: None,
        timeout_secs: None,
    }
}

fn start(orch: &mut Orchestrator, workspace: &Path, spec: TaskSpec) -> String {
    orch.start_with_specs("goal", None, None, vec![spec], workspace.to_path_buf())
        .expect("run")
        .meta
        .id
}

fn tick_until(orch: &mut Orchestrator, run_id: &str, done: impl Fn(&Run) -> bool) -> Run {
    let started = Instant::now();
    loop {
        let run = orch.tick(run_id).expect("tick").run;
        if done(&run) {
            return run;
        }
        assert!(started.elapsed() < Duration::from_secs(120), "{run:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn ledger_lines(orch: &Orchestrator, run_id: &str) -> Vec<serde_json::Value> {
    std::fs::read_to_string(ledger::path(orch.store().data_dir(), run_id))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).expect("ledger line"))
        .collect()
}

#[test]
fn bound_checks_pass_then_a_person_approves_the_rest() {
    let (mut orch, _dir, workspace) = engine("spec-person", &format!("touch made\n{OK}"), OK, 0);
    let run_id = start(
        &mut orch,
        &workspace,
        task(
            vec![
                criterion("the file is made", &["sh", "-c", "test -f made"]),
                criterion("it reads well, key AKIAABCDEFGHIJKLMNOP", &[]),
            ],
            SpecVerifier::Person,
        ),
    );
    let run = tick_until(&mut orch, &run_id, |run| {
        run.task("a").is_some_and(|task| task.waits_for_person())
    });
    let waiting = run.task("a").expect("task");
    assert_eq!(waiting.state, TaskState::Review);
    let checked = waiting.judgement(1).expect("checked");
    assert!(checked.passed && checked.by == CriterionJudge::Check);
    assert!(waiting.judgement(2).is_none());

    // A restart leaves a task that only waits for a person as it is.
    assert!(orch.recover(&run_id).expect("recover").is_empty());
    let run = orch.run(&run_id).expect("run");
    assert_eq!(run.task("a").expect("task").state, TaskState::Review);
    assert_eq!(run.state, RunState::Running);

    let run = orch
        .gate_decision(&run_id, "a", true, Some("read it"))
        .expect("approve");
    let passed = run.task("a").expect("task");
    assert_eq!(passed.state, TaskState::Passed);
    let approved = passed.judgement(2).expect("approved");
    assert!(approved.passed && approved.by == CriterionJudge::Person);
    assert_eq!(run.state, RunState::Completed);

    let lines = ledger_lines(&orch, &run_id);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["kind"], "criterion");
    assert_eq!(lines[0]["command"], "sh -c 'test -f made'");
    assert_eq!(lines[1]["by"], "person");
    assert!(!lines[1].to_string().contains("AKIAABCDEFGHIJKLMNOP"));
}

#[test]
fn a_failed_check_fails_the_attempt_and_no_approval_overrides_it() {
    let worker = format!("echo \"$1\" >> prompts\n{OK}");
    let (mut orch, _dir, workspace) = engine("spec-fail", &worker, OK, 1);
    let spec = task(
        vec![
            criterion("the file is made", &["sh", "-c", "test -f made"]),
            criterion("it reads well", &[]),
        ],
        SpecVerifier::Person,
    );
    let run_id = start(&mut orch, &workspace, spec.clone());
    let run = orch.drive(&run_id, 120, 20, false).expect("drive");
    let failed = run.task("a").expect("task");
    assert_eq!(failed.state, TaskState::Failed);
    assert_eq!(failed.attempts, 2);
    assert_eq!(
        failed.error.as_deref(),
        Some("spec gate failed: criteria 1")
    );
    assert!(orch.gate_decision(&run_id, "a", true, None).is_err());
    let prompts = std::fs::read_to_string(workspace.join("prompts")).expect("prompts");
    assert!(prompts.contains("1. the file is made (checked by `sh -c 'test -f made'`)"));
    assert!(prompts.contains("Not a goal: renaming anything"));
    assert!(prompts.contains("The last attempt failed"));

    // While the checks are still owed, an approval is refused.
    let run_id = start(&mut orch, &workspace, spec);
    let (run, next) = orch.record_done(&run_id, "a", true, None).expect("done");
    assert_eq!(run.task("a").expect("task").state, TaskState::Verifying);
    let refused = orch
        .record_gate(&run_id, "a", true, None)
        .expect_err("refused");
    assert!(refused.to_string().contains("have not all passed"));
    assert!(next.is_some());
}

#[test]
fn a_verification_session_must_approve_every_unbound_criterion_by_number() {
    let reviewer = "echo \"$1\" > verifier-prompt\necho '{\"criteria\":[{\"number\":2,\"approved\":true,\"note\":\"read\"}]}'";
    let (mut orch, _dir, workspace) = engine("spec-session", OK, reviewer, 0);
    let criteria = vec![
        criterion("the check passes", &["true"]),
        criterion("it reads well", &[]),
    ];
    let run_id = start(
        &mut orch,
        &workspace,
        task(criteria.clone(), SpecVerifier::Session),
    );
    let run = orch.drive(&run_id, 120, 20, false).expect("drive");
    let passed = run.task("a").expect("task");
    assert_eq!(passed.state, TaskState::Passed, "{passed:?}");
    assert_eq!(
        passed.judgement(2).map(|result| result.by),
        Some(CriterionJudge::Session)
    );
    let prompt = std::fs::read_to_string(workspace.join("verifier-prompt")).expect("prompt");
    assert!(prompt.contains("independent verifier"));
    assert!(prompt.contains("Judge criteria 2;"));

    let mut more = criteria;
    more.push(criterion("it is documented", &[]));
    let run_id = start(&mut orch, &workspace, task(more, SpecVerifier::Session));
    let run = orch.drive(&run_id, 120, 20, false).expect("drive");
    let failed = run.task("a").expect("task");
    assert_eq!(failed.state, TaskState::Failed);
    assert_eq!(
        failed.error.as_deref(),
        Some("spec gate failed: criteria 3")
    );
}

/// Judge one checked criterion on this thread and return its result.
fn check_once(orch: &mut Orchestrator, workspace: &Path, check: &[&str]) -> (bool, String) {
    let run_id = start(
        orch,
        workspace,
        task(vec![criterion("checked", check)], SpecVerifier::Person),
    );
    let run = orch.mark_done(&run_id, "a", true, None).expect("done");
    let result = run
        .task("a")
        .and_then(|task| task.judgement(1))
        .expect("judged");
    (result.passed, result.detail.clone())
}

#[test]
fn the_admin_policy_and_trusted_hook_gates_apply_to_check_commands() {
    let (mut orch, _dir, workspace) = engine("spec-policy", OK, OK, 0);
    {
        let _policy =
            lumen_common::admin_policy::scoped(lumen_common::admin_policy::AdminPolicy::parse(
                Path::new("/policy.json"),
                r#"{"version":1,"deniedCommands":["touch"]}"#,
            ));
        let (passed, detail) = check_once(&mut orch, &workspace, &["sh", "-c", "touch denied"]);
        assert!(!passed && detail.contains("administrator"), "{detail}");
        assert!(!workspace.join("denied").exists());
    }
    std::fs::create_dir_all(workspace.join(".lumen")).expect("folder");
    std::fs::write(
        workspace.join(".lumen/hooks.json"),
        r#"{"on_pre_tool_use":[{"command":"echo no touching >&2; exit 2","tools":["run_command"]}]}"#,
    )
    .expect("hooks");
    let data = orch.store().data_dir().to_path_buf();
    let pending = lumen_workspace::hooks::pending_trust(&data, &workspace).expect("pending");
    lumen_workspace::hooks::trust(&data, &pending).expect("trust");
    // Accepting in the app also records the folder review, which a run asks for.
    let seen = lumen_workspace::folder_review::review(&data, &workspace);
    lumen_workspace::folder_review::record(&data, &workspace, &seen).expect("review");
    let (passed, detail) = check_once(&mut orch, &workspace, &["sh", "-c", "echo > hooked"]);
    assert!(!passed && detail.contains("no touching"), "{detail}");
    assert!(!workspace.join("hooked").exists());
}

#[test]
fn check_commands_run_under_the_command_sandbox() {
    use lumen_common::sandbox::{Level, Support, scoped_level, support};
    if matches!(support(), Support::Unavailable(_)) {
        return;
    }
    let (mut orch, _dir, workspace) = engine("spec-sandbox", OK, OK, 0);
    let held = orch.store().data_dir().join("held");
    std::fs::write(&held, "kept-contents").expect("held");
    let held = held.to_string_lossy().into_owned();
    assert!(check_once(&mut orch, &workspace, &["cat", &held]).0);
    let _level = scoped_level(Level::Workspace);
    // Lumen's own folder is hidden from a confined command.
    let (passed, detail) = check_once(&mut orch, &workspace, &["cat", &held]);
    assert!(!passed && !detail.contains("kept-contents"), "{detail}");
    let (passed, detail) = check_once(&mut orch, &workspace, &["sh", "-c", "echo > inside"]);
    assert!(passed, "{detail}");
    assert!(workspace.join("inside").exists());
}

#[test]
fn a_plan_file_carries_a_spec_and_a_gate_without_criteria_is_refused() {
    let config = OrchestrationConfig::default();
    let tasks = parse_plan(
        r#"{"tasks":[{"id":"a","spec":{"goal":"g","non_goals":["n"],"verify":"session",
            "criteria":[{"text":"built","check":"cargo build"},{"text":"reads well"}]}}]}"#,
        &config,
    )
    .expect("plan");
    let GateSpec::Spec(spec) = &tasks[0].gates[0] else {
        panic!("{:?}", tasks[0].gates);
    };
    assert_eq!(spec.criteria[0].check, ["cargo", "build"]);
    assert_eq!(spec.unbound(), [2]);
    assert_eq!(spec.verify, SpecVerifier::Session);
    for plan in [
        r#"{"tasks":[{"id":"a","spec":{"criteria":[]}}]}"#,
        r#"{"tasks":[{"id":"a","spec":{"criteria":[{"text":" "}]}}]}"#,
        r#"{"tasks":[{"id":"a","gates":[{"kind":"spec","criteria":[{"text":"t","check":[""]}]}]}]}"#,
    ] {
        assert!(parse_plan(plan, &config).is_err(), "{plan}");
    }
}
