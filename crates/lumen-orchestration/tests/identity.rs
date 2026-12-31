//! Who may do what: forged senders, dropped keys, nesting, and permissions that are waited for.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]
#![cfg(unix)]

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lumen_common::testutil::{TestDir, sh_wait_until};
use lumen_orchestration::actor::{
    Action, Actor, AgentId, Caller, PROOF_VAR, Surface, authorize, identify,
};
use lumen_orchestration::agent::AgentOutput;
use lumen_orchestration::model::{
    AcceptanceSpec, AgentConfig, AgentKind, Criterion, Decider, DispatchStatus, GateSpec,
    OrchestrationConfig, Run, SpecVerifier, TaskSpec, TaskState,
};
use lumen_orchestration::{Orchestrator, ProviderHost, ProviderTask, Store, mcp, start_server};

struct Fixture {
    _dir: TestDir,
    data: PathBuf,
    work: PathBuf,
    run: String,
}

impl Drop for Fixture {
    /// End the agents and gates the run still has, also when the test failed.
    fn drop(&mut self) {
        let _ = self.engine().cancel(&self.run, None);
    }
}

fn shell(script: &str) -> AgentConfig {
    AgentConfig {
        program: "sh".to_owned(),
        args: vec!["-c".to_owned(), script.to_owned()],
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

fn config(worker: &str) -> OrchestrationConfig {
    OrchestrationConfig {
        worker_agent: shell(worker),
        max_retries: 0,
        timeout_secs: 60,
        worker_auto_release: false,
        ..OrchestrationConfig::default()
    }
}

/// Make `folder` a repository with one commit.
fn committed(folder: &std::path::Path) {
    std::fs::write(folder.join("README.md"), "hello\n").expect("readme");
    lumen_common::testutil::init_repo(folder);
    for args in [&["add", "README.md"][..], &["commit", "-q", "-m", "init"]] {
        lumen_common::testutil::git(folder, args);
    }
}

impl Fixture {
    fn new(tag: &str, config: OrchestrationConfig, tasks: Vec<TaskSpec>) -> Self {
        Self::open(tag, config, tasks, false)
    }

    /// A run on a repository: each task works in a folder of its own.
    fn in_repo(tag: &str, config: OrchestrationConfig, tasks: Vec<TaskSpec>) -> Self {
        Self::open(tag, config, tasks, true)
    }

    fn open(tag: &str, config: OrchestrationConfig, tasks: Vec<TaskSpec>, git: bool) -> Self {
        let dir = TestDir::new(tag);
        let data = dir.join("data");
        let work = dir.join("work");
        std::fs::create_dir_all(&work).expect("workspace");
        if git {
            committed(&work);
        }
        let repo = git.then(|| work.clone());
        let mut orch = Orchestrator::open(&data);
        orch.save_config(config).expect("config");
        let run = orch
            .start_with_specs("goal", repo.as_deref(), None, tasks, work.clone())
            .expect("run")
            .meta
            .id;
        Self {
            _dir: dir,
            data,
            work,
            run,
        }
    }

    fn engine(&self) -> Orchestrator {
        Orchestrator::open(&self.data)
    }

    fn store(&self) -> Store {
        Store::new(&self.data)
    }

    fn load(&self) -> Run {
        self.store().load_run(&self.run).expect("run")
    }

    fn may(&self, actor: &Actor, action: Action<'_>) -> bool {
        authorize(&self.store(), actor, Some(&self.run), action).is_ok()
    }

    /// The key the running agent wrote down.
    fn key(&self) -> String {
        let path = self.work.join("key");
        wait_for("the key", || {
            std::fs::read_to_string(&path).is_ok_and(|key| key.ends_with('\n'))
        });
        std::fs::read_to_string(path)
            .expect("key")
            .trim()
            .to_owned()
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Writes down its key, then waits to be released and prints the key.
fn keeps_key() -> String {
    format!(
        "echo \"$LUMEN_ORCHESTRATION_DISPATCH_PROOF\" > key; {}; \
         echo \"the key was $LUMEN_ORCHESTRATION_DISPATCH_PROOF\"",
        sh_wait_until("[ -f release ]")
    )
}

#[test]
fn a_key_makes_its_holder_that_agent_and_nothing_more() {
    let mut gated = spec("a");
    gated.gates = vec![GateSpec::Tests {
        command: [
            "sh",
            "-c",
            "test -z \"$LUMEN_ORCHESTRATION_DISPATCH_PROOF\"",
        ]
        .map(str::to_owned)
        .to_vec(),
    }];
    let fixture = Fixture::new("key", config(&keeps_key()), vec![gated, spec("b")]);
    let mut orch = fixture.engine();
    let mut settings = orch.config().clone();
    settings.max_concurrent = 1;
    orch.save_config(settings).expect("one at a time");
    orch.tick(&fixture.run).expect("tick");
    let key = fixture.key();
    let log = std::fs::read_to_string(fixture.store().events_path(&fixture.run).expect("path"))
        .expect("log");
    assert!(
        key.len() >= 32 && !log.contains(&key),
        "only its hash is stored"
    );

    let caller = Caller::api(Some(key));
    let agent = identify(&fixture.store(), &caller).expect("known");
    let Actor::Agent(Some(AgentId { task_id, .. })) = &agent else {
        panic!("{agent:?}");
    };
    assert_eq!(task_id, "a");
    assert!(fixture.may(&agent, Action::Send { from: "a" }));
    assert!(fixture.may(&agent, Action::Report { task: "a" }));
    assert!(fixture.may(&agent, Action::AskPermission { task: "a" }));
    for refused in [
        Action::Send {
            from: "coordinator",
        },
        Action::Send { from: "b" },
        Action::ReadInbox { agent: "b" },
        Action::Report { task: "b" },
        Action::Judge { task: "a" },
        Action::DecidePermission,
        Action::Configure { grants: false },
        Action::Change,
        Action::Drive,
        Action::ReviewFolder,
    ] {
        assert!(!fixture.may(&agent, refused), "{refused:?}");
    }
    let unknown = Caller::api(Some("0".repeat(64)));
    assert!(identify(&fixture.store(), &unknown).is_err());

    // The key dropped: the process it descends from still says who it is.
    let pid = fixture.load().tasks[0].dispatches[0].pid.expect("pid");
    let dropped = Caller {
        processes: vec![pid],
        ..Caller::api(None)
    };
    assert_eq!(identify(&fixture.store(), &dropped).expect("agent"), agent);
    // Marked as an agent with nothing to say which: it gains nothing.
    let marked = Caller {
        marked: true,
        surface: Surface::Cli { confirmed: true },
        ..Caller::api(None)
    };
    let nobody = identify(&fixture.store(), &marked).expect("agent");
    assert_eq!(nobody, Actor::Agent(None));
    assert!(!fixture.may(&nobody, Action::Send { from: "a" }));

    std::fs::write(fixture.work.join("release"), "").expect("release");
    wait_for("the end", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.load().tasks[0].state == TaskState::Passed
    });
    let run = fixture.load();
    let summary = run.tasks[0].summary.clone().unwrap_or_default();
    assert!(summary.contains("[dispatch key]"), "{summary}");
    assert!(identify(&fixture.store(), &caller).is_err(), "a closed key");
    orch.cancel(&fixture.run, None).expect("cancel");
}

#[test]
fn a_coordinator_neither_forges_a_sender_nor_judges_for_a_person() {
    let mut judged = spec("a");
    judged.gates = vec![GateSpec::Spec(AcceptanceSpec {
        criteria: vec![Criterion {
            text: "reads well".to_owned(),
            check: Vec::new(),
        }],
        verify: SpecVerifier::Person,
        ..AcceptanceSpec::default()
    })];
    let fixture = Fixture::new("coordinator", config("true"), vec![judged]);
    let coordinator = identify(&fixture.store(), &Caller::api(None)).expect("coordinator");
    assert_eq!(coordinator, Actor::Coordinator);
    assert!(fixture.may(
        &coordinator,
        Action::Send {
            from: "coordinator"
        }
    ));
    assert!(!fixture.may(&coordinator, Action::Send { from: "a" }));
    assert!(
        fixture.may(&coordinator, Action::Report { task: "a" }),
        "no agent on it"
    );
    assert!(!fixture.may(&coordinator, Action::Judge { task: "a" }));
    assert!(!fixture.may(&coordinator, Action::Configure { grants: true }));
    assert!(!fixture.may(&coordinator, Action::ReviewFolder));
    assert!(fixture.may(&Actor::Terminal, Action::Judge { task: "a" }));
    let mut settings = fixture.store().load_config();
    settings.terminal_approvals = false;
    fixture.store().save_config(&settings).expect("config");
    assert!(!fixture.may(&Actor::Terminal, Action::Judge { task: "a" }));
    assert!(fixture.may(&Actor::Person, Action::Judge { task: "a" }));
}

/// A process that dropped its key, its mark and its parent is taken for the coordinator. It
/// still answers nothing that is a person's.
#[test]
fn a_detached_process_approves_nothing_a_person_decides() {
    let mut judged = spec("a");
    judged.gates = vec![GateSpec::Spec(AcceptanceSpec {
        criteria: vec![Criterion {
            text: "reads well".to_owned(),
            check: Vec::new(),
        }],
        verify: SpecVerifier::Person,
        ..AcceptanceSpec::default()
    })];
    let fixture = Fixture::new("detached", config("true"), vec![judged]);
    let detached = Caller {
        surface: Surface::Cli { confirmed: false },
        processes: vec![std::process::id()],
        ..Caller::api(None)
    };
    let actor = identify(&fixture.store(), &detached).expect("caller");
    assert_eq!(actor, Actor::Coordinator);
    for refused in [
        Action::Judge { task: "a" },
        Action::Configure { grants: true },
        Action::ReviewFolder,
    ] {
        assert!(!fixture.may(&actor, refused), "{refused:?}");
    }
    let mut orch = fixture.engine();
    let request = orch
        .request_permission(&fixture.run, "a", "rm -rf build", "clean")
        .expect("request");
    let answered = orch.decide_permission(
        &fixture.run,
        &request.id,
        true,
        Decider::Coordinator,
        "fine",
    );
    assert!(answered.is_err(), "coordinators approve nothing by default");
}

#[test]
fn a_nested_run_takes_its_place_from_its_parent_and_only_lowers_limits() {
    let mut settings = config(&keeps_key());
    settings.max_worker_depth = 2;
    let fixture = Fixture::new("nested", settings, vec![spec("a")]);
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    let key = fixture.key();
    let agent = identify(&fixture.store(), &Caller::api(Some(key))).expect("agent");
    let Actor::Agent(agent) = agent else {
        panic!("{agent:?}");
    };
    let mut child_engine = fixture.engine();
    let mut raised = child_engine.config().clone();
    raised.max_retries = 5;
    raised.timeout_secs = 0;
    child_engine.save_config(raised).expect("config");
    child_engine.nest_under(agent.clone());
    let child = child_engine
        .start_planned(
            "child",
            None,
            None,
            vec![spec("c")],
            fixture.work.clone(),
            0,
        )
        .expect("child");
    assert_eq!(child.meta.depth, 1);
    assert!(
        child
            .meta
            .parent
            .as_deref()
            .is_some_and(|p| p.starts_with(&fixture.run))
    );
    assert_eq!(
        (child.tasks[0].max_retries, child.tasks[0].timeout_secs),
        (0, 60)
    );
    let actor = Actor::Agent(agent);
    let drive = |id: &str| authorize(&fixture.store(), &actor, Some(id), Action::Drive).is_ok();
    assert!(drive(&child.meta.id) && !drive(&fixture.run));
    orch.cancel(&fixture.run, None).expect("cancel");
}

#[test]
fn an_agent_waiting_for_an_answer_is_ended_and_the_answer_starts_a_new_one() {
    let mut settings = config(
        "printf '%s' \"$LUMEN_PROMPT\" >> prompts; echo ran >> ran; \
        [ -f answered ] || sleep 600",
    );
    // The wait would be far past the task's time if it counted.
    settings.ask_wait_secs = 2;
    settings.timeout_secs = 1;
    let fixture = Fixture::new("parked", settings, vec![spec("a")]);
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    let (request, waiter) = fixture
        .engine()
        .request_permission_and_wait(&fixture.run, "a", "git push", "publish")
        .expect("ask");
    wait_for("the slot", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.load().tasks[0].blocked.is_some()
    });
    drop(waiter);
    let task = &fixture.load().tasks[0];
    assert_eq!((task.state, task.attempts), (TaskState::Ready, 0));
    assert_eq!(task.dispatches[0].status, DispatchStatus::Interrupted);
    assert_eq!(task.interruptions, 0);
    std::fs::write(fixture.work.join("answered"), "").expect("marker");
    fixture
        .engine()
        .decide_permission(&fixture.run, &request.id, true, Decider::User, "go on")
        .expect("still answerable");
    let run = orch.drive(&fixture.run, 60, 20, false).expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed);
    let prompts = std::fs::read_to_string(fixture.work.join("prompts")).expect("prompts");
    assert!(
        prompts.contains("You asked permission to: git push"),
        "{prompts}"
    );
    assert!(prompts.contains("go on"));
}

#[test]
fn a_clean_quit_counts_against_no_task() {
    let fixture = Fixture::new("quit", config("sleep 600"), vec![spec("a")]);
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    fixture.store().note_quit(&fixture.run).expect("note");
    let mut run = fixture.load();
    lumen_orchestration::graph::interrupt_task(&mut run, "a", 7);
    assert_eq!(run.tasks[0].interruptions, 0);
    orch.cancel(&fixture.run, None).expect("cancel");
    orch.settle(&fixture.run).expect("settle");
}

/// A host that does not look at its cancel flag.
struct Deaf(Arc<AtomicBool>);

impl ProviderHost for Deaf {
    fn run(&self, _task: &ProviderTask) -> AgentOutput {
        while !self.0.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
        }
        AgentOutput {
            code: Some(0),
            stdout: String::new(),
            stderr: String::new(),
            timed_out: false,
            usage: None,
            session: None,
            blocked: None,
        }
    }

    fn append_ledger(&self, _path: &std::path::Path, _lines: &str) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_host_that_ignores_cancel_holds_its_task_and_says_so() {
    let mut settings = config("true");
    settings.worker_kind = AgentKind::Provider;
    settings.timeout_secs = 1;
    let fixture = Fixture::new("deaf", settings, vec![spec("a")]);
    let release = Arc::new(AtomicBool::new(false));
    let mut orch = fixture
        .engine()
        .with_provider_host(Arc::new(Deaf(Arc::clone(&release))), Duration::from_secs(1))
        .with_done_grace(Duration::from_millis(100));
    orch.tick(&fixture.run).expect("tick");
    wait_for("the notice", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.load().tasks[0]
            .error
            .as_deref()
            .is_some_and(|error| error.contains("has not stopped"))
    });
    let task = &fixture.load().tasks[0];
    assert_eq!((task.state, task.dispatches.len()), (TaskState::Running, 1));
    release.store(true, Ordering::SeqCst);
    orch.settle(&fixture.run).expect("settle");
    assert_ne!(fixture.load().tasks[0].state, TaskState::Running);
}

