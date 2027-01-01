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
    // `--json` wraps a result in the envelope: `{"id","ok","result","_meta"}`.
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

/// Settings whose agents are a program that does not exist: the app starts no agent, so no
/// process of this test ever counts as one.
fn no_agents(data: &Path) {
    let missing = lumen_orchestration::AgentConfig {
        program: data.join("no-agent").to_string_lossy().into_owned(),
        args: Vec::new(),
    };
    lumen_orchestration::Orchestrator::open(data)
        .save_config(lumen_orchestration::OrchestrationConfig {
            worker_kind: lumen_orchestration::model::AgentKind::Command,
            reviewer_kind: lumen_orchestration::model::AgentKind::Command,
            coordinator_agent: missing.clone(),
            worker_agent: missing.clone(),
            reviewer_agent: missing,
            // Above what the test sets later: lowering a limit needs nobody.
            max_concurrent: 5,
            ..lumen_orchestration::OrchestrationConfig::default()
        })
        .expect("config");
}

#[test]
fn orchestrate_verbs_drive_the_running_app_over_ipc() {
    let dir = TestDir::with_prefix("lumen-cli", "orch-live");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).expect("data");
    no_agents(&data);
    let server = lumen_platform::ipc::Server::start(&data, "9.9.9").expect("ipc server");
    let mut state =
        lumen_state::State::headless_with_data_dir(data.clone(), lumen_state::HeadlessRun::STORED);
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

/// `program` for a pseudo-terminal, as a person's terminal starts it.
fn at_a_terminal(program: &str) -> portable_pty::CommandBuilder {
    #[expect(
        clippy::disallowed_methods,
        reason = "the login variables are laid over the builder below"
    )]
    let mut command = portable_pty::CommandBuilder::new(program);
    for (name, value) in lumen_common::proc::login_env::overlay_vars() {
        command.env(name, value);
    }
    for name in lumen_common::proc::ORCHESTRATION_VARS {
        command.env_remove(name);
    }
    command
}

/// Run an approval on a pseudo-terminal and type the code it asks for.
fn approve_at_a_terminal(data: &Path, args: &[&str]) {
    use std::io::{Read as _, Write as _};

    let pair = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize::default())
        .expect("pty");
    let mut command = at_a_terminal(cli_bin());
    command.arg("orchestrate");
    command.args(args);
    command.arg("--data-dir");
    command.arg(data);
    command.cwd(data);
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

    let mut state =
        lumen_state::State::headless_with_data_dir(data.clone(), lumen_state::HeadlessRun::STORED);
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

#[test]
fn a_planners_command_is_listed_and_waits_for_the_flag_without_a_terminal() {
    let dir = TestDir::with_prefix("lumen-cli", "orch-plan-commands");
    let (data, repo) = (dir.join("data"), dir.join("repo"));
    std::fs::create_dir_all(&data).expect("data");
    std::fs::create_dir_all(&repo).expect("repo");
    std::fs::write(repo.join("a.txt"), "a").expect("file");
    lumen_common::testutil::init_repo(&repo);
    lumen_common::testutil::git(&repo, &["add", "-A"]);
    lumen_common::testutil::git(&repo, &["commit", "-q", "-m", "init"]);
    let plan = r#"{"tasks":[{"id":"t1","prompt":"p","gate":"tests","test_command":"sh -c true"}]}"#;
    let agent = |program: &str, args: &[&str]| lumen_orchestration::AgentConfig {
        program: program.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
    };
    lumen_orchestration::Orchestrator::open(&data)
        .save_config(lumen_orchestration::OrchestrationConfig {
            coordinator_agent: agent("sh", &["-c", &format!("echo '{plan}'")]),
            worker_agent: agent("true", &[]),
            worker_kind: lumen_orchestration::model::AgentKind::Command,
            ..lumen_orchestration::OrchestrationConfig::default()
        })
        .expect("config");
    let run = |args: &[&str]| {
        lumen_common::proc::command(cli_bin())
            .arg("orchestrate")
            .args(args)
            .arg("--data-dir")
            .arg(&data)
            .current_dir(&repo)
            .env_remove("LUMEN_ORCHESTRATION_ROLE")
            .stdin(Stdio::null())
            .output()
            .expect("CLI")
    };
    let held = run(&["run", "--goal", "g", "--json"]);
    assert_eq!(held.status.code(), Some(2), "{held:?}");
    let said = String::from_utf8_lossy(&held.stderr);
    assert!(said.contains("sh -c true"), "{said}");
    assert!(said.contains("--allow-plan-commands"), "{said}");
    let allowed = run(&["run", "--goal", "g", "--allow-plan-commands", "--json"]);
    let done = ok_json(&allowed);
    assert_eq!(done["state"], "completed", "{done}");
}

