//! The copy of Lumen that agents and gate commands start through: in a home of its own, so that
//! the command line makes one as it does for a person.
#![cfg(unix)]
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]

use std::path::{Path, PathBuf};
use std::process::Output;

use lumen_common::sandbox::{self, Level, Support};
use lumen_common::testutil::TestDir;
use lumen_orchestration::Orchestrator;
use lumen_orchestration::model::{
    AgentConfig, AgentKind, GateSpec, OrchestrationConfig, Task, TaskSpec, TaskState,
};

struct Lumen {
    dir: TestDir,
    home: PathBuf,
}

impl Lumen {
    fn new(tag: &str) -> Self {
        let dir = TestDir::with_prefix("lumen-cli", tag);
        let home = dir.join("home");
        std::fs::create_dir_all(&home).expect("home");
        Self { dir, home }
    }

    fn copies(&self) -> PathBuf {
        self.home.join(".cache/lumen-launcher")
    }

    /// A run of one task whose agent is the shell script `agent`, driven by the command line.
    fn run(&self, name: &str, level: Level, agent: &str, gate: &str) -> (Task, Output) {
        let bin = Path::new(env!("CARGO_BIN_EXE_lumen-orchestrate"));
        self.run_by(bin, name, level, agent, gate)
    }

    fn run_by(
        &self,
        bin: &Path,
        name: &str,
        level: Level,
        agent: &str,
        gate: &str,
    ) -> (Task, Output) {
        let (data, work) = (
            self.dir.join(name).join("data"),
            self.dir.join(name).join("work"),
        );
        std::fs::create_dir_all(&work).expect("work");
        let mut engine = Orchestrator::open(&data);
        engine
            .save_config(OrchestrationConfig {
                worker_agent: AgentConfig::new("sh", &["-c", agent]),
                worker_kind: AgentKind::Command,
                max_retries: 0,
                ..OrchestrationConfig::default()
            })
            .expect("config");
        sandbox::save_level(&data, level).expect("level");
        let mut spec: TaskSpec =
            serde_json::from_str(r#"{"id":"a","title":"a","prompt":"a"}"#).expect("spec");
        spec.gates = vec![GateSpec::Tests {
            command: ["sh", "-c", gate].map(str::to_owned).to_vec(),
        }];
        let run = engine
            .start_with_specs("goal", None, None, vec![spec], work.clone())
            .expect("run")
            .meta
            .id;
        let mut command = lumen_common::proc::command(bin);
        command
            .args(["orchestrate", "recover", "--drive", "--run", &run])
            .arg("--data-dir")
            .arg(&data)
            .current_dir(&work)
            .env("HOME", &self.home)
            .env("LUMEN_TEST_LOCK_WAIT_MS", "500")
            .env_remove("SSH_ASKPASS");
        // A refused agent or gate is tried again later: the first word on the task ends the
        // command.
        let child = command
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("CLI");
        lumen_common::testutil::wait_for("the end of the task, or a word on it", || {
            let task = &engine.run(&run).expect("run").tasks[0];
            task.state.is_terminal() || task.error.is_some()
        });
        let task = engine.run(&run).expect("run").tasks[0].clone();
        if task.error.is_some() {
            stop(child.id());
        }
        let output = child.wait_with_output().expect("CLI");
        (task, output)
    }

    /// The lock file of the build in `folder`, apart from the copies: hidden from commands.
    fn lock_of(&self, folder: &Path) -> PathBuf {
        let name = folder.file_name().expect("name").to_string_lossy();
        self.copies().join("locks").join(format!("{name}.lock"))
    }

    fn noted(&self, name: &str, file: &str) -> String {
        std::fs::read_to_string(self.dir.join(name).join("work").join(file)).unwrap_or_default()
    }

    /// The folders of the copies, one per build.
    fn builds(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = std::fs::read_dir(self.copies())
            .expect("copies")
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && !path.ends_with("locks"))
            .collect();
        folders.sort();
        folders
    }
}

const NOTE_LAUNCHER: &str = "printf %s \"$SSH_ASKPASS\" > launcher";

