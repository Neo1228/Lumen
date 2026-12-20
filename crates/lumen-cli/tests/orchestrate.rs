//! Hermetic CLI tests: fake agent CLIs on PATH talk to the store through the real
//! `lumen-orchestrate` binary (inbox, send, done), and the CLI drives runs, gates and recovery.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]
#![cfg(unix)]

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "lumen-cli-orch-{tag}-{}-{counter}",
            std::process::id()
        ));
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

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_lumen-orchestrate")
}

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
    let mut perms = std::fs::metadata(&path).expect("meta").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&path, perms).expect("chmod");
    path
}

fn run_cli(
    data: &Path,
    bin_dir: Option<&Path>,
    cwd: Option<&Path>,
    extra_env: &[(&str, OsString)],
    args: &[&str],
) -> Output {
    let mut command = Command::new(cli_bin());
    command.arg("orchestrate");
    command.args(args);
    command.arg("--data-dir").arg(data);
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    if let Some(bin_dir) = bin_dir {
        let mut path = OsString::from(bin_dir);
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        command.env("PATH", path);
    }
    for (key, value) in extra_env {
        command.env(key, value);
    }
    command.output().expect("run CLI")
}

fn ok_json(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "CLI failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "invalid JSON ({err}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_owned()).collect()
}

#[test]
fn fake_agents_read_inbox_and_post_results_through_cli() {
    let dir = TempDir::new("run");
    let bin = dir.0.join("bin");
    let data = dir.0.join("data");
    let work = dir.0.join("work");
    for path in [&bin, &data, &work] {
        std::fs::create_dir_all(path).expect("dir");
    }
    let plan = dir.0.join("plan.json");
    std::fs::write(
        &plan,
        r#"{"tasks":[{"id":"t1","title":"first","prompt":"do first"},{"id":"t2","title":"second","prompt":"do second","deps":["t1"]}]}"#,
    )
    .expect("plan");
    let coord_log = dir.0.join("coord.log");
    let agent_log = dir.0.join("agent.log");
    script(
        &bin,
        "fake-coord",
        &format!(
            "echo \"$LUMEN_ORCHESTRATION_ROLE $LUMEN_ORCHESTRATION_RUN_ID\" >> \"{}\"\ncat \"$FAKE_PLAN_FILE\"",
            coord_log.display()
        ),
    );
    script(
        &bin,
        "fake-worker",
        &format!(
            r#"CLI="{cli}"
if [ "$LUMEN_ORCHESTRATION_TASK_ID" = "t1" ]; then
  "$CLI" orchestrate send --run "$LUMEN_ORCHESTRATION_RUN_ID" --from t1 --to t2 --subject "handoff from t1" --body "use the result" --data-dir "$LUMEN_ORCHESTRATION_DATA_DIR" >> "{log}" 2>&1
fi
echo "INBOX $LUMEN_ORCHESTRATION_TASK_ID:" >> "{log}"
"$CLI" orchestrate inbox --run "$LUMEN_ORCHESTRATION_RUN_ID" --agent "$LUMEN_ORCHESTRATION_TASK_ID" --data-dir "$LUMEN_ORCHESTRATION_DATA_DIR" >> "{log}" 2>&1
"$CLI" orchestrate done --run "$LUMEN_ORCHESTRATION_RUN_ID" --task "$LUMEN_ORCHESTRATION_TASK_ID" --status ok --summary "posted by fake $LUMEN_ORCHESTRATION_TASK_ID" --data-dir "$LUMEN_ORCHESTRATION_DATA_DIR" >> "{log}" 2>&1
"#,
            cli = cli_bin(),
            log = agent_log.display()
        ),
    );
    let plan_env = OsString::from(plan);
    let env = [("FAKE_PLAN_FILE", plan_env)];
    let config_out = run_cli(
        &data,
        None,
        None,
        &env,
        &[
            "config",
            "--coordinator-agent",
            "fake-coord",
            "--worker-agent",
            "fake-worker",
            "--concurrency",
            "2",
            "--json",
        ],
    );
    let config = ok_json(&config_out);
    assert_eq!(config["coordinator_agent"]["program"], "fake-coord");
    assert_eq!(config["worker_agent"]["program"], "fake-worker");
    assert_eq!(config["worker_agent"]["args"], serde_json::json!([]));
    let run_out = run_cli(
        &data,
        Some(&bin),
        Some(&work),
        &env,
        &[
            "run",
            "--goal",
            "ship the release",
            "--timeout",
            "20",
            "--poll-ms",
            "20",
            "--json",
        ],
    );
    let run = ok_json(&run_out);
    assert_eq!(run["state"], "completed");
    assert_eq!(run["tasks"][0]["state"], "passed");
    assert_eq!(run["tasks"][1]["state"], "passed");
    assert_eq!(run["tasks"][0]["summary"], "posted by fake t1");
    assert_eq!(run["tasks"][1]["summary"], "posted by fake t2");
    let coord = std::fs::read_to_string(&coord_log).expect("coord log");
    assert!(coord.contains("coordinator"), "{coord}");
    let log = std::fs::read_to_string(&agent_log).expect("agent log");
    assert!(log.contains("INBOX t1:"), "{log}");
    assert!(log.contains("INBOX t2:"), "{log}");
    assert!(
        log.contains("handoff from t1"),
        "worker messages were not delivered:\n{log}"
    );
    let list = ok_json(&run_cli(&data, None, None, &[], &["list", "--json"]));
    assert!(list.as_array().is_some_and(|runs| runs.len() == 1));
    let status = ok_json(&run_cli(&data, None, None, &[], &["status", "--json"]));
    assert_eq!(status["state"], "completed");
}

