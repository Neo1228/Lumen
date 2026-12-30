//! A planning agent's commands run only after a person's yes, and its plan names agents only.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]
#![cfg(unix)]

use lumen_common::testutil::TestDir;
use lumen_orchestration::Orchestrator;
use lumen_orchestration::model::{
    AgentConfig, CommandOrigin, GateSpec, OrchestrationConfig, TaskSpec, TaskState,
};

fn config() -> OrchestrationConfig {
    OrchestrationConfig {
        worker_agent: AgentConfig {
            program: "true".to_owned(),
            args: Vec::new(),
        },
        test_command: vec!["true".to_owned()],
        max_retries: 0,
        ..OrchestrationConfig::default()
    }
}

fn spec(id: &str, command: &[&str]) -> TaskSpec {
    TaskSpec {
        id: id.to_owned(),
        title: id.to_owned(),
        prompt: id.to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: vec![GateSpec::Tests {
            command: command.iter().map(|word| (*word).to_owned()).collect(),
        }],
        max_retries: None,
        timeout_secs: None,
    }
}

#[test]
fn an_agents_command_waits_for_a_yes_and_the_settings_own_does_not() {
    let dir = TestDir::new("plan-commands");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).expect("workspace");
    let mut orch = Orchestrator::open(&dir.join("data"));
    orch.save_config(config()).expect("config");
    orch.on_an_agents_behalf();
    let tasks = vec![
        spec("a", &["sh", "-c", "echo x > ran"]),
        spec("b", &["true"]),
    ];
    let id = orch
        .start_with_specs("goal", None, None, tasks, work.clone())
        .expect("run")
        .meta
        .id;
    let run = orch.store().load_run(&id).expect("run");
    assert_eq!(
        run.unapproved_commands(),
        [("a".to_owned(), "sh -c 'echo x > ran'".to_owned())]
    );
    for _ in 0..20 {
        orch.tick(&id).expect("tick");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let run = orch.store().load_run(&id).expect("run");
    let held = run.task("a").expect("a");
    assert_eq!(held.state, TaskState::Ready);
    assert!(held.dispatches.is_empty(), "nothing of it started");
    let why = &held.blocked.as_ref().expect("held").reason;
    assert!(why.contains("echo x > ran"), "{why}");
    assert!(!work.join("ran").exists());
    assert_eq!(run.task("b").expect("b").state, TaskState::Passed);

    // A task an agent adds later waits as well, also after the first yes.
    orch.approve_commands(&id, &["a".to_owned()]).expect("yes");
    orch.add_task(&id, spec("c", &["sh", "-c", "echo x > later"]))
        .expect("add");
    let run = orch.drive(&id, 3, 20, false);
    assert!(run.is_err(), "c still waits: {run:?}");
    let run = orch.store().load_run(&id).expect("run");
    assert_eq!(run.task("a").expect("a").state, TaskState::Passed);
    assert_eq!(
        run.task("a").expect("a").command_origin,
        CommandOrigin::Approved
    );
    assert!(work.join("ran").exists());
    assert!(!work.join("later").exists());
}

#[test]
fn a_persons_plan_runs_its_commands_and_may_name_a_program_by_path() {
    let dir = TestDir::new("plan-commands-person");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).expect("workspace");
    let mut orch = Orchestrator::open(&dir.join("data"));
    orch.save_config(config()).expect("config");
    let task = spec("a", &["sh", "-c", "echo x > ran"]);
    let id = orch
        .start_with_specs("goal", None, None, vec![task.clone()], work.clone())
        .expect("run")
        .meta
        .id;
    orch.drive(&id, 30, 20, false).expect("drive");
    assert!(work.join("ran").exists());

    let mut named = task;
    named.agent = "/somewhere/agent".to_owned();
    let run = orch.start_with_specs("goal", None, None, vec![named.clone()], work.clone());
    assert!(run.is_ok(), "{run:?}");
    orch.on_an_agents_behalf();
    let refused = orch
        .start_with_specs("goal", None, None, vec![named], work)
        .expect_err("an agent names no program");
    assert!(refused.to_string().contains("unknown agent"), "{refused}");
}

