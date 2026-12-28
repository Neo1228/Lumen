//! Permission requests at their edges: long commands and long runs.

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
fn a_permission_card_shows_the_whole_command() {
    let dir = TestDir::new("perm-long");
    let (mut orch, run) = open_run(&dir, true);
    let action = format!("run_command: {}; rm -rf x", "a".repeat(600));
    let request = orch
        .request_permission(&run, "t1", &action, "")
        .expect("request");
    assert_eq!(request.action, action);
    let listed = Store::new(&dir).pending_permissions();
    assert_eq!(listed.first().map(|known| &known.action), Some(&action));
    // The coordinator that may answer is told its message cut the request short.
    let message = orch
        .run(&run)
        .expect("run")
        .messages
        .pop()
        .expect("message");
    assert!(
        message.body.contains("orchestrate_permissions"),
        "{message:?}"
    );
}

#[test]
fn a_command_too_long_to_show_is_refused_not_cut_and_the_run_says_so() {
    let dir = TestDir::new("perm-huge");
    let (mut orch, run) = open_run(&dir, false);
    let action = format!("run_command: {}; rm -rf x", "a".repeat(20_000));
    let refused = orch.request_permission(&run, "t1", &action, "");
    assert!(refused.is_err_and(|err| err.to_string().contains("too long")));
    let run = orch.run(&run).expect("run");
    assert!(run.permissions.is_empty());
    assert!(
        run.messages
            .iter()
            .any(|message| message.subject.starts_with("permission refused")),
        "{:?}",
        run.messages
    );
}

#[test]
fn the_two_hundred_and_fifty_seventh_request_is_still_asked() {
    let dir = TestDir::new("perm-many");
    let (mut orch, run) = open_run(&dir, false);
    for number in 0..256 {
        let request = orch
            .request_permission(&run, "t1", &format!("ls {number}"), "")
            .expect("request");
        orch.decide_permission(&run, &request.id, false, Decider::User, "")
            .expect("decide");
    }
    let request = orch
        .request_permission(&run, "t1", "ls again", "")
        .expect("the 257th");
    assert_eq!(request.id, "p257");
}

#[test]
fn only_requests_still_waiting_are_capped() {
    let dir = TestDir::new("perm-cap");
    let (mut orch, run) = open_run(&dir, false);
    for number in 0..256 {
        orch.request_permission(&run, "t1", &format!("ls {number}"), "")
            .expect("request");
    }
    let refused = orch.request_permission(&run, "t1", "one more", "");
    assert!(refused.is_err_and(|err| err.to_string().contains("waiting")));
    orch.decide_permission(&run, "p1", false, Decider::User, "")
        .expect("decide");
    orch.request_permission(&run, "t1", "one more", "")
        .expect("room again");
}

#[test]
fn an_orphaned_request_is_not_listed_and_cannot_be_allowed() {
    let dir = TestDir::new("perm-orphan");
    let (mut orch, run) = open_run(&dir, false);
    let (request, waiter) = orch
        .request_permission_and_wait(&run, "t1", "rm -rf build", "")
        .expect("request");
    assert_eq!(Store::new(&dir).pending_permissions().len(), 1);
    // The process that asked is killed: the system releases what it held.
    drop(waiter);
    assert!(Store::new(&dir).pending_permissions().is_empty());
    let refused = orch.decide_permission(&run, &request.id, true, Decider::User, "");
    assert!(refused.is_err_and(|err| err.to_string().contains("no longer waiting")));
    let known = orch.permission(&run, &request.id).expect("kept");
    assert_eq!(known.status, PermissionStatus::Denied);
    assert_eq!(known.decided_by, Some(Decider::Timeout));
}

#[test]
fn an_asker_that_stops_waiting_on_purpose_leaves_its_request_open() {
    let dir = TestDir::new("perm-give-up");
    let (mut orch, run) = open_run(&dir, false);
    let (request, waiter) = orch
        .request_permission_and_wait(&run, "t1", "rm -rf build", "")
        .expect("request");
    waiter.give_up();
    assert_eq!(Store::new(&dir).pending_permissions().len(), 1);
    orch.decide_permission(&run, &request.id, true, Decider::User, "")
        .expect("decide");
}

#[test]
fn answered_requests_are_dropped_when_the_log_is_compacted() {
    let dir = TestDir::new("perm-compact");
    let (mut orch, run) = open_run(&dir, false);
    // 600 whole commands are more than a run log holds.
    let long = "a".repeat(15_000);
    let mut last = String::new();
    for number in 0..600 {
        let request = orch
            .request_permission(&run, "t1", &format!("echo {number} {long}"), "")
            .expect("request");
        orch.decide_permission(&run, &request.id, true, Decider::User, "")
            .expect("decide");
        last = request.id;
    }
    assert_eq!(last, "p600", "numbers are never used twice");
    let known = orch.permission(&run, "p600").expect("the newest");
    assert_eq!(known.status, PermissionStatus::Allowed);
    assert!(orch.run(&run).expect("run").permissions.len() < 600);
}