#[test]
fn cli_gates_mailbox_add_task_and_recovery() {
    let dir = TempDir::new("ops");
    let data = dir.0.join("data");
    std::fs::create_dir_all(&data).expect("data");
    let plan = dir.0.join("plan.json");
    std::fs::write(
        &plan,
        r#"{"tasks":[{"id":"t1","title":"review me","prompt":"p1","gate":"review"},{"id":"t2","title":"after","prompt":"p2","deps":["t1"]}]}"#,
    )
    .expect("plan");
    let started = ok_json(&run_cli(
        &data,
        None,
        Some(&dir.0),
        &[],
        &[
            "start",
            "--goal",
            "gated",
            "--plan",
            plan.to_str().expect("path"),
            "--json",
        ],
    ));
    let run_id = started["meta"]["id"].as_str().expect("run id").to_owned();
    assert_eq!(started["tasks"][0]["state"], "ready");
    assert_eq!(started["tasks"][1]["state"], "pending");
    let task = ok_json(&run_cli(
        &data,
        None,
        None,
        &[],
        &[
            "add-task", "--run", &run_id, "--id", "t3", "--title", "extra", "--prompt", "p3",
            "--deps", "t1", "--json",
        ],
    ));
    assert_eq!(task["state"], "pending");
    let bad = run_cli(
        &data,
        None,
        None,
        &[],
        &[
            "add-task", "--run", &run_id, "--id", "t4", "--deps", "missing",
        ],
    );
    assert!(!bad.status.success());

    // Mail send/inbox/read state.
    let sent = ok_json(&run_cli(
        &data,
        None,
        None,
        &[],
        &[
            "send",
            "--run",
            &run_id,
            "--from",
            "coordinator",
            "--to",
            "t1",
            "--subject",
            "check",
            "--body",
            "please look",
            "--kind",
            "status",
            "--json",
        ],
    ));
    assert_eq!(sent["id"], "m1");
    let inbox = ok_json(&run_cli(
        &data,
        None,
        None,
        &[],
        &["inbox", "--run", &run_id, "--agent", "t1", "--json"],
    ));
    assert_eq!(inbox.as_array().map(Vec::len), Some(1));
    let inbox_again = ok_json(&run_cli(
        &data,
        None,
        None,
        &[],
        &["inbox", "--run", &run_id, "--agent", "t1", "--json"],
    ));
    assert_eq!(inbox_again.as_array().map(Vec::len), Some(0));
    let peek = ok_json(&run_cli(
        &data,
        None,
        None,
        &[],
        &[
            "inbox", "--run", &run_id, "--agent", "t1", "--peek", "--json",
        ],
    ));
    assert_eq!(peek.as_array().map(Vec::len), Some(1));

    // Completing a reviewed task enters Review until approved.
    let review = ok_json(&run_cli(
        &data,
        None,
        None,
        &[],
        &[
            "done",
            "--run",
            &run_id,
            "--task",
            "t1",
            "--status",
            "ok",
            "--summary",
            "ready for review",
            "--json",
        ],
    ));
    assert_eq!(review["tasks"][0]["state"], "review");
    let approved = ok_json(&run_cli(
        &data,
        None,
        None,
        &[],
        &[
            "gate",
            "--run",
            &run_id,
            "--task",
            "t1",
            "--approve",
            "--note",
            "lgtm",
            "--json",
        ],
    ));
    assert_eq!(approved["tasks"][0]["state"], "passed");
    assert_eq!(approved["tasks"][1]["state"], "ready");
    assert_eq!(approved["tasks"][2]["state"], "ready");
    ok_json(&run_cli(
        &data,
        None,
        None,
        &[],
        &[
            "done", "--run", &run_id, "--task", "t2", "--status", "ok", "--json",
        ],
    ));
    let finished = ok_json(&run_cli(
        &data,
        None,
        None,
        &[],
        &[
            "done", "--run", &run_id, "--task", "t3", "--status", "ok", "--json",
        ],
    ));
    assert_eq!(finished["state"], "completed");

    // Crash simulation: mark a fresh run's task Running in the store, then recover through CLI.
    let plan2 = dir.0.join("plan2.json");
    std::fs::write(
        &plan2,
        r#"{"tasks":[{"id":"solo","title":"slow","prompt":"p"}]}"#,
    )
    .expect("plan2");
    let crashed = ok_json(&run_cli(
        &data,
        None,
        Some(&dir.0),
        &[],
        &[
            "start",
            "--goal",
            "recover",
            "--plan",
            plan2.to_str().expect("path"),
            "--json",
        ],
    ));
    let crashed_id = crashed["meta"]["id"].as_str().expect("id").to_owned();
    let store = lumen_orchestration::Store::new(&data);
    store
        .with_lock(|store| {
            let mut run = store.load_run(&crashed_id)?;
            lumen_orchestration::graph::start_dispatch(
                &mut run,
                "solo",
                lumen_orchestration::DispatchKind::Worker,
                "/tmp/w",
                "br",
                "fake",
                "d-crashed",
                5,
            );
            let task = run.task("solo").cloned().ok_or("task missing")?;
            store.append_event(
                &crashed_id,
                &lumen_orchestration::Event::TaskUpdated { task },
            )?;
            Ok(())
        })
        .expect("simulate crash");
    let recovered = ok_json(&run_cli(
        &data,
        None,
        None,
        &[],
        &["recover", "--run", &crashed_id, "--json"],
    ));
    assert_eq!(recovered["requeued"], serde_json::json!(["solo"]));
    let status = ok_json(&run_cli(
        &data,
        None,
        None,
        &[],
        &["status", "--run", &crashed_id, "--json"],
    ));
    assert_eq!(status["tasks"][0]["state"], "ready");
    // The CLI binary help path and unknown verbs are usage errors.
    let bad = run_cli(&data, None, None, &[], &["bogus"]);
    assert_eq!(bad.status.code(), Some(2));
    let _ = strings(&[]);
}