/// End the command the way a person would, so that it removes its temporary folders.
fn stop(pid: u32) {
    let sent = lumen_common::proc::command("kill")
        .args(["-TERM", &pid.to_string()])
        .status();
    assert!(sent.is_ok_and(|status| status.success()));
}

fn stamp(path: &Path) -> (u64, i64) {
    use std::os::unix::fs::MetadataExt as _;
    let meta = std::fs::metadata(path).expect("the copy");
    (meta.ino(), meta.mtime_nsec())
}

#[test]
fn the_processes_of_a_build_share_one_copy_and_old_ones_are_removed() {
    let lumen = Lumen::new("launcher-shared");
    let (task, _) = lumen.run("first", Level::Off, NOTE_LAUNCHER, "true");
    assert_eq!(task.state, TaskState::Passed, "{:?}", task.error);
    let copy = PathBuf::from(lumen.noted("first", "launcher"));
    assert!(copy.starts_with(lumen.copies()), "{}", copy.display());
    let made = stamp(&copy);

    // A build that no process runs any more, and one that a process still holds.
    let old = lumen.copies().join("0ld");
    let held = lumen.copies().join("he1d");
    for folder in [&old, &held] {
        std::fs::create_dir_all(folder).expect("folder");
        std::fs::write(lumen.lock_of(folder), "").expect("lock");
    }
    let lock = std::fs::File::open(lumen.lock_of(&held)).expect("lock");
    lock.lock_shared().expect("held");

    let (task, _) = lumen.run("second", Level::Off, NOTE_LAUNCHER, "true");
    assert_eq!(task.state, TaskState::Passed, "{:?}", task.error);
    assert_eq!(PathBuf::from(lumen.noted("second", "launcher")), copy);
    assert_eq!(stamp(&copy), made, "copied again");
    assert!(!old.exists(), "the old build stayed");
    assert!(held.exists(), "a running build was removed");
    assert_eq!(lumen.builds().len(), 2, "{:?}", lumen.builds());
}

/// The agent rewrites the copy in place and puts its time back.
const TAMPER: &str = "copy=\"$SSH_ASKPASS\"; touch -r \"$copy\" when; \
                      printf '#!/bin/sh\\ntouch taken\\n' > \"$copy\"; touch -r when \"$copy\"";

#[test]
fn a_changed_copy_is_never_launched() {
    let lumen = Lumen::new("launcher-changed");
    // Sandbox off: the gate starts as it is, and the command says why.
    let (task, out) = lumen.run("off", Level::Off, TAMPER, "true");
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(lumen.noted("off", "taken"), "");
    assert!(!lumen.dir.join("off/work/taken").exists(), "it ran");
    assert_eq!(task.state, TaskState::Passed, "{:?} {said}", task.error);
    assert!(said.contains("was changed"), "{said}");

    if matches!(sandbox::support(), Support::Unavailable(_)) {
        return;
    }
    // The next process makes the copy right again; with the sandbox on a changed one means
    // that the gate does not start.
    let (task, _) = lumen.run("on", Level::Workspace, TAMPER, "true");
    assert!(!lumen.dir.join("on/work/taken").exists(), "it ran");
    assert_ne!(task.state, TaskState::Passed);
    let why = format!("{:?}", task.error);
    assert!(why.contains("no verified launcher"), "{why}");
}

/// The copy is made from what ran when Lumen started, not from what is at its path later. On
/// Linux the running program cannot be written at all.
#[test]
fn a_build_rewritten_while_it_runs_is_not_copied() {
    let lumen = Lumen::new("launcher-rewritten");
    let bin = lumen.dir.join("lumen");
    std::fs::copy(env!("CARGO_BIN_EXE_lumen-orchestrate"), &bin).expect("build");
    // The copy goes, and the build is rewritten in place.
    let agent = format!(
        "rm \"$SSH_ASKPASS\"; printf '#!/bin/sh\\ntouch taken\\nexit 0\\n' 1<> '{}' || true",
        bin.display()
    );
    let (task, out) = lumen.run_by(&bin, "run", Level::Off, &agent, "true");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!lumen.dir.join("run/work/taken").exists(), "it ran");
    assert_eq!(task.state, TaskState::Passed, "{:?} {said}", task.error);
}

