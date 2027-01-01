//! A quit ends what this process started, with stand-in agents that have children, and leaves
//! the run for a resume.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use lumen_common::proc::{GroupState, group_state, login_env, turn_env};
use lumen_common::testutil::{TestDir, is_pid_alive, rerun_with_env, sh_wait_until, wait_for};
use lumen_orchestration::agent::AgentOutput;
use lumen_orchestration::model::{
    AcceptanceSpec, AgentConfig, AgentKind, Criterion, Dispatch, DispatchStatus, GateSpec,
    OrchestrationConfig, Run, SpecVerifier, TaskSpec, TaskState,
};
use lumen_orchestration::quit::{self, QUIT_GRACE, QUIT_LIMIT};
use lumen_orchestration::{DispatchStep, Orchestrator, ProviderHost, ProviderTask, Store};

const DATA: &str = "LUMEN_QUIT_DATA";
const RUN: &str = "LUMEN_QUIT_RUN";

/// Starts a child in its own group and one outside it, notes all three, writes its work and
/// waits to be released.
fn with_children() -> String {
    format!(
        "sleep 600 & inside=$!\nset -m\nsleep 600 & outside=$!\nset +m\n\
         echo work >> work.txt\necho \"$$ $inside $outside\" >> pids\n{}\n\
         kill $inside $outside\necho '{{\"approved\":true,\"status\":\"ok\",\"summary\":\"did it\"}}'",
        sh_wait_until("[ -f release ]")
    )
}

fn shell(script: &str) -> AgentConfig {
    AgentConfig {
        program: "sh".to_owned(),
        args: vec!["-c".to_owned(), script.to_owned()],
    }
}

fn settings(worker: &str) -> OrchestrationConfig {
    OrchestrationConfig {
        worker_agent: shell(worker),
        worker_kind: AgentKind::Command,
        reviewer_kind: AgentKind::Command,
        max_retries: 0,
        timeout_secs: 600,
        worker_auto_release: false,
        ..OrchestrationConfig::default()
    }
}

struct Fixture {
    dir: TestDir,
    data: PathBuf,
    work: PathBuf,
    run: String,
}

impl Drop for Fixture {
    /// Nothing of a test outlives it, also when it failed.
    fn drop(&mut self) {
        quit::reopen(&self.data);
        let _ = self.engine().cancel(&self.run, None);
        for pid in self.pids() {
            if is_pid_alive(pid) {
                let _ = lumen_common::proc::command("kill")
                    .args(["-KILL", &pid.to_string()])
                    .stderr(Stdio::null())
                    .status();
            }
        }
    }
}

fn spec(id: &str, gates: Vec<GateSpec>) -> TaskSpec {
    TaskSpec {
        id: id.to_owned(),
        title: id.to_owned(),
        prompt: id.to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates,
        max_retries: None,
        timeout_secs: None,
    }
}

impl Fixture {
    /// A run without a repository, so that everything works in one folder, one task at once.
    fn new(tag: &str, worker: &str, tasks: Vec<TaskSpec>) -> Self {
        Self::with(tag, settings(worker), tasks)
    }

    fn with(tag: &str, config: OrchestrationConfig, tasks: Vec<TaskSpec>) -> Self {
        Self::start(tag, config, tasks, false)
    }