/// Run one CLI invocation while answering its IPC calls from a headless app state.
fn run_live(
    state: &mut lumen_state::State,
    server: &lumen_platform::ipc::Server,
    data: &Path,
    args: &[&str],
) -> Output {
    let mut command = Command::new(cli_bin());
    command
        .arg("orchestrate")
        .args(args)
        .arg("--data-dir")
        .arg(data);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn CLI");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        for call in server.poll(8) {
            let reply = state.ipc_dispatch(&call.method.clone(), &call.params.clone());
            call.reply(reply);
        }
        if child.try_wait().expect("wait CLI").is_some() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "CLI timed out waiting for the app"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    child.wait_with_output().expect("CLI output")
}

#[test]
fn orchestrate_verbs_drive_the_running_app_over_ipc() {
    let dir = TempDir::new("live");
    let data = dir.0.join("data");
    std::fs::create_dir_all(&data).expect("data");
    let server = lumen_platform::ipc::Server::start(&data, "9.9.9").expect("ipc server");
    let mut state = lumen_state::State::headless_with_data_dir(data.clone());
    let plan = dir.0.join("plan.json");
    std::fs::write(
        &plan,
        r#"{"tasks":[{"id":"t1","title":"one","prompt":"p1","gate":"review"},{"id":"t2","title":"two","prompt":"p2","deps":["t1"]}]}"#,
    )
    .expect("plan");
    let started = ok_json(&run_live(
        &mut state,
        &server,
        &data,
        &[
            "start",
            "--goal",
            "live run",
            "--plan",
            plan.to_str().expect("path"),
            "--json",
        ],
    ));
    let run_id = started["meta"]["id"].as_str().expect("run id").to_owned();
    assert_eq!(started["state"], "running");
    assert_eq!(started["tasks"][0]["state"], "ready");
    assert!(state.orchestration_view_run().is_some());

    let status = ok_json(&run_live(
        &mut state,
        &server,
        &data,
        &["status", "--run", &run_id, "--json"],
    ));
    assert_eq!(status["meta"]["id"], run_id);

    let sent = ok_json(&run_live(
        &mut state,
        &server,
        &data,
        &[
            "send",
            "--run",
            &run_id,
            "--from",
            "coordinator",
            "--to",
            "t1",
            "--subject",
            "check",
            "--body",
            "look",
            "--json",
        ],
    ));
    assert_eq!(sent["id"], "m1");
    let inbox = ok_json(&run_live(
        &mut state,
        &server,
        &data,
        &["inbox", "--run", &run_id, "--agent", "t1", "--json"],
    ));
    assert_eq!(inbox.as_array().map(Vec::len), Some(1));

    let review = ok_json(&run_live(
        &mut state,
        &server,
        &data,
        &[
            "done",
            "--run",
            &run_id,
            "--task",
            "t1",
            "--status",
            "ok",
            "--summary",
            "ready for review",
            "--json",
        ],
    ));
    assert_eq!(review["tasks"][0]["state"], "review");
    let approved = ok_json(&run_live(
        &mut state,
        &server,
        &data,
        &[
            "gate",
            "--run",
            &run_id,
            "--task",
            "t1",
            "--approve",
            "--note",
            "lgtm",
            "--json",
        ],
    ));
    assert_eq!(approved["tasks"][0]["state"], "passed");
    assert_eq!(approved["tasks"][1]["state"], "ready");

    let added = ok_json(&run_live(
        &mut state,
        &server,
        &data,
        &[
            "add-task", "--run", &run_id, "--id", "t3", "--title", "three", "--prompt", "p3",
            "--deps", "t1", "--json",
        ],
    ));
    assert_eq!(added["id"], "t3");
    let list = ok_json(&run_live(&mut state, &server, &data, &["list", "--json"]));
    assert_eq!(list.as_array().map(Vec::len), Some(1));

    let config = ok_json(&run_live(
        &mut state,
        &server,
        &data,
        &["config", "--concurrency", "4", "--json"],
    ));
    assert_eq!(config["max_concurrent"], 4);
    assert_eq!(state.orchestration_config().max_concurrent, 4);

    let cancelled = ok_json(&run_live(
        &mut state,
        &server,
        &data,
        &["cancel", "--run", &run_id, "--json"],
    ));
    assert_eq!(cancelled["state"], "cancelled");
    assert_eq!(
        state.orchestration_view_run().map(|run| run.state),
        Some(lumen_orchestration::RunState::Cancelled)
    );
}

