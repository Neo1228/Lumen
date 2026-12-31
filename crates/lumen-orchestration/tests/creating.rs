//! A checkout that takes long holds neither the driver nor the run, and a cancel takes back
//! what it made.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lumen_common::testutil::{TestDir, git, init_repo};
use lumen_orchestration::model::{AgentConfig, OrchestrationConfig, TaskSpec, TaskState};
use lumen_orchestration::{Orchestrator, PLANNING_CANCELLED, quit};
use lumen_workspace::folder_review;

/// A repository whose checkout waits some seconds in a filter.
fn slow_repo(dir: &TestDir) -> PathBuf {
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    std::fs::write(repo.join("a.txt"), "a\n").expect("file");
    std::fs::write(repo.join(".gitattributes"), "*.txt filter=slow\n").expect("attributes");
    init_repo(&repo);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    git(&repo, &["config", "filter.slow.smudge", "sleep 6; cat"]);
    repo
}

fn started(dir: &TestDir, repo: &Path) -> (Orchestrator, String) {
    let data = dir.join("data");
    // The filter is the folder's own program: a person has looked at it and said yes.
    let seen = folder_review::review(&data, repo);
    folder_review::record(&data, repo, &seen).expect("accept");
    let mut orch = Orchestrator::open(&data);
    orch.save_config(OrchestrationConfig {
        worker_agent: AgentConfig {
            program: "sh".to_owned(),
            args: vec!["-c".to_owned(), "echo work > new.txt".to_owned()],
        },
        max_retries: 0,
        ..OrchestrationConfig::default()
    })
    .expect("config");
    let task = TaskSpec {
        id: "a".to_owned(),
        title: "a".to_owned(),
        prompt: "a".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    };
    let id = orch
        .start_with_specs("goal", Some(repo), None, vec![task], repo.to_path_buf())
        .expect("run")
        .meta
        .id;
    (orch, id)
}

#[test]
fn the_plugins_are_told_about_the_worktree_of_a_task() {
    let dir = TestDir::new("told-checkout").canonical();
    let (data, repo, told) = (dir.join("data"), dir.join("repo"), dir.join("told"));
    std::fs::create_dir_all(&repo).expect("repo");
    std::fs::write(repo.join("a.txt"), "a\n").expect("file");
    init_repo(&repo);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let plugin = data.join("plugins/told");
    std::fs::create_dir_all(&plugin).expect("plugin");
    let manifest = serde_json::json!({"name": "Told", "version": "1", "permissions": ["hooks"],
        "hooks": {"on_worktree_created": [format!("cat > '{}'", told.display())]}});
    std::fs::write(plugin.join("lumen-plugin.json"), manifest.to_string()).expect("manifest");
    let found = lumen_workspace::plugins::discover(&repo, &data);
    let hash = &found[0].manifest_hash;
    lumen_workspace::plugins::set_trusted(&data, &found[0].key(), true, hash).expect("trust");
    let (mut orch, id) = started(&dir, &repo);
    orch.tick(&id).expect("tick");
    orch.await_worktrees(&id);
    let run = orch.store().load_run(&id).expect("run");
    let task = run.task("a").expect("task");
    let text = std::fs::read_to_string(&told).expect("the notice");
    let payload: serde_json::Value = serde_json::from_str(&text).expect("payload");
    assert_eq!(payload["workspace"], task.worktree);
    assert_eq!(payload["branch"], task.branch);
}

#[test]
fn a_tick_does_not_wait_for_a_checkout() {
    let dir = TestDir::new("slow-checkout");
    let repo = slow_repo(&dir);
    let (mut orch, id) = started(&dir, &repo);
    let before = Instant::now();
    let outcome = orch.tick(&id).expect("tick");
    assert!(before.elapsed() < Duration::from_secs(3), "the tick waited");
    assert!(outcome.dispatched.is_empty());
    let run = orch.store().load_run(&id).expect("run");
    let task = run.task("a").expect("task");
    assert_eq!(task.state, TaskState::Ready);
    assert_eq!(task.error.as_deref(), Some("creating the worktree"));
    assert!(!orch.idle(&id));
    // A caller that ticks once waits, and finds the worktree on the task.
    assert!(orch.await_worktrees(&id));
    let made = orch.store().load_run(&id).expect("run");
    assert!(!made.task("a").expect("task").worktree.is_empty());
    let run = orch.drive(&id, 60, 50, false).expect("drive");
    let task = run.task("a").expect("task");
    assert_eq!(task.state, TaskState::Passed, "{task:?}");
}