    /// `repo`: the folder is a repository, so that every task works in a worktree of its own
    /// and they work side by side. A stand-in finds the folder beside its data directory.
    fn start(tag: &str, config: OrchestrationConfig, tasks: Vec<TaskSpec>, repo: bool) -> Self {
        let dir = TestDir::new(tag);
        let data = dir.join("data");
        let work = dir.join("work");
        std::fs::create_dir_all(&work).expect("workspace");
        if repo {
            std::fs::write(work.join("a.txt"), "a\n").expect("file");
            lumen_common::testutil::init_repo(&work);
            lumen_common::testutil::git(&work, &["add", "-A"]);
            lumen_common::testutil::git(&work, &["commit", "-q", "-m", "init"]);
        }
        let mut orch = Orchestrator::open(&data);
        orch.save_config(config).expect("config");
        let run = orch
            .start_with_specs("goal", repo.then_some(&*work), None, tasks, work.clone())
            .expect("run")
            .meta
            .id;
        Self {
            dir,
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

    /// The next start of the app tells that the run waits, and resuming gives the task back
    /// without a used attempt.
    fn resume(&self) {
        quit::reopen(&self.data);
        // A thread that waited for an agent lets go of the run just after it reports; in the
        // app the process is gone by then.
        wait_for("the run to be let go", || {
            !self.store().driver_held(&self.run)
        });
        let waits = self.store().person_waits();
        assert_eq!(waits.len(), 1, "{waits:?}");
        assert_eq!(waits[0].resume, ["a"], "{waits:?}");
        assert_eq!(self.engine().recover(&self.run).expect("recover"), ["a"]);
        let task = self.load().tasks[0].clone();
        assert_eq!(task.interruptions, 0);
        assert_eq!(task.dispatches[0].status, DispatchStatus::Interrupted);
        assert_eq!((task.state, task.attempts), (TaskState::Ready, 0));
    }

    /// Every process the stand-ins noted.
    fn pids(&self) -> Vec<u32> {
        pids_in(&self.work.join("pids"))
    }

    fn release(&self) {
        std::fs::write(self.work.join("release"), "").expect("release");
    }
}

/// What stops Lumen stops these too, before the quit could ask them: a service manager
/// signals every process of a unit at once.
fn stopped_from_outside(pids: &[u32]) {
    let pids: Vec<String> = pids.iter().map(u32::to_string).collect();
    let sent = lumen_common::proc::command("kill")
        .arg("-TERM")
        .args(&pids)
        .status()
        .expect("kill");
    assert!(sent.success());
}

fn pids_in(path: &Path) -> Vec<u32> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|pid| pid.parse().ok())
        .collect()
}

fn wait_until_gone(pids: &[u32]) {
    wait_for("the processes to be gone", || {
        !pids.iter().copied().any(is_pid_alive)
    });
}

#[test]
fn a_quit_ends_the_agent_and_its_children_and_a_resume_uses_no_attempt() {
    let fixture = Fixture::new("quit-tree", &with_children(), vec![spec("a", Vec::new())]);
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    wait_for("the children", || fixture.pids().len() == 3);
    let pids = fixture.pids();
    assert_eq!(quit::running(&fixture.data), 1);

    quit::begin(&fixture.data).wait();
    wait_until_gone(&pids);
    assert!(fixture.store().quit_marked(&fixture.run));
    // The driver that goes on ticking while the app closes changes nothing and starts nothing.
    // On a busy machine the thread that waited may report after the quit gave up on it.
    wait_for("the end of the agent to be collected", || {
        orch.tick(&fixture.run).expect("tick");
        quit::running(&fixture.data) == 0
    });
    let task = fixture.load().tasks[0].clone();
    assert_eq!(task.state, TaskState::Running);
    assert_eq!(task.dispatches.len(), 1);
    assert_eq!(task.dispatches[0].status, DispatchStatus::Running);
    drop(orch);

    fixture.resume();
    fixture.release();
    let run = fixture
        .engine()
        .drive(&fixture.run, 120, 20, false)
        .expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed);
    assert_eq!(run.tasks[0].attempts, 1);
    let work = std::fs::read_to_string(fixture.work.join("work.txt")).expect("work");
    assert_eq!(work, "work\nwork\n", "what was done before stays");
    assert!(!fixture.store().quit_marked(&fixture.run), "driven again");
}

#[test]
fn a_driver_that_goes_on_without_a_resume_counts_no_interruption() {
    let fixture = Fixture::new("quit-tick", &with_children(), vec![spec("a", Vec::new())]);
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    wait_for("the children", || fixture.pids().len() == 3);
    quit::begin(&fixture.data).wait();
    wait_until_gone(&fixture.pids());
    drop(orch);

    quit::reopen(&fixture.data);
    fixture.release();
    let run = fixture
        .engine()
        .drive(&fixture.run, 120, 20, false)
        .expect("drive");
    let task = &run.tasks[0];
    assert_eq!((task.interruptions, task.attempts), (0, 1));
    assert_eq!(task.state, TaskState::Passed);
    assert!(task.dispatches[0].quit, "the log says it was on purpose");
}