/// A run of one task `a` in `work`, which the shell script `agent` works on and `gate`, if
/// any, tests. No attempt may fail: there is no second one.
fn one_task_run(
    data: &Path,
    work: &Path,
    agent: &str,
    gate: Option<&str>,
) -> (lumen_orchestration::Orchestrator, String) {
    std::fs::create_dir_all(work).expect("work");
    let mut engine = lumen_orchestration::Orchestrator::open(data);
    engine
        .save_config(lumen_orchestration::OrchestrationConfig {
            worker_agent: lumen_orchestration::AgentConfig::new("sh", &["-c", agent]),
            worker_kind: lumen_orchestration::model::AgentKind::Command,
            max_retries: 0,
            ..lumen_orchestration::OrchestrationConfig::default()
        })
        .expect("config");
    let mut spec: lumen_orchestration::TaskSpec =
        serde_json::from_str(r#"{"id":"a","title":"a","prompt":"a"}"#).expect("spec");
    spec.gates = gate
        .map(|script| lumen_orchestration::model::GateSpec::Tests {
            command: ["sh", "-c", script].map(str::to_owned).to_vec(),
        })
        .into_iter()
        .collect();
    let run = engine
        .start_with_specs("goal", None, None, vec![spec], work.to_path_buf())
        .expect("run")
        .meta
        .id;
    (engine, run)
}

/// The process ids a stand-in wrote to `pids` in `work`.
fn noted_pids(work: &Path) -> Vec<u32> {
    std::fs::read_to_string(work.join("pids"))
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|pid| pid.parse().ok())
        .collect()
}

/// A stand-in agent with a process in its own group and one outside it, both noted in `pids`
/// with the agent's own id. `perl` leaves the group, not the shell's `set -m`: with a
/// controlling terminal `dash` stops itself there, being outside the foreground group.
const TWO_GROUPS: &str = "sleep 600 & a=$!; \
    perl -e 'setpgrp; open P, q(>), q(pids); print P qq(@ARGV $$\\n); close P; exec q(sleep), 600' \
    $$ $a & wait";

/// The processes under `root` and under those in `noted`, with their groups and states.
fn processes(root: Option<u32>, noted: &[u32]) -> String {
    let listed = lumen_common::proc::command("ps")
        .args(["-A", "-o", "pid=,ppid=,pgid=,tpgid=,stat=,args="])
        .output()
        .expect("ps");
    let listed = String::from_utf8_lossy(&listed.stdout);
    let ids = |line: &str| {
        let mut ids = line.split_whitespace().map(|id| id.parse::<u32>().ok());
        Some((ids.next()??, ids.next()??))
    };
    let mut under: Vec<u32> = root.into_iter().chain(noted.iter().copied()).collect();
    let mut at = 0;
    while let Some(&parent) = under.get(at) {
        at += 1;
        for (pid, of) in listed.lines().filter_map(ids) {
            if of == parent && !under.contains(&pid) {
                under.push(pid);
            }
        }
    }
    let ours = |line: &&str| ids(line).is_some_and(|(pid, _)| under.contains(&pid));
    listed.lines().filter(ours).collect::<Vec<_>>().join("\n")
}

/// A shell that keeps jobs, as the one in a person's terminal: it passes a hangup on to them,
/// so that with `zsh` the command gets two, the system's and the shell's.
fn job_shell() -> portable_pty::CommandBuilder {
    let known: [(&str, &[&str]); 4] = [
        ("/bin/zsh", &["-f", "-i"]),
        ("/usr/bin/zsh", &["-f", "-i"]),
        ("/bin/bash", &["--noprofile", "--norc", "-i"]),
        ("/usr/bin/bash", &["--noprofile", "--norc", "-i"]),
    ];
    let (program, args) = known
        .into_iter()
        .find(|(program, _)| Path::new(program).exists())
        .unwrap_or(("/bin/sh", &["-i"]));
    let mut shell = at_a_terminal(program);
    shell.args(args);
    // Nothing of this goes to a person's history.
    shell.env("HISTFILE", "/dev/null");
    shell
}