fn post(
    addr: std::net::SocketAddr,
    token: &str,
    key: Option<&str>,
    path: &str,
    body: &str,
) -> String {
    let mut stream = TcpStream::connect(addr).expect("connect");
    let key = key.map_or_else(String::new, |key| {
        format!("X-Lumen-Dispatch-Proof: {key}\r\n")
    });
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\
         Authorization: Bearer {token}\r\n{key}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .expect("write");
    let mut reply = String::new();
    stream.read_to_string(&mut reply).expect("read");
    reply
}

#[test]
fn a_forged_sender_is_refused_over_http_and_mcp() {
    // A task writes to its neighbours in the graph, so `b` builds on `a`.
    let mut after = spec("b");
    after.deps = vec!["a".to_owned()];
    let fixture = Fixture::new("surfaces", config(&keeps_key()), vec![spec("a"), after]);
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    let key = fixture.key();
    let server = start_server(&fixture.data, "127.0.0.1", 0).expect("server");
    let path = format!("/runs/{}/send", fixture.run);
    let status = |key: Option<&str>, from: &str| {
        let body = format!("{{\"from\":\"{from}\",\"to\":\"b\",\"subject\":\"s\",\"body\":\"x\"}}");
        let reply = post(server.addr, &server.token, key, &path, &body);
        reply
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned()
    };
    assert_eq!(status(None, "a"), "403", "the coordinator as a task");
    assert_eq!(status(Some("made-up"), "coordinator"), "403");
    assert_eq!(status(Some(&key), "coordinator"), "403", "an agent as more");
    assert_eq!(status(Some(&key), "a"), "200");
    server.shutdown();

    let call = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
        "name":"orchestrate_send",
        "arguments":{"run":fixture.run,"from":"a","to":"b","subject":"s","body":"x"}}});
    let mut output = Vec::new();
    mcp::serve(&fixture.data, format!("{call}\n").as_bytes(), &mut output).expect("serve");
    let reply = String::from_utf8(output).expect("utf8");
    assert!(reply.contains("only a task's own agent"), "{reply}");
    orch.cancel(&fixture.run, None).expect("cancel");
}