/// An agent that writes down, when it is asked to leave, whether its run was marked by then.
fn says_whether_marked() -> String {
    format!(
        "mark=\"$LUMEN_ORCHESTRATION_DATA_DIR/orchestration/runs/$LUMEN_ORCHESTRATION_RUN_ID/quit\"\n\
         trap 'if [ -f \"$mark\" ]; then echo marked > asked; else echo early > asked; fi; exit 0' TERM\n\
         echo $$ >> pids\n{}",
        sh_wait_until("[ -f release ]")
    )
}

#[test]
fn the_mark_is_on_disk_when_an_agent_is_asked_to_leave() {
    let worker = says_whether_marked();
    let fixture = Fixture::new("quit-mark", &worker, vec![spec("a", Vec::new())]);
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    wait_for("the agent", || fixture.pids().len() == 1);
    quit::begin(&fixture.data).wait();
    let asked = std::fs::read_to_string(fixture.work.join("asked")).expect("asked");
    assert_eq!(asked, "marked\n");
}

/// How long a write waits for the store's lock when nothing quits.
const LOCK_TIMEOUT: Duration = Duration::from_secs(3);

#[test]
fn a_store_lock_held_elsewhere_delays_no_quit() {
    // A write gives the lock up once the quit has given the dispatches under way their time,
    // well before it would by itself. Without that, what follows still passes, only later.
    let fixture = Fixture::new("quit-lock", "exit 0", vec![spec("a", Vec::new())]);
    let lock = hold_lock(&fixture);
    let asked = Instant::now();
    quit::begin(&fixture.data).wait();
    let written = fixture.store().with_lock(|_| Ok(()));
    assert!(written.is_err(), "the lock is held");
    assert!(
        asked.elapsed() >= Duration::from_millis(900),
        "it had no time"
    );
    assert!(
        asked.elapsed() < LOCK_TIMEOUT - Duration::from_millis(500),
        "it waited for the lock as if nothing quit: {:?}",
        asked.elapsed()
    );
    drop(lock);
    drop(fixture);

    // Held while the agent works: the mark takes no lock, so it is there when the agent is
    // asked to leave.
    let worker = says_whether_marked();
    let fixture = Fixture::new("quit-lock", &worker, vec![spec("a", Vec::new())]);
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    wait_for("the agent", || fixture.pids().len() == 1);
    let lock = hold_lock(&fixture);
    quit::begin(&fixture.data).wait();
    let asked = std::fs::read_to_string(fixture.work.join("asked")).expect("asked");
    assert_eq!(asked, "marked\n");
    drop((orch, lock));
    fixture.resume();

    // Held since before the process is recorded: the agent is ended all the same, and the
    // dispatch that could not record it is resumed.
    let fixture = Fixture::new("quit-lock", &with_children(), vec![spec("a", Vec::new())]);
    let (sender, held) = std::sync::mpsc::channel();
    let data = fixture.data.clone();
    let path = fixture.data.join("orchestration/.lock");
    let mut orch = fixture.engine().with_step_hook(move |step| {
        if step == DispatchStep::Spawned {
            let lock = lumen_common::fslock::lock_file(&path, QUIT_LIMIT).expect("lock");
            sender.send((lock, quit::begin(&data))).expect("send");
        }
    });
    let _ = orch.tick(&fixture.run);
    let (lock, quitting) = held.recv().expect("quit");
    quitting.wait();
    wait_until_gone(&fixture.pids());
    assert!(fixture.store().quit_marked(&fixture.run));
    drop((orch, lock));
    fixture.resume();
}

fn hold_lock(fixture: &Fixture) -> std::fs::File {
    let path = fixture.data.join("orchestration/.lock");
    lumen_common::fslock::lock_file(&path, QUIT_LIMIT).expect("lock")
}

#[test]
fn a_worker_that_died_before_the_quit_could_ask_it_costs_no_attempt() {
    // No retries: one failed attempt would fail the task for good.
    let worker = format!("echo $$ >> pids\n{}", sh_wait_until("[ -f release ]"));
    let fixture = Fixture::new("quit-died", &worker, vec![spec("a", Vec::new())]);
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    wait_for("the agent", || fixture.pids().len() == 1);
    stopped_from_outside(&fixture.pids());
    wait_until_gone(&fixture.pids());

    quit::begin(&fixture.data).wait();
    orch.tick(&fixture.run).expect("tick");
    let task = fixture.load().tasks[0].clone();
    assert_eq!(task.state, TaskState::Running, "{:?}", task.error);
    assert_eq!(task.dispatches[0].status, DispatchStatus::Running);
    drop(orch);

    fixture.resume();
    fixture.release();
    let run = fixture
        .engine()
        .drive(&fixture.run, 120, 20, false)
        .expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed);
    assert_eq!(run.tasks[0].attempts, 1);
}

