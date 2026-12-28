//! Worker permission requests: first answer wins and coordinator answers follow the setting.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]

use lumen_common::testutil::TestDir;

use lumen_orchestration::model::{Decider, OrchestrationConfig, PermissionStatus, TaskSpec};
use lumen_orchestration::{Orchestrator, Store};

fn open_run(dir: &TestDir, approvals: bool) -> (Orchestrator, String) {
    let mut orch = Orchestrator::open(dir);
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
    let workspace = dir.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let run = orch
        .start_with_specs("goal", None, None, vec![spec], workspace)
        .expect("run");
    (orch, run.meta.id)
}

#[test]
fn coordinator_answer_is_refused_while_the_setting_is_off() {
    let dir = TestDir::new("perm");
    let (mut orch, run) = open_run(&dir, false);
    let request = orch
        .request_permission(&run, "t1", "rm -rf build", "clean the build dir")
        .expect("request");
    assert_eq!(request.status, PermissionStatus::Pending);
    let refused = orch
        .decide_permission(&run, &request.id, true, Decider::Coordinator, "fine")
        .expect_err("refused");
    assert!(
        refused.to_string().contains("approvals are off"),
        "{refused}"
    );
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
    let dir = TestDir::new("perm");
    let (mut orch, run) = open_run(&dir, true);
    let request = orch
        .request_permission(&run, "t1", "curl host.test", "fetch fixtures")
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
    assert!(no_reason.to_string().contains("--reason"), "{no_reason}");
    let decided = orch
        .decide_permission(&run, &request.id, false, Decider::Coordinator, "too risky")
        .expect("coordinator answer");
    assert_eq!(decided.status, PermissionStatus::Denied);
    assert_eq!(decided.decision_reason, "too risky");
    let late = orch
        .decide_permission(&run, &request.id, true, Decider::User, "")
        .expect_err("second answer");
    assert!(
        late.to_string().contains("already denied by coordinator"),
        "{late}"
    );
    // Replay from the log keeps the first answer only.
    let reloaded = Store::new(&dir).load_run(&run).expect("reload");
    assert_eq!(reloaded.permissions.len(), 1);
    assert_eq!(reloaded.permissions[0].status, PermissionStatus::Denied);
}

#[test]
fn unknown_task_and_empty_action_are_rejected() {
    let dir = TestDir::new("perm");
    let (mut orch, run) = open_run(&dir, false);
    assert!(orch.request_permission(&run, "nope", "ls", "").is_err());
    assert!(orch.request_permission(&run, "t1", "   ", "").is_err());
    assert!(orch.permission(&run, "p9").is_err());
}

/// The decider as the Lumen before time-outs reads it: any other word fails the record.
#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum EarlierDecider {
    User,
    Coordinator,
}

#[test]
fn a_timed_out_request_is_readable_by_an_earlier_lumen() {
    let dir = TestDir::new("perm-compat");
    let (mut orch, run) = open_run(&dir, false);
    let request = orch
        .request_permission(&run, "t1", "rm -rf build", "clean")
        .expect("request");
    let denied = orch
        .decide_permission(
            &run,
            &request.id,
            false,
            Decider::Timeout,
            "no answer in time",
        )
        .expect("time-out");
    assert_eq!(denied.decided_by, Some(Decider::Timeout));
    let store = Store::new(&dir);
    let path = store.events_path(&run).expect("log path");
    let log = std::fs::read_to_string(&path).expect("log");
    let line = log
        .lines()
        .find(|line| line.contains("permission_decided"))
        .expect("decision record");
    let mut record: serde_json::Value = serde_json::from_str(line).expect("json");
    assert_eq!(
        serde_json::from_value::<EarlierDecider>(record["by"].take()).expect("known word"),
        EarlierDecider::Coordinator
    );
    assert_eq!(record["allowed"], false);
    // A compacted log carries the request inside the snapshot of the whole run.
    let snapshot = serde_json::to_value(store.load_run(&run).expect("run")).expect("encode");
    assert_eq!(
        serde_json::from_value::<Option<EarlierDecider>>(
            snapshot["permissions"][0]["decided_by"].clone()
        )
        .expect("known word"),
        Some(EarlierDecider::Coordinator)
    );
    let back: lumen_orchestration::model::Run = serde_json::from_value(snapshot).expect("decode");
    assert_eq!(back.permissions[0].decided_by, Some(Decider::Timeout));
}

#[test]
fn words_and_fields_of_a_newer_lumen_do_not_drop_the_log() {
    let dir = TestDir::new("perm-newer");
    let (mut orch, run) = open_run(&dir, false);
    let ids: Vec<String> = ["one", "two"]
        .iter()
        .map(|action| {
            orch.request_permission(&run, "t1", action, "why")
                .expect("request")
                .id
        })
        .collect();
    let path = Store::new(&dir).events_path(&run).expect("log path");
    let mut log = std::fs::read_to_string(&path).expect("log");
    for (id, by) in ids.iter().zip(["timeout", "robot"]) {
        log.push_str(&format!(
            "{{\"event\":\"permission_decided\",\"id\":\"{id}\",\"allowed\":false,\
             \"by\":\"{by}\",\"at\":1,\"surface\":\"watch\"}}\n"
        ));
    }
    log.push_str("{\"event\":\"a_newer_event\",\"x\":1}\n");
    let log = log.replace("\"worker_kind\":\"command\"", "\"worker_kind\":\"cloud\"");
    std::fs::write(&path, log).expect("write");
    let loaded = Store::new(&dir).load_run(&run).expect("still loads");
    assert_eq!(loaded.tasks.len(), 1);
    let deciders: Vec<_> = loaded.permissions.iter().map(|p| p.decided_by).collect();
    assert_eq!(deciders, [Some(Decider::Timeout), Some(Decider::Other)]);
    // A kind of agent this Lumen does not know runs gated, never as a bare command.
    assert_eq!(
        loaded.meta.config.worker_kind,
        lumen_orchestration::model::AgentKind::Provider
    );
}