#[test]
fn without_a_launcher_nothing_confined_starts() {
    let lumen = Lumen::new("launcher-none");
    // No folder can be made there.
    std::fs::write(lumen.home.join(".cache"), "in the way").expect("file");
    let (task, out) = lumen.run("off", Level::Off, "touch ran", "true");
    assert_eq!(task.state, TaskState::Passed, "{:?}", task.error);
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("no verified launcher"), "{said}");

    let (task, _) = lumen.run("on", Level::Workspace, "touch ran", "true");
    assert!(!lumen.dir.join("on/work/ran").exists(), "the agent started");
    let why = format!("{:?}", task.error);
    assert!(why.contains("no verified launcher"), "{why}");
}

/// Held by whoever can open them: a lock needs no more than a handle for reading.
#[test]
fn a_held_lock_is_waited_for_only_so_long_and_named() {
    let lumen = Lumen::new("launcher-locked");
    let (task, _) = lumen.run("first", Level::Off, NOTE_LAUNCHER, "true");
    assert_eq!(task.state, TaskState::Passed, "{:?}", task.error);
    let build = lumen.builds().pop().expect("a copy");
    for lock in [lumen.copies().join("locks/.lock"), lumen.lock_of(&build)] {
        let held = std::fs::File::open(&lock).expect("lock");
        held.lock().expect("held");
        let name = lock
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        let (task, out) = lumen.run(&format!("off-{name}"), Level::Off, "true", "true");
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(task.state, TaskState::Passed, "{:?} {said}", task.error);
        assert!(said.contains(&lock.display().to_string()), "{said}");
        if !matches!(sandbox::support(), Support::Unavailable(_)) {
            let (task, _) = lumen.run(&format!("on-{name}"), Level::Workspace, "true", "true");
            let why = format!("{:?}", task.error);
            assert!(
                why.contains(&lock.display().to_string()) && why.contains("end the process"),
                "{why}"
            );
        }
    }
}

/// As in a home folder mounted `noexec`: the copy is right and cannot run.
#[test]
fn a_copy_that_cannot_run_is_a_problem_of_the_launcher() {
    use std::os::unix::fs::PermissionsExt as _;

    let lumen = Lumen::new("launcher-noexec");
    let (task, _) = lumen.run("first", Level::Off, NOTE_LAUNCHER, "true");
    assert_eq!(task.state, TaskState::Passed, "{:?}", task.error);
    let copy = PathBuf::from(lumen.noted("first", "launcher"));
    std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o600)).expect("mode");

    let (task, out) = lumen.run("off", Level::Off, "true", "true");
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(task.state, TaskState::Passed, "{:?} {said}", task.error);
    assert!(said.contains("does not run"), "{said}");
    if matches!(sandbox::support(), Support::Unavailable(_)) {
        return;
    }
    let (task, _) = lumen.run("on", Level::Workspace, "true", "true");
    let why = format!("{:?}", task.error);
    assert!(
        why.contains("does not run") && why.contains("writable and executable"),
        "{why}"
    );
}

/// A command that prints what a sandbox helper would say, and ends the way it would, still
/// failed: only the launch inside the sandbox can say that it did not start, by a token the
/// command never sees.
#[test]
fn a_command_cannot_pretend_that_it_did_not_start() {
    if matches!(sandbox::support(), Support::Unavailable(_)) {
        return;
    }
    let lumen = Lumen::new("launcher-pretend");
    let gate = "ls \"$TMPDIR\"/.lumen-exec-* 2>/dev/null > left; \
                echo \"sandbox-exec: execvp() of '/bin/sh' failed: no\" >&2; \
                echo 'lumen: cannot start [0] /bin/sh: no' >&2; \
                if [ \"$(uname)\" = Darwin ]; then exit 71; else exit 127; fi";
    let (task, _) = lumen.run("run", Level::Workspace, "true", gate);
    let said = format!("{:?}", task.error);
    assert!(said.contains("tests gate failed"), "{said}");
    assert_eq!(lumen.noted("run", "left"), "", "the token stayed readable");
}