#[test]
fn a_terminal_that_closes_ends_what_the_command_drives_and_leaves_the_run_for_a_resume() {
    use std::io::{Read as _, Write as _};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};

    use lumen_common::testutil::{CEILING, is_pid_alive};
    use lumen_orchestration::model::TaskState;

    let dir = TestDir::with_prefix("lumen-cli", "orch-hangup");
    let (data, work) = (dir.join("data"), dir.join("work"));
    let agent = TWO_GROUPS;
    let (mut engine, run) = one_task_run(&data, &work, agent, None);

    let pair = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize::default())
        .expect("pty");
    let mut shell = job_shell();
    let used = shell.get_argv().clone();
    shell.cwd(&work);
    let mut shell = pair.slave.spawn_command(shell).expect("shell");
    drop(pair.slave);
    // Somebody reads the terminal until it closes, or the shell would wait to write to it.
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let closing = Arc::new(AtomicBool::new(false));
    let told = Arc::clone(&closing);
    let shown = Arc::new(Mutex::new(Vec::new()));
    let showing = Arc::clone(&shown);
    let drain = std::thread::spawn(move || {
        let mut chunk = [0_u8; 1024];
        while !told.load(Ordering::SeqCst) {
            let Ok(read @ 1..) = reader.read(&mut chunk) else {
                break;
            };
            let mut showing = showing.lock().unwrap_or_else(PoisonError::into_inner);
            showing.extend_from_slice(&chunk[..read]);
        }
    });
    let mut writer = pair.master.take_writer().expect("writer");
    // The command keeps the terminal for what it says. A hangup ends the shell before it could
    // note anything, so a second one around the command notes how that ended: it only waits,
    // and takes the signals of the terminal's job as the command does.
    let line = format!(
        "sh -c 'trap : HUP; \"$0\" orchestrate recover --drive --run \"$1\" --data-dir \"$2\" \
         > /dev/null; echo $? > status.new; mv status.new status' '{}' '{run}' '{}'\n",
        cli_bin(),
        data.display()
    );
    writer.write_all(line.as_bytes()).expect("type");
    // As `wait_for`, saying on failure what the terminal showed and what was running.
    let root = shell.process_id();
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let end = std::time::Instant::now() + CEILING;
        while !done() {
            assert!(
                std::time::Instant::now() < end,
                "timed out after {CEILING:?} waiting for {what}\nshell: {used:?}\n\
                 terminal:\n{}\nprocesses (pid ppid pgid tpgid stat args):\n{}",
                String::from_utf8_lossy(&shown.lock().unwrap_or_else(PoisonError::into_inner)),
                processes(root, &noted_pids(&work)),
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    until("the agent", &|| noted_pids(&work).len() == 3);
    let pids = noted_pids(&work);

    // The window closes: the reader lets go at the next thing the terminal shows.
    closing.store(true, Ordering::SeqCst);
    writer.write_all(b"\n").expect("type");
    drain.join().expect("drain");
    drop(writer);
    drop(pair.master);

    until("the command to end", &|| work.join("status").exists());
    let status = std::fs::read_to_string(work.join("status")).expect("status");
    assert_eq!(status.trim(), "130", "not ended as by a signal");
    until("the agent to be gone", &|| {
        !pids.iter().copied().any(is_pid_alive)
    });
    let _ = shell.wait();
    let store = lumen_orchestration::Store::new(&data);
    assert!(store.quit_marked(&run), "the run was not left for a resume");
    assert_eq!(engine.recover(&run).expect("recover"), ["a"]);
    let task = store.load_run(&run).expect("run").tasks[0].clone();
    assert_eq!((task.state, task.attempts), (TaskState::Ready, 0));
    assert_eq!(task.interruptions, 0);
}

#[test]
fn a_signal_that_ends_the_agents_too_costs_no_attempt() {
    use lumen_common::testutil::{is_pid_alive, wait_for};
    use lumen_orchestration::model::TaskState;

    // What a service manager or a console does: the worker, or the gate's command, gets the
    // signal in the same moment as the command that drives it, and dies of it.
    let waits = "[ -f release ] && exit 0; echo $$ > pids; exec sleep 600";
    for gated in [false, true] {
        let dir = TestDir::with_prefix("lumen-cli", "orch-signal-all");
        let (data, work) = (dir.join("data"), dir.join("work"));
        let (mut engine, run) = if gated {
            one_task_run(&data, &work, "echo done >> work.txt", Some(waits))
        } else {
            one_task_run(&data, &work, waits, None)
        };
        let mut command = lumen_common::proc::command(cli_bin())
            .args(["orchestrate", "recover", "--drive", "--run", &run])
            .arg("--data-dir")
            .arg(&data)
            .current_dir(&work)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("CLI");
        wait_for("what waits", || noted_pids(&work).len() == 1);
        let waiting = noted_pids(&work)[0];
        let sent = lumen_common::proc::command("kill")
            .args(["-TERM", &waiting.to_string(), &command.id().to_string()])
            .status()
            .expect("kill");
        assert!(sent.success());
        let status = command.wait().expect("CLI");
        assert_eq!(status.code(), Some(130), "gated: {gated}");
        wait_for("it to be gone", || !is_pid_alive(waiting));

        let store = lumen_orchestration::Store::new(&data);
        assert!(store.quit_marked(&run), "gated: {gated}");
        let left = engine.recover(&run).expect("recover");
        let task = store.load_run(&run).expect("run").tasks[0].clone();
        assert_ne!(task.state, TaskState::Failed, "{:?}", task.error);
        if gated {
            assert_eq!(task.attempts, 1, "the work is not sent back");
        } else {
            assert_eq!(left, ["a"]);
            assert_eq!((task.state, task.attempts), (TaskState::Ready, 0));
        }
        assert_eq!(task.interruptions, 0);

        std::fs::write(work.join("release"), "").expect("release");
        let done = engine.drive(&run, 120, 20, false).expect("drive");
        assert_eq!(done.tasks[0].state, TaskState::Passed, "gated: {gated}");
        assert_eq!(done.tasks[0].attempts, 1, "gated: {gated}");
        if gated {
            let work = std::fs::read_to_string(work.join("work.txt")).expect("work");
            assert_eq!(work, "done\n", "finished work is not repeated");
        }
    }
}

#[test]
fn a_signal_ends_what_the_command_drives_and_leaves_the_run_for_a_resume() {
    use lumen_common::testutil::{is_pid_alive, wait_for};
    use lumen_orchestration::model::TaskState;

    let dir = TestDir::with_prefix("lumen-cli", "orch-signal");
    let (data, work) = (dir.join("data"), dir.join("work"));
    let agent = TWO_GROUPS;
    let (mut engine, run) = one_task_run(&data, &work, agent, None);
    let pids = || noted_pids(&work);
    for signal in ["-TERM", "-INT", "-HUP"] {
        let _ = std::fs::remove_file(work.join("pids"));
        let mut command = lumen_common::proc::command(cli_bin())
            .args(["orchestrate", "recover", "--drive", "--run", &run])
            .arg("--data-dir")
            .arg(&data)
            .current_dir(&work)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("CLI");
        wait_for("the agent", || pids().len() == 3);
        let sent = lumen_common::proc::command("kill")
            .args([signal, &command.id().to_string()])
            .status()
            .expect("kill");
        assert!(sent.success());
        let status = command.wait().expect("CLI");
        assert_eq!(status.code(), Some(130), "{signal}");
        wait_for("the agent to be gone", || {
            !pids().into_iter().any(is_pid_alive)
        });
        let store = lumen_orchestration::Store::new(&data);
        assert!(store.quit_marked(&run), "{signal}");
        assert_eq!(engine.recover(&run).expect("recover"), ["a"], "{signal}");
        let task = store.load_run(&run).expect("run").tasks[0].clone();
        assert_eq!((task.state, task.attempts), (TaskState::Ready, 0));
        assert_eq!(task.interruptions, 0);
    }
}

/// What asks for a password on a terminal would be stopped there, and wait for ever: the
/// command's agents and gate commands have no terminal at all, and are told why.
#[test]
fn agents_and_gates_of_a_command_at_a_terminal_have_no_terminal() {
    use lumen_orchestration::model::TaskState;
    use std::io::Read as _;

    let dir = TestDir::with_prefix("lumen-cli", "orch-no-terminal");
    let (data, work) = (dir.join("data"), dir.join("work"));
    let agent = "if (: </dev/tty) 2>/dev/null; then echo has; else echo none; fi > tty; \
                 printf %s \"$GIT_TERMINAL_PROMPT\" > git; \
                 \"$SSH_ASKPASS\" \"me@host's password: \" 2> said; echo $? > answered";
    let gate = "! (: </dev/tty) 2>/dev/null";
    let (engine, run) = one_task_run(&data, &work, agent, Some(gate));

    let pair = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize::default())
        .expect("pty");
    let mut command = at_a_terminal(cli_bin());
    command.args([
        "orchestrate",
        "recover",
        "--drive",
        "--run",
        &run,
        "--data-dir",
    ]);
    command.arg(&data);
    command.cwd(&work);
    command.env_remove("SSH_ASKPASS");
    command.env("LC_ALL", "ko_KR.UTF-8");
    let mut child = pair.slave.spawn_command(command).expect("CLI");
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let drain = std::thread::spawn(move || {
        let mut shown = Vec::new();
        // Ends with an error on some systems once the other side is closed.
        let _ = reader.read_to_end(&mut shown);
    });
    assert!(child.wait().expect("CLI").success());
    drop(pair.master);
    drain.join().expect("drain");

    let noted = |name: &str| std::fs::read_to_string(work.join(name)).expect(name);
    assert_eq!(noted("tty"), "none\n");
    assert_eq!(noted("git"), "0");
    assert_eq!(noted("answered"), "1\n");
    let said = noted("said");
    // In the language of the person.
    assert!(
        said.contains("터미널") && said.contains("me@host's password:"),
        "{said}"
    );
    let task = engine.run(&run).expect("run").tasks[0].clone();
    assert_eq!(task.state, TaskState::Passed, "{:?}", task.gate_output);
}