#[test]
fn worker_permission_request_waits_for_the_first_answer() {
    let dir = TempDir::new("perm");
    let data = dir.0.join("data");
    std::fs::create_dir_all(&data).expect("data");
    let plan = dir.0.join("plan.json");
    std::fs::write(
        &plan,
        r#"{"tasks":[{"id":"t1","title":"one","prompt":"p1"}]}"#,
    )
    .expect("plan");
    let started = ok_json(&run_cli(
        &data,
        None,
        Some(&dir.0),
        &[],
        &[
            "start",
            "--goal",
            "perm",
            "--plan",
            plan.to_str().expect("path"),
            "--json",
        ],
    ));
    let run_id = started["meta"]["id"].as_str().expect("run id").to_owned();

    // The worker asks and waits (env supplies run and task like a real worker); the coordinator
    // is refused until the setting is on, then the first answer counts.
    let mut waiter = Command::new(cli_bin());
    waiter
        .args([
            "orchestrate",
            "permission",
            "request",
            "--action",
            "rm -rf build",
            "--reason",
            "clean",
            "--wait",
            "20",
            "--json",
        ])
        .arg("--data-dir")
        .arg(&data)
        .env("LUMEN_ORCHESTRATION_RUN_ID", &run_id)
        .env("LUMEN_ORCHESTRATION_TASK_ID", "t1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = waiter.spawn().expect("spawn worker");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let listed = run_cli(
            &data,
            None,
            None,
            &[],
            &["permission", "list", "--run", &run_id, "--json"],
        );
        if String::from_utf8_lossy(&listed.stdout).contains("\"p1\"") {
            break;
        }
        assert!(Instant::now() < deadline, "request never appeared");
        std::thread::sleep(Duration::from_millis(50));
    }
    let refused = run_cli(
        &data,
        None,
        None,
        &[],
        &[
            "permission",
            "allow",
            "--run",
            &run_id,
            "--id",
            "p1",
            "--reason",
            "ok",
        ],
    );
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("approvals are off"));
    let config = run_cli(
        &data,
        None,
        None,
        &[],
        &["config", "--coordinator-approvals", "on"],
    );
    assert!(config.status.success(), "{config:?}");
    let allowed = run_cli(
        &data,
        None,
        None,
        &[],
        &[
            "permission",
            "allow",
            "--run",
            &run_id,
            "--id",
            "p1",
            "--reason",
            "read only",
        ],
    );
    assert!(allowed.status.success(), "{allowed:?}");
    let late = run_cli(
        &data,
        None,
        None,
        &[],
        &[
            "permission",
            "deny",
            "--run",
            &run_id,
            "--id",
            "p1",
            "--user",
        ],
    );
    assert!(!late.status.success());
    assert!(String::from_utf8_lossy(&late.stderr).contains("already allowed by coordinator"));
    let finished = child.wait_with_output().expect("worker exit");
    assert_eq!(finished.status.code(), Some(0), "{finished:?}");
}