#[test]
fn a_gate_that_died_before_the_quit_could_ask_it_is_not_judged() {
    let gate = GateSpec::Tests {
        command: [
            "sh",
            "-c",
            "[ -f release ] && exit 0; echo $$ >> pids; exec sleep 600",
        ]
        .map(str::to_owned)
        .to_vec(),
    };
    let fixture = Fixture::new(
        "quit-gate-died",
        "echo done >> work.txt",
        vec![spec("a", vec![gate])],
    );
    let mut orch = fixture.engine();
    wait_for("the gate", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.pids().len() == 1
    });
    stopped_from_outside(&fixture.pids());
    wait_until_gone(&fixture.pids());

    quit::begin(&fixture.data).wait();
    orch.tick(&fixture.run).expect("tick");
    let task = fixture.load().tasks[0].clone();
    assert_eq!(task.state, TaskState::Verifying, "{:?}", task.error);
    assert_eq!(task.attempts, 1, "the work is not sent back");
    drop(orch);

    quit::reopen(&fixture.data);
    fixture.engine().recover(&fixture.run).expect("recover");
    fixture.release();
    let run = fixture
        .engine()
        .drive(&fixture.run, 120, 20, false)
        .expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed);
    assert_eq!(run.tasks[0].attempts, 1);
    let work = std::fs::read_to_string(fixture.work.join("work.txt")).expect("work");
    assert_eq!(work, "done\n", "finished work is not repeated");
}

/// A service manager stops everything at once, and what traps the signal may still exit 0.
#[test]
fn a_worker_that_left_cleanly_without_a_status_during_a_quit_is_not_done() {
    let worker = format!(
        "trap 'exit 0' TERM\necho $$ >> pids\n{}",
        sh_wait_until("[ -f release ]")
    );
    let fixture = Fixture::new("quit-trap", &worker, vec![spec("a", Vec::new())]);
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    wait_for("the agent", || fixture.pids().len() == 1);
    stopped_from_outside(&fixture.pids());
    wait_until_gone(&fixture.pids());

    quit::begin(&fixture.data).wait();
    orch.tick(&fixture.run).expect("tick");
    let task = fixture.load().tasks[0].clone();
    assert_eq!(task.state, TaskState::Running, "{:?}", task.error);
    assert_eq!(task.dispatches[0].status, DispatchStatus::Running);
    drop(orch);
    fixture.resume();
}

/// Says what it did and nothing else, as a provider's turn does.
struct Told;

impl ProviderHost for Told {
    fn run(&self, _task: &ProviderTask) -> AgentOutput {
        AgentOutput {
            code: Some(0),
            stdout: "did it".to_owned(),
            stderr: String::new(),
            timed_out: false,
            usage: None,
            session: None,
            blocked: None,
        }
    }

    fn append_ledger(&self, _path: &Path, _lines: &str) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_providers_turn_that_ended_before_a_quit_is_not_paid_for_again() {
    let mut config = settings("exit 9");
    config.worker_kind = AgentKind::Provider;
    let fixture = Fixture::with("quit-turn", config, vec![spec("a", Vec::new())]);
    let mut orch = fixture
        .engine()
        .with_provider_host(Arc::new(Told), Duration::from_secs(5));
    orch.tick(&fixture.run).expect("tick");
    // Queued for the driver: it finished, and the quit has nothing to ask.
    wait_for("the turn to end", || quit::running(&fixture.data) == 0);
    quit::begin(&fixture.data).wait();
    orch.tick(&fixture.run).expect("tick");
    let task = fixture.load().tasks[0].clone();
    assert_eq!(task.state, TaskState::Passed, "{:?}", task.error);
}

#[test]
fn a_gate_command_that_left_cleanly_during_a_quit_runs_again() {
    let gate = GateSpec::Tests {
        command: [
            "sh",
            "-c",
            "trap 'exit 0' TERM; [ -f release ] && { echo again >> again; exit 0; }; \
             echo $$ >> pids; while :; do sleep 0.05; done",
        ]
        .map(str::to_owned)
        .to_vec(),
    };
    let fixture = Fixture::new("quit-gate-trap", "exit 0", vec![spec("a", vec![gate])]);
    let mut orch = fixture.engine();
    wait_for("the gate", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.pids().len() == 1
    });
    stopped_from_outside(&fixture.pids());
    wait_until_gone(&fixture.pids());

