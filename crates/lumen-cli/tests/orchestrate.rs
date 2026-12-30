//! Hermetic CLI tests: fake agent CLIs on PATH talk to the store through the real
//! `lumen-orchestrate` binary (inbox, send, done), and the CLI drives runs, gates and recovery.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]
#![cfg(unix)]

use std::path::Path;
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use lumen_common::testutil::TestDir;

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_lumen-orchestrate")
}

fn ok_json(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "CLI failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "invalid JSON ({err}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    });
    // `--json` wraps a result in the reference envelope: `{"id","ok","result","_meta"}`.
    match value {
        Value::Object(mut envelope) if envelope.get("ok") == Some(&Value::Bool(true)) => {
            envelope.remove("result").unwrap_or(Value::Null)
        }
        other => other,
    }
}

/// Run one CLI invocation while answering its IPC calls from a headless app state.
fn run_live(
    state: &mut lumen_state::State,
    server: &lumen_platform::ipc::Server,
    data: &Path,
    args: &[&str],
) -> Output {
    let mut command = lumen_common::proc::command(cli_bin());
    command
        .arg("orchestrate")
        .args(args)
        .arg("--data-dir")
        .arg(data);
    // The CLI sends its folder to the app, which makes task worktrees there. Never run it inside
    // this repository.
    command.current_dir(data);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn CLI");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        for call in server.poll(8) {
            let reply = state.ipc_dispatch(&call.method.clone(), &call.params);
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

/// A provider host whose every turn fails at once: no agent program is involved.
struct NoReviewer;

impl lumen_orchestration::ProviderHost for NoReviewer {
    fn run(
        &self,
        _task: &lumen_orchestration::ProviderTask,
    ) -> lumen_orchestration::agent::AgentOutput {
        lumen_orchestration::agent::AgentOutput {
            code: Some(1),
            stdout: String::new(),
            stderr: "scripted: no reviewer".to_owned(),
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

fn wait_until_no_agent_works(state: &mut lumen_state::State, data: &Path, run_id: &str) {
    let store = lumen_orchestration::Store::new(data);
    let deadline = Instant::now() + Duration::from_secs(20);
    while store
        .load_run(run_id)
        .expect("run")
        .tasks
        .iter()
        .flat_map(|task| &task.dispatches)
        .any(|dispatch| dispatch.status == lumen_orchestration::model::DispatchStatus::Running)
    {
        assert!(Instant::now() < deadline, "the reviewer went on");
        state.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn orchestrate_verbs_drive_the_running_app_over_ipc() {
    let dir = TestDir::with_prefix("lumen-cli", "orch-live");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).expect("data");
    // Installed before the app installs its own: the reviewer the app starts is scripted.
    lumen_orchestration::set_provider_host(std::sync::Arc::new(NoReviewer));
    let server = lumen_platform::ipc::Server::start(&data, "9.9.9").expect("ipc server");
    let mut state = lumen_state::State::headless_with_data_dir(data.clone());
    let plan = dir.join("plan.json");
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
    // The person decides once the reviewer has given up.
    wait_until_no_agent_works(&mut state, &data, &run_id);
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
fn acceptance_criteria_come_from_a_file_and_an_agent_of_the_run_cannot_approve_them() {
    let dir = TestDir::with_prefix("lumen-cli", "orch-acceptance");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).expect("data");
    let plan = dir.join("plan.json");
    std::fs::write(&plan, r#"{"tasks":[{"id":"t1","prompt":"p1"}]}"#).expect("plan");
    let criteria = dir.join("criteria.json");
    std::fs::write(
        &criteria,
        r#"{"goal":"g","criteria":[{"text":"ends well","check":["sh","-c","exit 0"]},{"text":"reads well"}]}"#,
    )
    .expect("criteria");
    let run = |args: &[&str], role: &str| {
        let mut command = lumen_common::proc::command(cli_bin());
        command
            .arg("orchestrate")
            .args(args)
            .arg("--data-dir")
            .arg(&data)
            .current_dir(&data)
            .env_remove("LUMEN_ORCHESTRATION_ROLE");
        if !role.is_empty() {
            command.env("LUMEN_ORCHESTRATION_ROLE", role);
        }
        command.output().expect("CLI")
    };
    let plan = plan.to_str().expect("path");
    let started = ok_json(&run(&["start", "--plan", plan, "--json"], ""));
    let id = started["meta"]["id"].as_str().expect("run id").to_owned();
    let added = ok_json(&run(
        &[
            "add-task",
            "--run",
            &id,
            "--id",
            "t2",
            "--acceptance",
            criteria.to_str().expect("path"),
            "--json",
        ],
        "",
    ));
    assert_eq!(added["gates"][0]["kind"], "spec");

    let done = run(
        &["done", "--run", &id, "--task", "t2", "--status", "ok"],
        "",
    );
    assert!(done.status.success(), "{done:?}");
    let shown = run(&["status", "--run", &id], "");
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains("1. passed (check): ends well"), "{text}");
    assert!(text.contains("2. not judged: reads well"), "{text}");
    assert!(text.contains("waiting for approval"), "{text}");

    let approve = ["gate", "--run", &id, "--task", "t2", "--approve", "--json"];
    for role in ["worker", "reviewer"] {
        let refused = run(&approve, role);
        assert!(!refused.status.success(), "{role} approved: {refused:?}");
    }
    // Without a terminal the command is the coordinator, and this gate is a person's.
    let refused = run(&approve, "");
    assert!(!refused.status.success(), "approved without a terminal");
    approve_at_a_terminal(&data, &approve);
    let shown = ok_json(&run(&["status", "--run", &id, "--json"], ""));
    assert_eq!(shown["tasks"][1]["state"], "passed");
}

/// Run an approval on a pseudo-terminal and type the code it asks for.
fn approve_at_a_terminal(data: &Path, args: &[&str]) {
    use std::io::{Read as _, Write as _};

    let pair = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize::default())
        .expect("pty");
    #[expect(
        clippy::disallowed_methods,
        reason = "the login variables are laid over the builder below"
    )]
    let mut command = portable_pty::CommandBuilder::new(cli_bin());
    for (name, value) in lumen_common::proc::login_env::overlay_vars() {
        command.env(name, value);
    }
    command.arg("orchestrate");
    command.args(args);
    command.arg("--data-dir");
    command.arg(data);
    command.cwd(data);
    for name in lumen_common::proc::ORCHESTRATION_VARS {
        command.env_remove(name);
    }
    let mut child = pair.slave.spawn_command(command).expect("spawn");
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let mut writer = pair.master.take_writer().expect("writer");
    let mut shown = String::new();
    let mut chunk = [0_u8; 256];
    let code = loop {
        let read = reader.read(&mut chunk).expect("read");
        assert!(read > 0, "no question: {shown}");
        shown.push_str(&String::from_utf8_lossy(&chunk[..read]));
        if let Some((_, rest)) = shown.split_once("Type ")
            && let Some((code, _)) = rest.split_once(" to confirm: ")
        {
            break code.to_owned();
        }
    };
    writeln!(writer, "{code}").expect("type");
    let drain = std::thread::spawn(move || {
        let mut rest = String::new();
        let _ = reader.read_to_string(&mut rest);
    });
    assert!(child.wait().expect("wait").success());
    drop(writer);
    drop(pair.master);
    let _ = drain.join();
}

#[test]
fn an_agent_of_a_run_reaches_its_drivers_store_without_a_flag() {
    let dir = TestDir::with_prefix("lumen-cli", "orch-data-dir");
    let data = dir.join("data");
    let home = dir.join("home");
    std::fs::create_dir_all(&data).expect("data");
    std::fs::create_dir_all(&home).expect("home");
    let plan = dir.join("plan.json");
    std::fs::write(&plan, r#"{"tasks":[{"id":"t1","prompt":"p1"}]}"#).expect("plan");
    let run = |args: &[&str]| {
        lumen_common::proc::command(cli_bin())
            .arg("orchestrate")
            .args(args)
            .current_dir(&data)
            .env("HOME", &home)
            .env_remove("LUMEN_HOME")
            .env_remove("LUMEN_ORCHESTRATION_ROLE")
            .env_remove("LUMEN_ORCHESTRATION_DEPTH")
            .env("LUMEN_ORCHESTRATION_DATA_DIR", &data)
            .output()
            .expect("CLI")
    };
    let plan = plan.to_str().expect("path");
    let started = ok_json(&run(&["start", "--plan", plan, "--json"]));
    let id = started["meta"]["id"].as_str().expect("run id");
    assert_eq!(
        started["meta"]["depth"], 0,
        "a run a person starts is not nested"
    );
    assert!(data.join("orchestration/runs").join(id).is_dir());
    let shown = ok_json(&run(&["status", "--run", id, "--json"]));
    assert_eq!(shown["meta"]["id"], id);
}

#[test]
fn a_forged_sender_and_a_dropped_key_are_refused_on_the_command_line_and_the_app() {
    let dir = TestDir::with_prefix("lumen-cli", "orch-forged");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).expect("data");
    let plan = dir.join("plan.json");
    std::fs::write(&plan, r#"{"tasks":[{"id":"t1","prompt":"p1"}]}"#).expect("plan");
    let run = |args: &[&str], envs: &[(&str, &str)]| {
        let mut command = lumen_common::proc::command(cli_bin());
        command
            .arg("orchestrate")
            .args(args)
            .arg("--data-dir")
            .arg(&data);
        command.current_dir(&data);
        for name in lumen_common::proc::ORCHESTRATION_VARS {
            command.env_remove(name);
        }
        command.envs(envs.iter().copied()).output().expect("CLI")
    };
    let plan = plan.to_str().expect("path");
    let started = ok_json(&run(&["start", "--plan", plan, "--json"], &[]));
    let id = started["meta"]["id"].as_str().expect("run id");
    let send = |from: &str, envs: &[(&str, &str)]| {
        run(
            &[
                "send",
                "--run",
                id,
                "--from",
                from,
                "--to",
                "t1",
                "--subject",
                "s",
                "--body",
                "x",
            ],
            envs,
        )
        .status
        .success()
    };
    assert!(send("coordinator", &[]));
    assert!(!send("t1", &[]), "a sender without the task's key");
    let forged = [("LUMEN_ORCHESTRATION_DISPATCH_PROOF", "made-up")];
    assert!(!send("coordinator", &forged), "an unknown key");
    let dropped = [("LUMEN_ORCHESTRATION_ROLE", "worker")];
    assert!(
        !send("coordinator", &dropped),
        "an agent that dropped its key"
    );
    let configure = run(&["config", "--coordinator-approvals", "on"], &[]);
    assert!(
        !configure.status.success(),
        "approvals granted without a terminal"
    );

    let mut state = lumen_state::State::headless_with_data_dir(data.clone());
    let params = |from: &str, proof: Option<&str>| {
        serde_json::json!({
            "run": id, "from": from, "to": "t1", "subject": "s", "body": "x", "proof": proof,
        })
    };
    assert!(
        state
            .ipc_dispatch("orchestration.send", &params("t1", None))
            .is_err()
    );
    assert!(
        state
            .ipc_dispatch(
                "orchestration.send",
                &params("coordinator", Some("made-up"))
            )
            .is_err()
    );
}

#[test]
fn keys_replies_prompts_and_a_budget_addition_work_from_the_command_line() {
    let dir = TestDir::with_prefix("lumen-cli", "orch-options");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).expect("data");
    let plan = dir.join("plan.json");
    std::fs::write(&plan, r#"{"tasks":[{"id":"t1","prompt":"p1"}]}"#).expect("plan");
    let run = |args: &[&str]| {
        let mut command = lumen_common::proc::command(cli_bin());
        command
            .arg("orchestrate")
            .args(args)
            .arg("--data-dir")
            .arg(&data);
        command.current_dir(&data);
        for name in lumen_common::proc::ORCHESTRATION_VARS {
            command.env_remove(name);
        }
        command.output().expect("CLI")
    };
    let plan = plan.to_str().expect("path");
    let started = ok_json(&run(&["start", "--plan", plan, "--json"]));
    let id = started["meta"]["id"].as_str().expect("run id");

    let send = |extra: &[&str]| {
        let mut args = vec!["send", "--run", id, "--to", "t1", "--body", "b", "--json"];
        args.extend_from_slice(extra);
        ok_json(&run(&args))
    };
    let first = send(&["--subject", "one", "--key", "k1"]);
    let again = send(&["--subject", "other", "--key", "k1"]);
    assert_eq!(first["id"], again["id"], "the key sends once");
    let asked = first["id"].as_str().expect("id");
    let reply = send(&["--subject", "re", "--reply-to", asked]);
    assert_eq!(reply["reply_to"], asked);
    let unknown = run(&["send", "--run", id, "--to", "t1", "--reply-to", "m99"]);
    assert!(!unknown.status.success());

    let set = ok_json(&run(&[
        "config",
        "--coordinator-prompt",
        "plan well",
        "--json",
    ]));
    assert_eq!(set["coordinator_prompt"], "plan well");
    let told =
        |out: Output| String::from_utf8_lossy(&out.stdout).contains("note: your coordinator");
    assert!(told(run(&["status", "--run", id])), "said once");
    assert!(!told(run(&["status", "--run", id])), "and only once");
    let set = ok_json(&run(&[
        "config",
        "--worker-prompt",
        "work well",
        "--reviewer-prompt",
        "review well",
        "--json",
    ]));
    assert_eq!(set["worker_prompt"], "work well");
    assert_eq!(set["reviewer_prompt"], "review well");

    let add = ["budget", "--run", id, "--add", "2.50"];
    assert!(!run(&add).status.success(), "money without a person");
    approve_at_a_terminal(&data, &add);
    let added = lumen_orchestration::Store::new(&data)
        .added_budget(id)
        .expect("budget");
    assert_eq!(added, 2_500_000);
}