/// A host whose turns write down the key they were handed and wait to be released.
struct Keyed(PathBuf, Arc<AtomicBool>);

impl ProviderHost for Keyed {
    fn run(&self, task: &ProviderTask) -> AgentOutput {
        let key = task
            .env
            .vars()
            .find(|(name, _)| *name == PROOF_VAR)
            .map_or_else(String::new, |(_, value)| value.to_owned());
        std::fs::write(self.0.join(&task.task_id), &key).expect("key");
        while !self.1.load(Ordering::SeqCst) && !task.cancel.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
        }
        AgentOutput {
            code: Some(0),
            stdout: format!("done with {key}"),
            stderr: String::new(),
            timed_out: false,
            usage: None,
            session: None,
            blocked: None,
        }
    }

    fn append_ledger(&self, _path: &std::path::Path, _lines: &str) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn two_provider_agents_of_one_driver_are_told_apart_by_their_keys_only() {
    let mut settings = config("true");
    settings.worker_kind = AgentKind::Provider;
    let fixture = Fixture::in_repo("two-providers", settings, vec![spec("a"), spec("b")]);
    let release = Arc::new(AtomicBool::new(false));
    let host = Keyed(fixture.data.clone(), Arc::clone(&release));
    let mut orch = fixture
        .engine()
        .with_provider_host(Arc::new(host), Duration::from_secs(5));
    orch.tick(&fixture.run).expect("tick");
    // The worktrees are made off the driver; the next tick starts both agents.
    orch.await_worktrees(&fixture.run);
    orch.tick(&fixture.run).expect("tick");
    let key_of = |task: &str| {
        let path = fixture.data.join(task);
        wait_for("a key", || {
            std::fs::read_to_string(&path).is_ok_and(|key| key.len() >= 32)
        });
        std::fs::read_to_string(path).expect("key")
    };
    let (a, b) = (key_of("a"), key_of("b"));
    assert_ne!(a, b);
    let driver = std::process::id();
    let caller = |key: Option<String>| Caller {
        processes: vec![driver],
        ..Caller::api(key)
    };
    for (key, task) in [(a, "a"), (b, "b")] {
        let actor = identify(&fixture.store(), &caller(Some(key))).expect("keyed");
        assert!(
            matches!(&actor, Actor::Agent(Some(agent)) if agent.task_id == task),
            "{actor:?}"
        );
    }
    let nobody = identify(&fixture.store(), &caller(None)).expect("agent");
    assert_eq!(nobody, Actor::Agent(None));
    release.store(true, Ordering::SeqCst);
    orch.settle(&fixture.run).expect("settle");
    let run = fixture.load();
    for task in &run.tasks {
        let summary = task.summary.clone().unwrap_or_default();
        assert!(
            summary.contains(&format!("[{PROOF_VAR}]")),
            "the key was kept: {summary}"
        );
    }
}