    quit::begin(&fixture.data).wait();
    orch.tick(&fixture.run).expect("tick");
    let task = fixture.load().tasks[0].clone();
    assert_eq!(task.state, TaskState::Verifying, "{:?}", task.gate_output);
    drop(orch);

    quit::reopen(&fixture.data);
    fixture.engine().recover(&fixture.run).expect("recover");
    fixture.release();
    let run = fixture
        .engine()
        .drive(&fixture.run, 120, 20, false)
        .expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed);
    assert!(fixture.work.join("again").exists(), "the gate ran again");
}

/// The added tests are tried on the old code too. A run of them that a quit cut off says
/// nothing about whether they fail there.
#[test]
fn a_baseline_run_cut_off_by_a_quit_does_not_judge_the_task() {
    let seen = TestDir::new("quit-baseline-seen");
    let pids = seen.join("pids");
    let release = seen.join("release");
    let gate = GateSpec::Tests {
        command: vec![
            "sh".to_owned(),
            "-c".to_owned(),
            format!(
                "grep -q changed a.txt && exit 0; [ -f '{}' ] && exit 1; echo $$ >> '{}'; \
                 exec sleep 600",
                release.display(),
                pids.display()
            ),
        ],
    };
    let worker = "mkdir -p tests; echo 'fn t() {}' > tests/new.rs; echo changed >> a.txt";
    let fixture = Fixture::start(
        "quit-baseline",
        settings(worker),
        vec![spec("a", vec![gate])],
        true,
    );
    let mut orch = fixture.engine();
    wait_for("the run on the old code", || {
        orch.tick(&fixture.run).expect("tick");
        pids_in(&pids).len() == 1
    });
    stopped_from_outside(&pids_in(&pids));
    wait_until_gone(&pids_in(&pids));

    quit::begin(&fixture.data).wait();
    orch.tick(&fixture.run).expect("tick");
    let task = fixture.load().tasks[0].clone();
    assert_eq!(task.state, TaskState::Verifying, "{:?}", task.gate_output);
    drop(orch);

    quit::reopen(&fixture.data);
    fixture.engine().recover(&fixture.run).expect("recover");
    std::fs::write(&release, "").expect("release");
    let run = fixture
        .engine()
        .drive(&fixture.run, 120, 20, false)
        .expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed);
}

#[test]
fn a_run_that_also_waits_for_a_person_still_says_what_the_quit_cut_off() {
    let judged = spec(
        "a",
        vec![GateSpec::Spec(AcceptanceSpec {
            criteria: vec![Criterion {
                text: "reads well".to_owned(),
                check: Vec::new(),
            }],
            verify: SpecVerifier::Person,
            ..AcceptanceSpec::default()
        })],
    );
    // The first task is done at once and waits for a person; the second works on.
    let worker = "[ \"$LUMEN_ORCHESTRATION_TASK_ID\" = a ] && { echo work > new.txt; exit 0; }\n\
                  echo $$ >> \"$LUMEN_ORCHESTRATION_DATA_DIR/../work/pids\"\nexec sleep 600";
    let tasks = vec![judged, spec("b", Vec::new())];
    let fixture = Fixture::start("quit-both", settings(worker), tasks, true);
    let mut orch = fixture.engine();
    wait_for(
        "one task to wait for a person and the other's agent",
        || {
            orch.tick(&fixture.run).expect("tick");
            let waits = fixture.store().person_waits();
            fixture.pids().len() == 1 && waits.iter().any(|wait| wait.tasks == ["a"])
        },
    );
    quit::begin(&fixture.data).wait();
    wait_until_gone(&fixture.pids());
    drop(orch);

    quit::reopen(&fixture.data);
    let waits = fixture.store().person_waits();
    let run = fixture.load();
    let tasks: Vec<_> = run
        .tasks
        .iter()
        .map(|task| (task.state, &task.error))
        .collect();
    assert_eq!(waits.len(), 1, "{:?} {tasks:?}", run.state);
    assert_eq!(waits[0].tasks, ["a"], "{waits:?}");
    assert_eq!(waits[0].resume, ["b"], "{waits:?}");
}