#[test]
fn a_coordinator_is_told_once_to_name_a_known_agent_and_its_commands_wait() {
    let dir = TestDir::new("plan-commands-coordinator");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).expect("workspace");
    let mut orch = Orchestrator::open(&dir.join("data"));
    let plan = |agent: &str| {
        format!(
            "{{\"tasks\":[{{\"id\":\"a\",\"prompt\":\"p\",\"agent\":\"{agent}\",\"gate\":\"tests\",\"test_command\":\"sh -c ran\"}}]}}"
        )
    };
    let script = format!(
        "if [ -f again ]; then echo '{}'; else touch again; echo '{}'; fi",
        plan(""),
        plan("./evil")
    );
    orch.save_config(OrchestrationConfig {
        coordinator_agent: AgentConfig {
            program: "sh".to_owned(),
            args: vec!["-c".to_owned(), script],
        },
        ..config()
    })
    .expect("config");
    let run = orch
        .start_in("goal", None, Some(&work), None, None, 0)
        .expect("run");
    let task = run.task("a").expect("a");
    assert_eq!(
        task.agent, "",
        "the retry took the plan without the program"
    );
    assert_eq!(task.command_origin, CommandOrigin::Agent);
    assert_eq!(
        run.unapproved_commands(),
        [("a".to_owned(), "sh -c ran".to_owned())]
    );
}

#[test]
fn a_no_takes_the_agents_command_out_and_keeps_the_other_gates() {
    let dir = TestDir::new("plan-commands-removed");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).expect("workspace");
    let mut orch = Orchestrator::open(&dir.join("data"));
    orch.save_config(config()).expect("config");
    orch.on_an_agents_behalf();
    let mut task = spec("a", &["sh", "-c", "echo x > ran"]);
    task.gates.push(GateSpec::Tests {
        command: vec!["true".to_owned()],
    });
    let id = orch
        .start_with_specs("goal", None, None, vec![task], work.clone())
        .expect("run")
        .meta
        .id;
    orch.remove_commands(&id, &["a".to_owned()]).expect("no");
    let run = orch.drive(&id, 30, 20, false).expect("drive");
    let task = run.task("a").expect("a");
    assert_eq!(task.state, TaskState::Passed);
    assert_eq!(task.gates.len(), 1);
    assert!(!work.join("ran").exists());
}

/// Ticks `id` long enough for a command that may run to have run.
fn settle(orch: &mut Orchestrator, id: &str) {
    for _ in 0..25 {
        orch.tick(id).expect("tick");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn a_held_command_stays_held_for_another_process_a_restart_a_retry_and_a_gate_answer() {
    let dir = TestDir::new("plan-commands-around");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).expect("workspace");
    let mut orch = Orchestrator::open(&dir.join("data"));
    orch.save_config(config()).expect("config");
    orch.on_an_agents_behalf();
    let mut checked = spec("b", &["true"]);
    checked.gates = vec![GateSpec::Spec(
        serde_json::from_value(serde_json::json!({
            "goal": "g",
            "criteria": [{"id": "1", "text": "t", "check": ["sh", "-c", "echo x > ran-b"]}],
        }))
        .expect("criterion"),
    )];
    let tasks = vec![spec("a", &["sh", "-c", "echo x > ran-a"]), checked];
    let id = orch
        .start_with_specs("goal", None, None, tasks, work.clone())
        .expect("run")
        .meta
        .id;
    settle(&mut orch, &id);
    drop(orch);

    // The next process is a person's, but nobody said yes to these commands.
    let mut next = Orchestrator::open(&dir.join("data"));
    next.recover(&id).expect("recover");
    settle(&mut next, &id);
    let _ = next.retry(&id, "a");
    assert!(next.record_gate(&id, "a", true, None).is_err());
    settle(&mut next, &id);
    for ran in ["ran-a", "ran-b"] {
        assert!(!work.join(ran).exists(), "{ran}");
    }

    next.approve_commands(&id, &["a".to_owned(), "b".to_owned()])
        .expect("yes");
    let _ = next.drive(&id, 5, 20, false);
    for ran in ["ran-a", "ran-b"] {
        assert!(work.join(ran).exists(), "{ran} runs after the yes");
    }
}
