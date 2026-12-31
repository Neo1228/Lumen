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
use std::time::{Duration, Instant};

use lumen_common::proc::{GroupState, group_state, login_env};
use lumen_common::testutil::{TestDir, is_pid_alive, sh_wait_until, wait_for};
use lumen_orchestration::model::{
    AgentConfig, Dispatch, DispatchStatus, GateSpec, OrchestrationConfig, Run, TaskSpec, TaskState,
};
use lumen_orchestration::quit::{self, QUIT_GRACE};
use lumen_orchestration::{DispatchStep, Orchestrator, Store};

const DATA: &str = "LUMEN_QUIT_DATA";
const RUN: &str = "LUMEN_QUIT_RUN";

/// Starts a child in its own group and one outside it, notes all three, writes its work and
/// waits to be released.
fn with_children() -> String {
    format!(
        "sleep 600 & inside=$!\nset -m\nsleep 600 & outside=$!\nset +m\n\
         echo work >> work.txt\necho \"$$ $inside $outside\" >> pids\n{}\n\
         kill $inside $outside\necho '{{\"status\":\"ok\",\"summary\":\"did it\"}}'",
        sh_wait_until("[ -f release ]")
    )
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
        let dir = TestDir::new(tag);
        let data = dir.join("data");
        let work = dir.join("work");
        std::fs::create_dir_all(&work).expect("workspace");
        Self::open(dir, data, work, worker, tasks)
    }

    fn open(
        dir: TestDir,
        data: PathBuf,
        work: PathBuf,
        worker: &str,
        tasks: Vec<TaskSpec>,
    ) -> Self {
        let mut orch = Orchestrator::open(&data);
        orch.save_config(OrchestrationConfig {
            worker_agent: AgentConfig {
                program: "sh".to_owned(),
                args: vec!["-c".to_owned(), worker.to_owned()],
            },
            max_retries: 0,
            timeout_secs: 600,
            worker_auto_release: false,
            ..OrchestrationConfig::default()
        })
        .expect("config");
        let run = orch
            .start_with_specs("goal", None, None, tasks, work.clone())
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

    fn load(&self) -> Run {
        Store::new(&self.data).load_run(&self.run).expect("run")
    }

    fn dispatch(&self) -> Dispatch {
        self.load().tasks[0].dispatches[0].clone()
    }

    /// Every process the stand-ins noted.
    fn pids(&self) -> Vec<u32> {
        pids_in(&self.work.join("pids"))
    }

    fn release(&self) {
        std::fs::write(self.work.join("release"), "").expect("release");
    }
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
    let dispatch = fixture.dispatch();
    assert!(dispatch.quit, "noted as ended on purpose");
    // The driver that goes on ticking while the app closes changes nothing and starts nothing.
    orch.tick(&fixture.run).expect("tick");
    let task = fixture.load().tasks[0].clone();
    assert_eq!(task.state, TaskState::Running);
    assert_eq!(task.dispatches.len(), 1);
    assert_eq!(task.dispatches[0].status, DispatchStatus::Running);
    assert_eq!(quit::running(&fixture.data), 0);
    drop(orch);

    // The next start of the app.
    quit::reopen(&fixture.data);
    assert!(
        Store::new(&fixture.data)
            .resume_wait(&fixture.run)
            .is_some()
    );
    assert_eq!(
        fixture.engine().recover(&fixture.run).expect("recover"),
        ["a"]
    );
    let task = fixture.load().tasks[0].clone();
    assert_eq!((task.state, task.attempts), (TaskState::Ready, 0));
    assert_eq!(task.interruptions, 0);
    fixture.release();
    let run = fixture
        .engine()
        .drive(&fixture.run, 120, 20, false)
        .expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed);
    assert_eq!(run.tasks[0].attempts, 1);
    let work = std::fs::read_to_string(fixture.work.join("work.txt")).expect("work");
    assert_eq!(work, "work\nwork\n", "what was done before stays");
}

#[test]
fn an_agent_that_ignores_the_request_is_killed_after_the_grace() {
    let worker = format!(
        "trap '' TERM\nsleep 600 & echo \"$$ $!\" >> pids\n{}",
        sh_wait_until("[ -f release ]")
    );
    let fixture = Fixture::new("quit-deaf", &worker, vec![spec("a", Vec::new())]);
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    wait_for("the agent", || fixture.pids().len() == 2);

    let before = Instant::now();
    quit::begin(&fixture.data).wait();
    assert!(before.elapsed() >= QUIT_GRACE, "asked before it is killed");
    // Far past the documented bound: a loaded machine is slow, a missing kill takes minutes.
    assert!(before.elapsed() < Duration::from_secs(60));
    wait_until_gone(&fixture.pids());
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
        let pid = dispatches[0].pid.expect("recorded");
        assert!(dispatches[0].quit, "{at:?}");
        wait_for("the agent to be gone", || {
            group_state(pid, None) == GroupState::Gone
        });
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

    // It finishes as if nothing had happened.
    std::fs::write(elsewhere.join("release"), "").expect("release");
    assert!(foreign.wait().expect("driver").success());
    let other_run = Store::new(&fixture.data).load_run(&other).expect("run");
    assert_eq!(other_run.tasks[0].state, TaskState::Passed);
}