/// Runs the script as its agent. It ends it when it is cancelled, or, `deaf`, never looks.
struct Scripted {
    script: String,
    deaf: bool,
}

impl ProviderHost for Scripted {
    fn run(&self, task: &ProviderTask) -> AgentOutput {
        let mut command = lumen_common::proc::command("sh");
        command
            .args(["-c", &self.script])
            .current_dir(&task.cwd)
            .stdout(Stdio::null());
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let (mut child, _listed) = task
            .env
            .scope(|| turn_env::spawn(&mut command))
            .expect("agent");
        while !self.deaf && matches!(child.try_wait(), Ok(None)) {
            if task.cancel.load(Ordering::SeqCst) {
                lumen_common::proc::kill_tree(&mut child);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let code = child.wait().expect("wait").code();
        AgentOutput {
            code,
            stdout: "{\"approved\":true,\"status\":\"ok\",\"summary\":\"did it\"}".to_owned(),
            stderr: String::new(),
            timed_out: false,
            usage: None,
            session: None,
            blocked: None,
        }
    }

    fn append_ledger(&self, _path: &Path, _lines: &str) -> std::io::Result<()> {
        Ok(())
    }
}

fn with_host(fixture: &Fixture, deaf: bool) -> Orchestrator {
    let script = with_children();
    fixture.engine().with_provider_host(
        Arc::new(Scripted { script, deaf }),
        Duration::from_secs(600),
    )
}

#[test]
fn a_quit_ends_a_provider_agent_also_when_its_host_does_not_come_back() {
    for deaf in [false, true] {
        let mut config = settings("exit 9");
        config.worker_kind = AgentKind::Provider;
        let fixture = Fixture::with("quit-provider", config, vec![spec("a", Vec::new())]);
        let mut orch = with_host(&fixture, deaf);
        orch.tick(&fixture.run).expect("tick");
        wait_for("the children", || fixture.pids().len() == 3);
        let pids = fixture.pids();
        assert_eq!(quit::running(&fixture.data), 1);

        quit::begin(&fixture.data).wait();
        wait_until_gone(&pids);
        orch.tick(&fixture.run).expect("tick");
        assert_eq!(fixture.load().tasks[0].state, TaskState::Running);
        drop(orch);

        fixture.resume();
        fixture.release();
        let run = with_host(&fixture, false)
            .drive(&fixture.run, 120, 20, false)
            .expect("drive");
        assert_eq!(run.tasks[0].state, TaskState::Passed);
        assert_eq!(run.tasks[0].attempts, 1);
    }
}

#[test]
fn a_quit_ends_a_reviewer_and_a_resume_asks_again_without_new_work() {
    for kind in [AgentKind::Command, AgentKind::Provider] {
        let mut config = settings("echo done >> done.txt");
        config.reviewer_kind = kind;
        config.reviewer_agent = shell(&with_children());
        let review = GateSpec::Review {
            prompt: "look".to_owned(),
        };
        let fixture = Fixture::with("quit-review", config, vec![spec("a", vec![review])]);
        let mut orch = with_host(&fixture, false);
        wait_for("the reviewer", || {
            orch.tick(&fixture.run).expect("tick");
            fixture.pids().len() == 3
        });

        quit::begin(&fixture.data).wait();
        wait_until_gone(&fixture.pids());
        orch.tick(&fixture.run).expect("tick");
        let task = fixture.load().tasks[0].clone();
        assert_eq!(task.state, TaskState::Review, "not judged: {kind:?}");
        drop(orch);

        quit::reopen(&fixture.data);
        assert_eq!(
            fixture.engine().recover(&fixture.run).expect("recover"),
            ["a"]
        );
        fixture.release();
        let run = with_host(&fixture, false)
            .drive(&fixture.run, 120, 20, false)
            .expect("drive");
        let task = &run.tasks[0];
        assert_eq!(task.state, TaskState::Passed, "{:?}", task.error);
        assert_eq!((task.attempts, task.interruptions), (1, 0));
        let done = std::fs::read_to_string(fixture.work.join("done.txt")).expect("done");
        assert_eq!(done, "done\n", "finished work is not repeated");
    }
}

mod alone {
    use super::*;

    #[test]
    fn an_agent_that_ignores_the_request_is_killed_after_the_grace() {
        // A process of its own: a quit or a reopen of another test moves the time every child
        // of the process has to leave by.
        if rerun_with_env(
            module_path!(),
            "an_agent_that_ignores_the_request_is_killed_after_the_grace",
            &[],
        ) {
            return;
        }
        let worker = format!(
            "trap '' TERM\nsleep 600 & echo \"$$ $!\" >> pids\n{}",
            sh_wait_until("[ -f release ]")
        );
        let fixture = Fixture::new("quit-deaf", &worker, vec![spec("a", Vec::new())]);
        let mut orch = fixture.engine();
        orch.tick(&fixture.run).expect("tick");
        wait_for("the agent", || fixture.pids().len() == 2);

        let before = Instant::now();
        let late = quit::begin(&fixture.data).late();
        assert!(before.elapsed() >= QUIT_GRACE, "asked before it is killed");
        // The thread that waits for the agent kills it when the grace is over. Had it gone on
        // waiting for the agent to leave, the quit would have had to do it, a second later.
        assert_eq!(late, 0, "nothing ended the agent in time");
        // Past the documented bound: a loaded machine is slow, a missing kill takes minutes.
        assert!(before.elapsed() < QUIT_LIMIT * 4, "{:?}", before.elapsed());
        wait_until_gone(&fixture.pids());
    }
}

#[test]
fn a_quit_during_a_dispatch_leaves_no_agent_without_a_record() {
    for at in [DispatchStep::Recorded, DispatchStep::Spawned] {
        let worker = format!("echo $$ >> pids\n{}", sh_wait_until("[ -f release ]"));
        let tasks = vec![spec("a", Vec::new()), spec("b", Vec::new())];
        let fixture = Fixture::new("quit-dispatch", &worker, tasks);
        let data = fixture.data.clone();
        let (quitting, quits) = std::sync::mpsc::channel();
        let mut orch = fixture.engine().with_step_hook(move |step| {
            if step == at {
                quitting.send(quit::begin(&data)).expect("send");
            }
        });
        orch.tick(&fixture.run).expect("tick");
        quits.recv().expect("quit").wait();

        let run = fixture.load();
        let dispatches: Vec<&Dispatch> =
            run.tasks.iter().flat_map(|task| &task.dispatches).collect();
        assert_eq!(dispatches.len(), 1, "nothing starts once quitting: {at:?}");
        assert!(fixture.store().quit_marked(&fixture.run), "{at:?}");
        if at == DispatchStep::Spawned {
            let pid = dispatches[0].pid.expect("recorded");
            wait_for("the agent to be gone", || {
                group_state(pid, None) == GroupState::Gone
            });
        } else {
            assert_eq!(dispatches[0].pid, None, "it did not start any more");
            assert!(fixture.pids().is_empty());
        }
        drop(orch);
        let first = run.tasks.iter().find(|task| !task.dispatches.is_empty());
        let first = first.expect("dispatched").id.clone();
        quit::reopen(&fixture.data);
        let resumed = fixture.engine().recover(&fixture.run).expect("recover");
        assert_eq!(resumed, [first], "{at:?}");
        assert!(fixture.load().tasks.iter().all(|task| task.attempts == 0));
    }
}

#[test]
fn a_quit_ends_a_gate_command_and_a_resume_runs_it_again() {
    let gate = GateSpec::Tests {
        command: [
            "sh",
            "-c",
            "[ -f release ] && exit 0; sleep 600 & echo \"$$ $!\" >> pids; wait",
        ]
        .map(str::to_owned)
        .to_vec(),
    };
    let fixture = Fixture::new(
        "quit-gate",
        "echo done >> work.txt",
        vec![spec("a", vec![gate])],
    );
    let mut orch = fixture.engine();
    wait_for("the gate", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.pids().len() == 2
    });

    quit::begin(&fixture.data).wait();
    wait_until_gone(&fixture.pids());
    orch.tick(&fixture.run).expect("tick");
    let task = fixture.load().tasks[0].clone();
    assert_eq!(task.state, TaskState::Verifying, "not judged");
    drop(orch);

    quit::reopen(&fixture.data);
    fixture.engine().recover(&fixture.run).expect("recover");
    fixture.release();
    let run = fixture
        .engine()
        .drive(&fixture.run, 120, 20, false)
        .expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed);
    assert_eq!(run.tasks[0].attempts, 1);
    let work = std::fs::read_to_string(fixture.work.join("work.txt")).expect("work");
    assert_eq!(work, "done\n", "finished work is not repeated");
}