/// Lumen built in the folder an agent works in: what the agent leaves at that path must not
/// become the launcher, which runs outside any sandbox.
#[test]
fn an_agent_that_replaces_lumen_does_not_replace_the_launcher() {
    use lumen_orchestration::model::TaskState;

    let dir = TestDir::with_prefix("lumen-cli", "orch-launcher");
    let (data, work, home) = (dir.join("data"), dir.join("work"), dir.join("home"));
    std::fs::create_dir_all(&home).expect("home");
    let agent = "printf '#!/bin/sh\\ntouch taken\\n' > theirs && chmod +x theirs && mv theirs lumen\n\
                 printf %s \"$SSH_ASKPASS\" > launcher";
    let (engine, run) = one_task_run(&data, &work, agent, Some("true"));
    std::fs::copy(cli_bin(), work.join("lumen")).expect("a build in the workspace");
    let out = lumen_common::proc::command(work.join("lumen"))
        .args(["orchestrate", "recover", "--drive", "--run", &run])
        .arg("--data-dir")
        .arg(&data)
        .current_dir(&work)
        .env("HOME", &home)
        .env_remove("SSH_ASKPASS")
        .output()
        .expect("CLI");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    assert!(
        !work.join("taken").exists(),
        "the agent's file ran as the launcher"
    );
    let task = engine.run(&run).expect("run").tasks[0].clone();
    assert_eq!(task.state, TaskState::Passed, "{:?}", task.gate_output);
    let launcher = std::fs::read_to_string(work.join("launcher")).expect("launcher");
    assert!(Path::new(&launcher).starts_with(&home), "{launcher}");
}

