//! Usage kept per dispatch, the budget that holds a run and the agents at once on a computer.

#![allow(clippy::expect_used, reason = "test assertions and fixtures")]

use std::path::Path;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lumen_common::testutil::TestDir;
use lumen_orchestration::agent::{AgentBlock, AgentOutput};
use lumen_orchestration::{
    AgentKind, OrchestrationConfig, Orchestrator, ProviderHost, ProviderTask, SessionRef, Store,
    TaskSpec, TaskState, Usage,
};

/// A backend whose every turn costs eighty cents.
struct Priced;

impl ProviderHost for Priced {
    fn run(&self, _task: &ProviderTask) -> AgentOutput {
        AgentOutput {
            code: Some(0),
            stdout: "done".to_owned(),
            stderr: String::new(),
            timed_out: false,
            usage: Some(Usage {
                input_tokens: 1_000,
                output_tokens: 100,
                cost_microusd: Some(800_000),
                ..Usage::default()
            }),
            session: None,
            blocked: None,
        }
    }

    fn append_ledger(&self, _path: &Path, _lines: &str) -> std::io::Result<()> {
        Ok(())
    }
}

/// [`Priced`], but its turn ends only once the test lets go of the sender.
struct Held(Mutex<Receiver<()>>);

impl ProviderHost for Held {
    fn run(&self, task: &ProviderTask) -> AgentOutput {
        // Disconnected is the release, so a failed assertion holds no thread.
        let _ = self.0.lock().expect("released").recv();
        Priced.run(task)
    }

    fn append_ledger(&self, _path: &Path, _lines: &str) -> std::io::Result<()> {
        Ok(())
    }
}

fn spec(id: &str) -> TaskSpec {
    TaskSpec {
        id: id.to_owned(),
        title: id.to_owned(),
        prompt: id.to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    }
}

fn engine(data: &Path, config: OrchestrationConfig) -> Orchestrator {
    let mut orch =
        Orchestrator::open(data).with_provider_host(Arc::new(Priced), Duration::from_secs(5));
    orch.save_config(config).expect("config");
    orch
}

fn config() -> OrchestrationConfig {
    OrchestrationConfig {
        worker_kind: AgentKind::Provider,
        max_concurrent: 1,
        max_retries: 0,
        ..OrchestrationConfig::default()
    }
}

fn start(orch: &mut Orchestrator, folder: &Path, tasks: Vec<TaskSpec>) -> String {
    std::fs::create_dir_all(folder).expect("folder");
    orch.start_with_specs("goal", None, None, tasks, folder.to_path_buf())
        .expect("run")
        .meta
        .id
}

#[test]
fn usage_is_kept_and_a_reached_budget_holds_the_run_until_a_person_adds_to_it() {
    let dir = TestDir::new("budget");
    let data = dir.join("data");
    let mut orch = engine(
        &data,
        OrchestrationConfig {
            budget_microusd: 1_000_000,
            ..config()
        },
    );
    let id = start(&mut orch, &dir.join("work"), vec![spec("a"), spec("b")]);
    orch.tick(&id).expect("tick");
    orch.settle(&id).expect("settle");
    orch.tick(&id).expect("tick");
    let run = orch.run(&id).expect("load");
    assert_eq!(run.task("a").expect("a").state, TaskState::Passed);
    let held = run.task("b").expect("b");
    assert_eq!((held.state, held.attempts), (TaskState::Ready, 0));
    assert!(
        held.error
            .as_deref()
            .is_some_and(|why| why.contains("budget")),
        "{held:?}"
    );
    assert_eq!(run.spend().cost_microusd, 800_000);
    assert_eq!(run.spend().words(), "\u{2248} $0.80 at API list price");
    Store::new(&data).add_budget(&id, 1_000_000).expect("add");
    let run = orch.drive(&id, 60, 20, false).expect("drive");
    assert_eq!(run.task("b").expect("b").state, TaskState::Passed);
    let all = Store::new(&data).usage_since(0).expect("tally");
    assert_eq!((all.cost_microusd, all.measured), (1_600_000, 2));
}

#[test]
fn one_slot_is_shared_by_two_runs_in_the_order_they_asked() {
    let dir = TestDir::new("slots-runs");
    let data = dir.join("data");
    let config = OrchestrationConfig {
        max_agents: 1,
        ..config()
    };
    let (release, released) = std::sync::mpsc::channel();
    let mut first = engine(&data, config.clone())
        .with_provider_host(Arc::new(Held(Mutex::new(released))), Duration::from_secs(5));
    let mut second = engine(&data, config.clone());
    let mut third = engine(&data, config);
    let one = start(&mut first, &dir.join("one"), vec![spec("a")]);
    let two = start(&mut second, &dir.join("two"), vec![spec("b")]);
    let three = start(&mut third, &dir.join("three"), vec![spec("c")]);
    assert_eq!(first.tick(&one).expect("tick").dispatched, ["a"]);
    let waiting = second.tick(&two).expect("tick");
    assert!(waiting.dispatched.is_empty());
    let task = waiting.run.task("b").expect("b");
    assert!(
        task.error
            .as_deref()
            .is_some_and(|why| why.contains("agent slot")),
        "{task:?}"
    );
    assert!(third.tick(&three).expect("tick").dispatched.is_empty());
    drop(release);
    first.drive(&one, 60, 20, false).expect("drive");
    // The slot is free: it is the second run's, which asked before the third.
    assert!(third.tick(&three).expect("tick").dispatched.is_empty());
    let done = second.drive(&two, 60, 20, false).expect("drive");
    assert_eq!(done.tasks[0].state, TaskState::Passed);
    let done = third.drive(&three, 60, 20, false).expect("drive");
    assert_eq!(done.tasks[0].state, TaskState::Passed);
}