#[test]
fn a_cancel_stops_the_checkout_and_leaves_nothing() {
    let dir = TestDir::new("cancelled-checkout");
    let repo = slow_repo(&dir);
    let (mut orch, id) = started(&dir, &repo);
    orch.tick(&id).expect("tick");
    orch.cancel(&id, None).expect("cancel");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        orch.poll(&id).expect("poll");
        if orch.idle(&id) {
            break;
        }
        assert!(Instant::now() < deadline, "the checkout went on");
        std::thread::sleep(Duration::from_millis(50));
    }
    let listed = lumen_workspace::worktree_scan::list(&repo).expect("list");
    assert_eq!(listed.len(), 1, "{listed:?}");
}

#[test]
fn a_quit_stops_the_checkout_and_a_resume_makes_one_worktree() {
    let dir = TestDir::new("quit-checkout");
    let repo = slow_repo(&dir);
    let data = dir.join("data");
    let (mut orch, id) = started(&dir, &repo);
    orch.tick(&id).expect("tick");
    assert!(!orch.idle(&id), "the checkout is under way");
    assert_eq!(quit::running(&data), 0, "a checkout is no agent at work");

    quit::begin(&data).wait();
    // What git had made is taken back, on the thread that ran it.
    let deadline = Instant::now() + Duration::from_secs(30);
    while !orch.idle(&id) {
        assert!(Instant::now() < deadline, "the checkout went on");
        std::thread::sleep(Duration::from_millis(50));
    }
    let listed = lumen_workspace::worktree_scan::list(&repo).expect("list");
    assert_eq!(listed.len(), 1, "{listed:?}");
    drop(orch);

    // The next start: the task was not failed for it, and gets the one worktree.
    quit::reopen(&data);
    let mut orch = Orchestrator::open(&data);
    let task = orch.store().load_run(&id).expect("run").tasks[0].clone();
    assert_eq!((task.state, task.attempts), (TaskState::Ready, 0));
    assert_eq!(task.infra_failures, 0, "{:?}", task.error);
    let run = orch.drive(&id, 120, 50, false).expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed, "{:?}", run.tasks[0]);
    let listed = lumen_workspace::worktree_scan::list(&repo).expect("list");
    assert!(listed.len() <= 2, "a second worktree was made: {listed:?}");
}

#[test]
fn a_plan_starts_nothing_and_a_stop_ends_its_coordinator() {
    let dir = TestDir::new("plan-only");
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    let mut orch = Orchestrator::open(&dir.join("data"));
    let planner = |script: &str| OrchestrationConfig {
        coordinator_agent: AgentConfig {
            program: "sh".to_owned(),
            args: vec!["-c".to_owned(), script.to_owned()],
        },
        ..OrchestrationConfig::default()
    };
    orch.save_config(planner(
        "echo '{\"tasks\":[{\"id\":\"a\",\"prompt\":\"p\"}]}'",
    ))
    .expect("config");
    let tasks = orch
        .plan("goal", &repo, &AtomicBool::new(false))
        .expect("plan");
    assert_eq!(tasks.len(), 1);
    assert!(orch.store().list_run_ids().expect("ids").is_empty());

    orch.save_config(planner("sleep 60")).expect("config");
    let stop = Arc::new(AtomicBool::new(false));
    let later = Arc::clone(&stop);
    let timer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        later.store(true, Ordering::SeqCst);
    });
    let before = Instant::now();
    let refused = orch.plan("goal", &repo, &stop).expect_err("stopped");
    timer.join().expect("timer");
    assert_eq!(refused.to_string(), PLANNING_CANCELLED);
    assert!(before.elapsed() < Duration::from_secs(30));
}