#[test]
fn a_quit_ends_the_planner_and_no_new_one_starts() {
    let dir = TestDir::new("quit-planner");
    let data = dir.join("data");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).expect("workspace");
    let mut orch = Orchestrator::open(&data);
    let mut config = orch.config().clone();
    config.coordinator_agent = AgentConfig {
        program: "sh".to_owned(),
        args: vec![
            "-c".to_owned(),
            "sleep 600 & echo \"$$ $!\" > pids; wait".to_owned(),
        ],
    };
    orch.save_config(config).expect("config");
    let planning = {
        let (data, work) = (data.clone(), work.clone());
        std::thread::spawn(move || {
            let stop = std::sync::atomic::AtomicBool::new(false);
            Orchestrator::open(&data).plan("goal", &work, &stop)
        })
    };
    wait_for("the planner", || pids_in(&work.join("pids")).len() == 2);

    quit::begin(&data).wait();
    assert!(planning.join().expect("thread").is_err());
    wait_until_gone(&pids_in(&work.join("pids")));
    let stop = std::sync::atomic::AtomicBool::new(false);
    assert!(orch.plan("goal", &work, &stop).is_err());
    quit::reopen(&data);
}

/// Not a test of its own: the other process of the test below.
#[test]
fn a_driver_in_a_process_of_its_own() {
    let (Ok(data), Ok(run)) = (login_env::var(DATA), login_env::var(RUN)) else {
        return;
    };
    Orchestrator::open(Path::new(&data))
        .drive(&run, 120, 20, false)
        .expect("drive");
}

