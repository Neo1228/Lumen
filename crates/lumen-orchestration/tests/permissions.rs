//! Worker permission requests: first answer wins and coordinator answers follow the setting.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use lumen_orchestration::model::{Decider, OrchestrationConfig, PermissionStatus, TaskSpec};
use lumen_orchestration::{Orchestrator, Store};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("lumen-orch-perm-{}-{counter}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn open_run(dir: &TempDir, approvals: bool) -> (Orchestrator, String) {
    let mut orch = Orchestrator::open(&dir.0);
    orch.save_config(OrchestrationConfig {
        coordinator_approvals: approvals,
        ..OrchestrationConfig::default()
    })
    .expect("save config");
    let spec = TaskSpec {
        id: "t1".to_owned(),
        title: "Task".to_owned(),
        prompt: "Do it".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    };
    let workspace = dir.0.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let run = orch
        .start_with_specs("goal", None, None, vec![spec], workspace)
        .expect("run");
    (orch, run.meta.id)
}

#[test]
fn coordinator_answer_is_refused_while_the_setting_is_off() {
    let dir = TempDir::new();
    let (mut orch, run) = open_run(&dir, false);
    let request = orch
        .request_permission(&run, "t1", "rm -rf build", "clean the build dir")
        .expect("request");
    assert_eq!(request.status, PermissionStatus::Pending);
    let refused = orch
        .decide_permission(&run, &request.id, true, Decider::Coordinator, "fine")
        .expect_err("refused");
    assert!(refused.contains("approvals are off"), "{refused}");
    // The user can still answer, and the worker inbox gets the decision.
    let decided = orch
        .decide_permission(&run, &request.id, true, Decider::User, "")
        .expect("user answer");
    assert_eq!(decided.status, PermissionStatus::Allowed);
    assert_eq!(decided.decided_by, Some(Decider::User));
    let inbox = orch.inbox(&run, "t1", false).expect("inbox");
    assert!(
        inbox
            .iter()
            .any(|message| message.subject.contains("allowed")),
        "{inbox:?}"
    );
}

#[test]
fn coordinator_answer_needs_a_reason_and_first_answer_counts() {
    let dir = TempDir::new();
    let (mut orch, run) = open_run(&dir, true);
    let request = orch
        .request_permission(&run, "t1", "curl example.org", "fetch fixtures")
        .expect("request");
    // The coordinator's mailbox is told about the request.
    let coordinator_inbox = orch.inbox(&run, "coordinator", true).expect("inbox");
    assert!(
        coordinator_inbox
            .iter()
            .any(|message| message.subject.contains(&request.id)),
        "{coordinator_inbox:?}"
    );
    let no_reason = orch
        .decide_permission(&run, &request.id, true, Decider::Coordinator, "  ")
        .expect_err("reason required");
    assert!(no_reason.contains("--reason"), "{no_reason}");
    let decided = orch
        .decide_permission(&run, &request.id, false, Decider::Coordinator, "too risky")
        .expect("coordinator answer");
    assert_eq!(decided.status, PermissionStatus::Denied);
    assert_eq!(decided.decision_reason, "too risky");
    let late = orch
        .decide_permission(&run, &request.id, true, Decider::User, "")
        .expect_err("second answer");
    assert!(late.contains("already denied by coordinator"), "{late}");
    // Replay from the log keeps the first answer only.
    let reloaded = Store::new(&dir.0).load_run(&run).expect("reload");
    assert_eq!(reloaded.permissions.len(), 1);
    assert_eq!(reloaded.permissions[0].status, PermissionStatus::Denied);
}

#[test]
fn unknown_task_and_empty_action_are_rejected() {
    let dir = TempDir::new();
    let (mut orch, run) = open_run(&dir, false);
    assert!(orch.request_permission(&run, "nope", "ls", "").is_err());
    assert!(orch.request_permission(&run, "t1", "   ", "").is_err());
    assert!(orch.permission(&run, "p9").is_err());
}