#[test]
fn only_a_new_installation_gets_the_provider_kind() {
    let fresh = TestDir::new("kind-fresh");
    let store = Store::new(&fresh.join("data"));
    assert_eq!(store.load_config().worker_kind, AgentKind::Provider);
    assert_eq!(store.load_config().reviewer_kind, AgentKind::Provider);

    // Settings written before kinds were kept.
    let dir = TestDir::new("kind-settings");
    let data = dir.join("data");
    std::fs::create_dir_all(data.join("orchestration")).expect("data");
    std::fs::write(
        data.join("orchestration/config.json"),
        "{\"max_retries\":2}",
    )
    .expect("settings");
    let kept = Store::new(&data).load_config();
    assert_eq!(
        (kept.worker_kind, kept.max_retries),
        (AgentKind::Command, 2)
    );

    // Runs, and no settings file.
    let dir = TestDir::new("kind-runs");
    let data = dir.join("data");
    let mut orch = engine(&data, config());
    start(&mut orch, &dir.join("work"), vec![spec("a")]);
    std::fs::remove_file(data.join("orchestration/config.json")).expect("remove");
    assert_eq!(
        Store::new(&data).load_config().worker_kind,
        AgentKind::Command
    );
}

/// A backend that takes a cap, stops at it on its first turn and keeps a session.
struct Capped(std::sync::Mutex<Vec<(u64, Option<String>)>>);

struct CappedHost(Arc<Capped>);

impl ProviderHost for CappedHost {
    fn run(&self, task: &ProviderTask) -> AgentOutput {
        let mut turns = self.0.0.lock().expect("turns");
        let session = task.session.as_ref().map(|session| session.id.clone());
        turns.push((task.cost_cap_microusd, session));
        let first = turns.len() == 1;
        AgentOutput {
            code: Some(i32::from(first)),
            stdout: "done".to_owned(),
            stderr: String::new(),
            timed_out: false,
            usage: Some(Usage {
                cost_microusd: Some(100_000),
                capped: first,
                ..Usage::default()
            }),
            session: Some(SessionRef {
                id: "s-1".to_owned(),
                cost_microusd: None,
            }),
            blocked: None,
        }
    }

    fn takes_cost_cap(&self, _provider: &str) -> bool {
        true
    }

    fn append_ledger(&self, _path: &Path, _lines: &str) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn an_agent_stopped_at_its_share_is_started_once_more_in_its_session() {
    let dir = TestDir::new("capped");
    let data = dir.join("data");
    let turns = Arc::new(Capped(std::sync::Mutex::new(Vec::new())));
    let mut orch = Orchestrator::open(&data).with_provider_host(
        Arc::new(CappedHost(Arc::clone(&turns))),
        Duration::from_secs(5),
    );
    orch.save_config(OrchestrationConfig {
        budget_microusd: 2_000_000,
        ..config()
    })
    .expect("config");
    let id = start(&mut orch, &dir.join("work"), vec![spec("a")]);
    let run = orch.drive(&id, 60, 20, false).expect("drive");
    let task = run.task("a").expect("a");
    assert_eq!((task.state, task.attempts), (TaskState::Passed, 1));
    let turns = turns.0.lock().expect("turns").clone();
    assert_eq!(turns[0], (2_000_000, None));
    assert_eq!(turns[1], (1_900_000, Some("s-1".to_owned())));
}

#[test]
fn a_budget_runs_out_on_agents_that_report_no_cost() {
    let dir = TestDir::new("unmeasured");
    let data = dir.join("data");
    let mut orch = Orchestrator::open(&data);
    orch.save_config(OrchestrationConfig {
        worker_agent: lumen_orchestration::AgentConfig {
            program: "true".to_owned(),
            args: Vec::new(),
        },
        max_concurrent: 2,
        budget_microusd: 1_000_000,
        ..OrchestrationConfig::default()
    })
    .expect("config");
    let tasks = ["a", "b", "c", "d", "e"].map(spec).to_vec();
    let id = start(&mut orch, &dir.join("work"), tasks);
    let end = std::time::Instant::now() + Duration::from_secs(30);
    let run = loop {
        let run = orch.tick(&id).expect("tick").run;
        let held = run.tasks.iter().any(|task| {
            task.error
                .as_deref()
                .is_some_and(|why| why.contains("budget"))
        });
        if held && run.tasks.iter().all(|task| !task.state.is_active()) {
            break run;
        }
        assert!(std::time::Instant::now() < end, "never held: {run:?}");
        std::thread::sleep(Duration::from_millis(20));
    };
    let dispatched: usize = run.tasks.iter().map(|task| task.dispatches.len()).sum();
    assert!((1..=2).contains(&dispatched), "{dispatched}");
    let spend = run.spend();
    assert_eq!((spend.measured, spend.cost_microusd), (0, 0));
    assert!(spend.assumed_microusd >= 500_000, "{spend:?}");
    assert!(spend.charged_microusd() <= 1_000_000, "{spend:?}");
    assert!(spend.words().contains("assumed against the budget"));
    orch.cancel(&id, None).expect("cancel");
}

/// A backend whose account has used up its allowance until a time.
struct Spent(u64);

impl ProviderHost for Spent {
    fn run(&self, _task: &ProviderTask) -> AgentOutput {
        AgentOutput {
            code: Some(1),
            stdout: String::new(),
            stderr: "usage limit reached".to_owned(),
            timed_out: false,
            usage: None,
            session: None,
            blocked: Some(AgentBlock {
                until: Some(self.0),
            }),
        }
    }