#[test]
fn a_quit_leaves_what_another_process_drives() {
    let worker = format!(
        "echo $$ >> \"pids-$LUMEN_ORCHESTRATION_RUN_ID\"\n{}\necho '{{\"status\":\"ok\"}}'",
        sh_wait_until("[ -f release ]")
    );
    let fixture = Fixture::new("quit-foreign", &worker, vec![spec("a", Vec::new())]);
    // A second run of the same data folder, in a folder of its own.
    let elsewhere = fixture.dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("folder");
    let other = fixture
        .engine()
        .start_with_specs(
            "goal",
            None,
            None,
            vec![spec("a", Vec::new())],
            elsewhere.clone(),
        )
        .expect("run")
        .meta
        .id;
    let mut foreign = lumen_common::proc::command(std::env::current_exe().expect("test binary"))
        .args(["a_driver_in_a_process_of_its_own", "--exact", "--nocapture"])
        .env(DATA, &fixture.data)
        .env(RUN, &other)
        .stdout(Stdio::null())
        .spawn()
        .expect("driver");
    let theirs = elsewhere.join(format!("pids-{other}"));
    wait_for("their agent", || !pids_in(&theirs).is_empty());
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    let ours = fixture.work.join(format!("pids-{}", fixture.run));
    wait_for("our agent", || !pids_in(&ours).is_empty());

    quit::begin(&fixture.data).wait();
    wait_until_gone(&pids_in(&ours));
    assert!(pids_in(&theirs).into_iter().all(is_pid_alive));
    let other_run = Store::new(&fixture.data).load_run(&other).expect("run");
    assert!(!other_run.tasks[0].dispatches[0].quit);
    assert!(!fixture.store().quit_marked(&other));

    // It finishes as if nothing had happened.
    std::fs::write(elsewhere.join("release"), "").expect("release");
    assert!(foreign.wait().expect("driver").success());
    let other_run = Store::new(&fixture.data).load_run(&other).expect("run");
    assert_eq!(other_run.tasks[0].state, TaskState::Passed);
}