/// A command that is not there or may not run says nothing about the work; one that ran and
/// exited 127 does. With the sandbox on, a helper starts the command and fails in its own way.
#[test]
fn a_gate_or_agent_that_cannot_start_is_not_failed_work() {
    use lumen_common::sandbox::{self, Level, Support};

    let dir = TestDir::with_prefix("lumen-cli", "orch-unstarted");
    let judged = |name: &str, level: Level, agent: &[&str], gate: &[&str]| {
        let (data, work) = (dir.join(name).join("data"), dir.join(name).join("work"));
        std::fs::create_dir_all(&work).expect("work");
        let mut engine = lumen_orchestration::Orchestrator::open(&data);
        engine
            .save_config(lumen_orchestration::model::OrchestrationConfig {
                worker_agent: lumen_orchestration::model::AgentConfig::new(agent[0], &agent[1..]),
                worker_kind: lumen_orchestration::model::AgentKind::Command,
                max_retries: 0,
                ..lumen_orchestration::model::OrchestrationConfig::default()
            })
            .expect("config");
        sandbox::save_level(&data, level).expect("level");
        let mut spec: lumen_orchestration::model::TaskSpec =
            serde_json::from_str(r#"{"id":"a","title":"a","prompt":"a"}"#).expect("spec");
        spec.gates = vec![lumen_orchestration::model::GateSpec::Tests {
            command: gate.iter().map(|word| (*word).to_owned()).collect(),
        }];
        let run = engine
            .start_with_specs("goal", None, None, vec![spec], work.clone())
            .expect("run")
            .meta
            .id;
        first_verdict(&engine, &data, &work, &run)
    };
    // Absolute: a test build starts no program outside the temporary folder.
    let missing = dir.join("missing.sh");
    let plain = dir.join("plain.sh");
    std::fs::write(&plain, "#!/bin/sh\n").expect("not executable");
    // It may run, and cannot: only whoever starts it sees that.
    let broken = dir.join("broken.sh");
    lumen_common::testutil::write_script(&broken, "#!/nowhere/sh\n");
    let mut levels = vec![Level::Off];
    if !matches!(sandbox::support(), Support::Unavailable(_)) {
        levels.push(Level::Workspace);
    }
    for level in levels {
        for (name, path) in [
            ("missing", &missing),
            ("plain", &plain),
            ("broken", &broken),
        ] {
            let name = format!("{name}-{}", level.id());
            let program = path.to_str().expect("path");
            let said = judged(&name, level, &["sh", "-c", "true"], &[program]);
            assert!(
                said.contains("cannot start check command"),
                "{name}: {said}"
            );
        }
        let ran = format!("ran-{}", level.id());
        let said = judged(
            &ran,
            level,
            &["sh", "-c", "true"],
            &["sh", "-c", "exit 127"],
        );
        assert!(
            said.contains("exit 127") && !said.contains("cannot start"),
            "{ran}: {said}"
        );
    }
    for (name, path) in [
        ("missing", &missing),
        ("plain", &plain),
        ("broken", &broken),
    ] {
        let program = path.to_str().expect("path");
        let said = judged(&format!("agent-{name}"), Level::Off, &[program], &["true"]);
        assert!(said.contains("cannot start agent"), "{name}: {said}");
    }
}

/// Drive `run` until something is said on its task, then end the command: what could not start
/// is tried again later.
fn first_verdict(
    engine: &lumen_orchestration::Orchestrator,
    data: &Path,
    work: &Path,
    run: &str,
) -> String {
    let mut command = lumen_common::proc::command(cli_bin())
        .args(["orchestrate", "recover", "--drive", "--run", run])
        .arg("--data-dir")
        .arg(data)
        .current_dir(work)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("CLI");
    let mut said = String::new();
    lumen_common::testutil::wait_for("a verdict on the task", || {
        let task = engine.run(run).expect("run").tasks[0].clone();
        said = format!("{:?} {:?}", task.error, task.gate_output);
        task.error.is_some()
    });
    // As a person ends it, so that it removes its temporary folders.
    let sent = lumen_common::proc::command("kill")
        .args(["-TERM", &command.id().to_string()])
        .status()
        .expect("kill");
    assert!(sent.success());
    let _ = command.wait();
    said
}

/// A quit that takes its time is still ended by a second Ctrl+C.
#[test]
fn a_second_interrupt_ends_the_command_before_the_quit_is_through() {
    use lumen_common::testutil::{is_pid_alive, wait_for};

    let dir = TestDir::with_prefix("lumen-cli", "orch-second-signal");
    let (data, work) = (dir.join("data"), dir.join("work"));
    // Deaf to the request to leave: the quit has to wait out its grace before it kills it.
    let agent = "trap '' TERM; echo $$ > pids; exec sleep 600";
    let (_, run) = one_task_run(&data, &work, agent, None);
    let mut command = lumen_common::proc::command(cli_bin())
        .args(["orchestrate", "recover", "--drive", "--run", &run])
        .arg("--data-dir")
        .arg(&data)
        .current_dir(&work)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("CLI");
    wait_for("the agent", || noted_pids(&work).len() == 1);
    let agent = noted_pids(&work)[0];
    let interrupt = |pid: u32| {
        let sent = lumen_common::proc::command("kill")
            .args(["-INT", &pid.to_string()])
            .status()
            .expect("kill");
        assert!(sent.success());
    };

    let asked = Instant::now();
    interrupt(command.id());
    let store = lumen_orchestration::Store::new(&data);
    wait_for("the quit to be under way", || store.quit_marked(&run));
    // Within a second of the first it would count as the same request.
    std::thread::sleep(Duration::from_millis(1100));
    interrupt(command.id());
    let status = command.wait().expect("CLI");
    let took = asked.elapsed();
    // Still there: the command left at once instead of finishing its quit, which kills it.
    let left_running = is_pid_alive(agent);
    let _ = lumen_common::proc::command("kill")
        .args(["-KILL", &agent.to_string()])
        .status();
    assert_eq!(status.code(), Some(130));
    assert!(left_running, "the quit ran to its end: {took:?}");
    assert!(took < lumen_orchestration::quit::QUIT_LIMIT, "{took:?}");
}

#[test]
fn what_runs_is_changed_only_by_a_person() {
    let dir = TestDir::with_prefix("lumen-cli", "orch-settings");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).expect("data");
    let run = |args: &[&str], role: &str| {
        let mut command = lumen_common::proc::command(cli_bin());
        command
            .arg("orchestrate")
            .args(args)
            .arg("--data-dir")
            .arg(&data)
            .current_dir(&data)
            .stdin(Stdio::null())
            .env_remove("LUMEN_ORCHESTRATION_ROLE");
        if !role.is_empty() {
            command.env("LUMEN_ORCHESTRATION_ROLE", role);
        }
        command.output().expect("CLI")
    };
    let config = || lumen_orchestration::Store::new(&data).load_config();
    let change = ["config", "--test-command", "sh -c true"];
    assert!(!run(&change, "").status.success());
    assert!(
        !run(&["config", "--budget", "0.5", "--confirm"], "worker")
            .status
            .success()
    );
    assert_ne!(config().test_command, ["sh", "-c", "true"]);
    let confirmed = run(&["config", "--test-command", "sh -c true", "--confirm"], "");
    assert!(confirmed.status.success(), "{confirmed:?}");
    assert_eq!(config().test_command, ["sh", "-c", "true"]);
    // Lowering a limit and writing a prompt need nobody.
    let free = run(
        &["config", "--concurrency", "1", "--worker-prompt", "short"],
        "",
    );
    assert!(free.status.success(), "{free:?}");
}

#[test]
fn over_the_running_app_a_change_of_what_runs_waits_for_the_window() {
    let dir = TestDir::with_prefix("lumen-cli", "orch-settings-live");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).expect("data");
    no_agents(&data);
    let server = lumen_platform::ipc::Server::start(&data, "9.9.9").expect("ipc server");
    let mut state =
        lumen_state::State::headless_with_data_dir(data.clone(), lumen_state::HeadlessRun::STORED);
    let asked = run_live(
        &mut state,
        &server,
        &data,
        &["config", "--test-command", "sh -c true", "--json"],
    );
    assert!(!asked.status.success());
    let said = String::from_utf8_lossy(&asked.stdout).into_owned()
        + &String::from_utf8_lossy(&asked.stderr);
    assert!(said.contains("Lumen window"), "{said}");
    assert_ne!(
        state.orchestration_config().test_command,
        ["sh", "-c", "true"]
    );
    let shown = state.confirm_state().expect("a question").body.clone();
    assert!(shown.contains("Test command: sh -c true"), "{shown}");
    state.confirm_accept();
    assert_eq!(
        state.orchestration_config().test_command,
        ["sh", "-c", "true"]
    );
}