    fn append_ledger(&self, _path: &Path, _lines: &str) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_usage_limit_holds_every_task_of_the_agent_until_its_time() {
    let dir = TestDir::new("spent");
    let until = lumen_orchestration::now_secs() + 3_600;
    let mut orch = Orchestrator::open(&dir.join("data"))
        .with_provider_host(Arc::new(Spent(until)), Duration::from_secs(5));
    orch.save_config(config()).expect("config");
    let id = start(&mut orch, &dir.join("work"), vec![spec("a"), spec("b")]);
    orch.tick(&id).expect("tick");
    orch.settle(&id).expect("settle");
    let run = orch.tick(&id).expect("tick").run;
    let task = run.task("a").expect("a");
    assert_eq!((task.state, task.attempts), (TaskState::Ready, 0));
    let blocked = task.blocked.as_ref().expect("blocked");
    assert_eq!((blocked.until, blocked.program_wide), (Some(until), true));
    assert_eq!(run.task("b").expect("b").dispatches.len(), 0);
}

#[test]
fn a_budget_shared_over_the_tasks_takes_silent_agents_through_all_of_them() {
    let dir = TestDir::new("unmeasured-through");
    let mut orch = Orchestrator::open(&dir.join("data"));
    orch.save_config(OrchestrationConfig {
        worker_agent: lumen_orchestration::AgentConfig {
            program: "true".to_owned(),
            args: Vec::new(),
        },
        max_concurrent: 1,
        budget_microusd: 10_000_000,
        ..OrchestrationConfig::default()
    })
    .expect("config");
    let tasks = ["a", "b", "c", "d", "e"].map(spec).to_vec();
    let id = start(&mut orch, &dir.join("work"), tasks);
    let run = orch.drive(&id, 60, 20, false).expect("drive");
    assert!(run.tasks.iter().all(|task| task.state == TaskState::Passed));
    let spend = run.spend();
    assert_eq!(spend.assumed_microusd, 10_000_000, "{spend:?}");
}

#[test]
fn what_a_person_chose_for_a_run_wins_over_the_saved_default_after_a_reload() {
    let dir = TestDir::new("chosen-budget");
    let data = dir.join("data");
    let mut orch = Orchestrator::open(&data);
    let saved = OrchestrationConfig {
        worker_agent: lumen_orchestration::AgentConfig {
            program: "true".to_owned(),
            args: Vec::new(),
        },
        max_concurrent: 1,
        max_agents: 1,
        budget_microusd: 10_000_000,
        ..OrchestrationConfig::default()
    };
    orch.save_config(saved.clone()).expect("config");
    orch.use_config(OrchestrationConfig {
        budget_microusd: 20_000_000,
        max_concurrent: 2,
        max_agents: 2,
        ..saved
    });
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    std::fs::write(repo.join("a.txt"), "a").expect("file");
    lumen_common::testutil::init_repo(&repo);
    lumen_common::testutil::git(&repo, &["add", "-A"]);
    lumen_common::testutil::git(&repo, &["commit", "-q", "-m", "init"]);
    let tasks = ["a", "b"].map(spec).to_vec();
    let id = orch
        .start_with_specs("goal", Some(&repo), None, tasks, repo.clone())
        .expect("run")
        .meta
        .id;
    // Another driver: it has only the saved settings.
    let mut other = Orchestrator::open(&data);
    assert_eq!(other.config().budget_microusd, 10_000_000);
    other.tick(&id).expect("tick");
    other.await_worktrees(&id);
    let first = other.tick(&id).expect("tick");
    assert_eq!(
        first.dispatched.len(),
        2,
        "its own two at once, on two slots: {:?}",
        first.run.tasks
    );
    let run = other.drive(&id, 60, 20, false).expect("drive");
    assert!(run.tasks.iter().all(|task| task.state == TaskState::Passed));
    let spend = run.spend();
    // Half of the run's 20 for the first and half of the rest for the second; under the
    // saved 10 it would be 7.50.
    assert_eq!(spend.assumed_microusd, 15_000_000, "{spend:?}");
}
