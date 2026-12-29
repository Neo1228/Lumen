//! `lumen orchestrate …`: multi-agent orchestration from the CLI.
//!
//! Verbs: start, run, add-task, list, status, tick, send, inbox, done, gate, permission, cancel, retry,
//! recover, wait, config, serve, api, mcp. Agents use send/inbox/done to talk to the coordinator and report
//! results; the driver (`run` / `tick --wait`) dispatches tasks into worktrees and evaluates
//! gates. `--data-dir <dir>` selects the store (also `LUMEN_HOME`).

use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use lumen_orchestration::RunState;
use lumen_orchestration::mcp;
use lumen_orchestration::model::{
    AcceptanceSpec, AgentConfig, AgentKind, Decider, GateSpec, MessageKind, OrchestrationConfig,
    PermissionRequest, PermissionStatus, TaskSpec,
};
use lumen_orchestration::runtime::Orchestrator;
use lumen_orchestration::server;
use lumen_orchestration::store::Store;
use lumen_platform::ipc::Client;

use crate::error::CliError;

const USAGE: &str = "usage: lumen orchestrate <start|run|add-task|list|status|tick|send|inbox|done|gate|permission|cancel|retry|recover|wait|config|serve|api|mcp> [options]";

/// Parsed flags of one orchestration verb.
#[derive(Default)]
struct Args {
    values: BTreeMap<String, String>,
    switches: HashSet<String>,
}

impl Args {
    fn parse(rest: &[String], valued: &[&str], switches: &[&str]) -> Result<Self, CliError> {
        let mut args = Self::default();
        let mut index = 0;
        while index < rest.len() {
            let arg = rest[index].as_str();
            index += 1;
            if !arg.starts_with("--") {
                return Err(invalid(format!("unexpected argument '{arg}'")));
            }
            let (name, inline) = match arg.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (arg, None),
            };
            if switches.contains(&name) {
                if inline.is_some() {
                    return Err(invalid(format!("{name} takes no value")));
                }
                args.switches.insert(name.to_owned());
            } else if valued.contains(&name) {
                let value = match inline {
                    Some(value) => value,
                    None => {
                        let Some(value) = rest.get(index) else {
                            return Err(invalid(format!("{name} requires a value")));
                        };
                        index += 1;
                        value.clone()
                    }
                };
                args.values.insert(name.to_owned(), value);
            } else {
                return Err(invalid(format!("unknown flag '{name}'")));
            }
        }
        Ok(args)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    fn required(&self, name: &str) -> Result<&str, CliError> {
        self.value(name)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| invalid(format!("{name} is required")))
    }

    fn switch(&self, name: &str) -> bool {
        self.switches.contains(name)
    }

    fn json(&self) -> bool {
        self.switch("--json")
    }
}

fn invalid(message: impl std::fmt::Display) -> CliError {
    CliError::invalid_argument(message)
}

fn runtime(message: impl std::fmt::Display) -> CliError {
    CliError::new(message.to_string())
}

fn data_dir_of(provided: Option<&Path>) -> PathBuf {
    provided.map_or_else(lumen_state::default_data_dir, Path::to_path_buf)
}

/// Call one IPC method when the desktop app is running; `None` when no app answers.
fn live(dir: &Path, method: &str, params: Value) -> Result<Option<Value>, CliError> {
    let Ok(mut client) = Client::connect(dir) else {
        return Ok(None);
    };
    client
        .call(method, params)
        .map(Some)
        .map_err(|err| runtime(err.to_string()))
}

fn live_run(value: Value) -> Result<lumen_orchestration::Run, CliError> {
    serde_json::from_value(value).map_err(|err| runtime(format!("unexpected run response: {err}")))
}

/// Drive a run on the running app until it finishes or the timeout elapses.
fn drive_live(
    dir: &Path,
    run_id: &str,
    timeout_secs: u64,
    poll_ms: u64,
    recover: bool,
) -> Result<lumen_orchestration::Run, CliError> {
    if recover {
        let _ = live(dir, "orchestration.recover", json!({ "run": run_id }))?;
    }
    let started = Instant::now();
    loop {
        let response = live(dir, "orchestration.tick", json!({ "run": run_id }))?
            .ok_or_else(|| runtime("the Lumen app stopped while driving the run"))?;
        let run = live_run(response.get("run").cloned().unwrap_or(response))?;
        if run.state != RunState::Running {
            return Ok(run);
        }
        if timeout_secs > 0 && started.elapsed() >= Duration::from_secs(timeout_secs) {
            return Err(runtime(format!(
                "run '{run_id}' did not finish in {timeout_secs}s"
            )));
        }
        std::thread::sleep(Duration::from_millis(poll_ms.max(5)));
    }
}

/// Wait on the running app: read the run until it leaves Running. `None` when no app runs.
fn wait_live(
    dir: &Path,
    run_id: Option<&str>,
    timeout_secs: u64,
    poll_ms: u64,
) -> Result<Option<lumen_orchestration::Run>, CliError> {
    let started = Instant::now();
    loop {
        let mut params = json!({});
        if let Some(id) = run_id {
            params["run"] = json!(id);
        }
        let Some(response) = live(dir, "orchestration.status", params)? else {
            return Ok(None);
        };
        let run = live_run(response)?;
        if run.state != RunState::Running {
            return Ok(Some(run));
        }
        if timeout_secs > 0 && started.elapsed() >= Duration::from_secs(timeout_secs) {
            return Err(runtime(format!(
                "run '{}' did not finish in {timeout_secs}s",
                run.meta.id
            )));
        }
        std::thread::sleep(Duration::from_millis(poll_ms.max(5)));
    }
}

/// Run one `lumen orchestrate` command.
pub(crate) fn run_orchestrate(raw: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let (args, override_dir) = extract_data_dir(raw)?;
    let dir = match override_dir {
        Some(dir) => dir,
        None => data_dir_of(data_dir),
    };
    let Some(verb) = args.first().map(String::as_str) else {
        return Err(invalid(USAGE));
    };
    let rest = &args[1..];
    // Runs driven from here can use `kind: provider` agents and record their turns.
    lumen_state::State::install_host_services();
    match verb {
        "start" => cmd_start(rest, &dir, false),
        "run" | "drive" => cmd_start(rest, &dir, true),
        "plan" => cmd_plan(rest),
        "add-task" | "task-add" => cmd_add_task(rest, &dir),
        "list" | "runs" => cmd_list(rest, &dir),
        "status" | "show" => cmd_status(rest, &dir),
        "tick" | "dispatch" => cmd_tick(rest, &dir),
        "send" => cmd_send(rest, &dir),
        "inbox" | "recv" => cmd_inbox(rest, &dir),
        "done" => cmd_done(rest, &dir),
        "gate" => cmd_gate(rest, &dir),
        "permission" | "permissions" => cmd_permission(rest, &dir),
        "cancel" => cmd_cancel(rest, &dir),
        "retry" => cmd_retry(rest, &dir),
        "recover" => cmd_recover(rest, &dir),
        "wait" => cmd_wait(rest, &dir),
        "config" => cmd_config(rest, &dir),
        "serve" => cmd_serve(rest, &dir),
        "api" => cmd_api(rest, &dir),
        "mcp" => cmd_mcp(&dir),
        "--help" | "-h" | "help" => {
            println!("{USAGE}");
            println!("Run `lumen help` for the command summary.");
            Ok(0)
        }
        other => Err(invalid(format!(
            "unknown orchestrate command '{other}'. {USAGE}"
        ))),
    }
}

fn extract_data_dir(args: &[String]) -> Result<(Vec<String>, Option<PathBuf>), CliError> {
    let mut rest = Vec::new();
    let mut dir = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        if arg == "--data-dir" {
            let Some(value) = args.get(index + 1) else {
                return Err(invalid("--data-dir requires a directory"));
            };
            dir = Some(PathBuf::from(value));
            index += 2;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--data-dir=") {
            dir = Some(PathBuf::from(value));
            index += 1;
            continue;
        }
        rest.push(args[index].clone());
        index += 1;
    }
    Ok((rest, dir))
}

fn print_json(value: &Value) -> Result<(), CliError> {
    let text = super::json_result(value).map_err(|err| runtime(err.to_string()))?;
    println!("{text}");
    Ok(())
}

fn task_spec_from_args(args: &Args) -> Result<TaskSpec, CliError> {
    let id = args.required("--id")?.to_owned();
    let deps: Vec<String> = args
        .value("--deps")
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|dep| !dep.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut gates = Vec::new();
    match args
        .value("--gate")
        .unwrap_or("none")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "tests" | "test" => {
            let command = match args.value("--test-cmd") {
                Some(raw) => raw.split_whitespace().map(str::to_owned).collect(),
                None => vec!["cargo".into(), "test".into()],
            };
            gates.push(GateSpec::Tests { command });
        }
        "review" => gates.push(GateSpec::Review {
            prompt: args.value("--review-prompt").unwrap_or("").to_owned(),
        }),
        "none" | "" => {}
        other => {
            return Err(invalid(format!(
                "unknown gate '{other}' (tests, review or none)"
            )));
        }
    }
    if let Some(file) = args.value("--acceptance") {
        let text = std::fs::read_to_string(file)
            .map_err(|err| runtime(format!("cannot read acceptance file {file}: {err}")))?;
        let spec: AcceptanceSpec = serde_json::from_str(&text)
            .map_err(|err| invalid(format!("acceptance file {file}: {err}")))?;
        gates.push(GateSpec::Spec(spec));
    }
    let max_retries = match args.value("--retries") {
        Some(raw) => Some(
            raw.parse::<u32>()
                .map_err(|_| invalid("--retries needs a number"))?,
        ),
        None => None,
    };
    let timeout_secs = match args.value("--timeout") {
        Some(raw) => Some(
            raw.parse::<u64>()
                .map_err(|_| invalid("--timeout needs seconds"))?,
        ),
        None => None,
    };
    Ok(TaskSpec {
        id,
        title: args.value("--title").unwrap_or("").to_owned(),
        prompt: args
            .value("--prompt")
            .or_else(|| args.value("--body"))
            .unwrap_or("")
            .to_owned(),
        deps,
        agent: args.value("--agent").unwrap_or("").to_owned(),
        gates,
        max_retries,
        timeout_secs,
    })
}

/// The repository a new run works in: `--repo` (relative to this shell), else the Git checkout
/// around the shell's folder. `None` outside a repository.
fn start_repo(explicit: Option<&str>, cwd: &Path) -> Option<PathBuf> {
    match explicit {
        Some(path) => Some(cwd.join(path)),
        None => lumen_workspace::worktree_scan::repo_root(cwd).ok(),
    }
}

fn cmd_start(rest: &[String], dir: &Path, drive: bool) -> Result<i32, CliError> {
    let valued = [
        "--goal",
        "--spec",
        "--repo",
        "--base",
        "--plan",
        "--depth",
        "--timeout",
        "--poll-ms",
        "--parent-run",
        "--parent-task",
    ];
    let switches = ["--json", "--recover", "--no-recover"];
    let args = Args::parse(rest, &valued, &switches)?;
    let goal = args
        .value("--goal")
        .or_else(|| args.value("--spec"))
        .unwrap_or("");
    let plan_file = args.value("--plan").map(PathBuf::from);
    if goal.trim().is_empty() && plan_file.is_none() {
        return Err(invalid("--goal or --plan is required"));
    }
    let cwd = std::env::current_dir().map_err(|err| runtime(format!("cwd: {err}")))?;
    let repo = start_repo(args.value("--repo"), &cwd);
    let depth = match args.value("--depth") {
        Some(raw) => raw
            .parse::<u32>()
            .map_err(|_| invalid("--depth needs a number"))?,
        None => {
            let parent = lumen_common::proc::login_env::var("LUMEN_ORCHESTRATION_DEPTH")
                .ok()
                .and_then(|raw| raw.parse::<u32>().ok())
                .unwrap_or(0);
            parent.saturating_add(1)
        }
    };
    let goal_text = if goal.trim().is_empty() {
        "Orchestrated plan".to_owned()
    } else {
        goal.to_owned()
    };
    // The desktop app runs in its own folder, so the request names this one.
    let mut live_params =
        json!({ "goal": goal_text, "depth": depth, "workspace": cwd.to_string_lossy() });
    if let Some(repo) = &repo {
        live_params["repo"] = json!(repo.to_string_lossy());
    }
    if let Some(base) = args.value("--base") {
        live_params["base"] = json!(base);
    }
    if let Some(path) = &plan_file {
        let text = std::fs::read_to_string(path)
            .map_err(|err| runtime(format!("cannot read plan {}: {err}", path.display())))?;
        live_params["plan_text"] = json!(text);
    }
    if let Some(value) = live(dir, "orchestration.start", live_params)? {
        let started = live_run(value)?;
        let timeout = parse_u64(args.value("--timeout"), 0, "--timeout")?;
        let poll = parse_u64(args.value("--poll-ms"), 40, "--poll-ms")?;
        let run = if drive {
            let recover = !args.switch("--no-recover");
            drive_live(dir, &started.meta.id, timeout, poll, recover)?
        } else {
            started
        };
        if args.json() {
            print_json(&json!(run))?;
        } else {
            println!("{}", run_line(&run));
            for task in &run.tasks {
                println!("{}", task_line(task));
            }
        }
        return Ok(if run.state == RunState::Failed { 1 } else { 0 });
    }
    let mut orchestrator = Orchestrator::open(dir);
    let run = orchestrator
        .start(
            &goal_text,
            repo.as_deref(),
            args.value("--base"),
            plan_file.as_deref(),
            depth,
        )
        .map_err(runtime)?;
    let run_id = run.meta.id.clone();
    let run = if drive {
        let timeout = parse_u64(args.value("--timeout"), 0, "--timeout")?;
        let poll = parse_u64(args.value("--poll-ms"), 40, "--poll-ms")?;
        let recover = !args.switch("--no-recover");
        orchestrator
            .drive(&run_id, timeout, poll, recover)
            .map_err(runtime)?
    } else {
        run
    };
    if args.json() {
        print_json(&json!(run))?;
    } else {
        println!("{}", run_line(&run));
        for task in &run.tasks {
            println!("{}", task_line(task));
        }
    }
    Ok(if run.state == RunState::Failed { 1 } else { 0 })
}

fn parse_u64(value: Option<&str>, default: u64, flag: &str) -> Result<u64, CliError> {
    match value {
        Some(raw) => raw
            .parse::<u64>()
            .map_err(|_| invalid(format!("{flag} needs a number"))),
        None => Ok(default),
    }
}

fn cmd_plan(rest: &[String]) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--goal"], &["--json"])?;
    let goal = args.required("--goal")?;
    let config = OrchestrationConfig::default();
    let prompt = lumen_orchestration::decompose::coordinator_prompt(&config, goal);
    if args.json() {
        print_json(&json!({"prompt": prompt}))?;
    } else {
        println!("{prompt}");
    }
    Ok(0)
}

fn cmd_add_task(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let valued = [
        "--run",
        "--id",
        "--title",
        "--prompt",
        "--body",
        "--deps",
        "--agent",
        "--gate",
        "--test-cmd",
        "--review-prompt",
        "--acceptance",
        "--retries",
        "--timeout",
    ];
    let args = Args::parse(rest, &valued, &["--json"])?;
    let run_id = args.required("--run")?;
    let spec = task_spec_from_args(&args)?;
    let live_params = json!({
        "run": run_id,
        "spec": serde_json::to_value(&spec).map_err(runtime)?,
    });
    if let Some(value) = live(dir, "orchestration.add_task", live_params)? {
        let task: lumen_orchestration::Task =
            serde_json::from_value(value).map_err(|err| runtime(err.to_string()))?;
        if args.json() {
            print_json(&json!(task))?;
        } else {
            println!("{}", task_line(&task));
        }
        return Ok(0);
    }
    let mut orchestrator = Orchestrator::open(dir);
    let task = orchestrator.add_task(run_id, spec).map_err(runtime)?;
    if args.json() {
        print_json(&json!(task))?;
    } else {
        println!("{}", task_line(&task));
    }
    Ok(0)
}

fn cmd_list(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &[], &["--json"])?;
    let runs = match live(dir, "orchestration.list", json!({}))? {
        Some(value) => serde_json::from_value::<Vec<lumen_orchestration::RunSummary>>(
            value.get("runs").cloned().unwrap_or(Value::Null),
        )
        .map_err(runtime)?,
        None => Store::new(dir).list_runs().map_err(runtime)?,
    };
    if args.json() {
        print_json(&json!(runs))?;
    } else {
        for run in &runs {
            println!(
                "{}  {}  {}/{} passed  {} failed  {} active  {}",
                run.id,
                run.state.label(),
                run.passed,
                run.tasks,
                run.failed,
                run.active,
                run.goal
            );
        }
    }
    Ok(0)
}

fn run_line(run: &lumen_orchestration::Run) -> String {
    format!(
        "{}  {}  {}/{} tasks  {}",
        run.meta.id,
        run.state.label(),
        run.tasks
            .iter()
            .filter(|task| task.state == lumen_orchestration::TaskState::Passed)
            .count(),
        run.tasks.len(),
        run.meta.goal
    )
}

fn task_line(task: &lumen_orchestration::Task) -> String {
    let deps = if task.deps.is_empty() {
        "-".to_owned()
    } else {
        task.deps.join(",")
    };
    format!(
        "  {}  {:10}  deps={deps}  attempts={}  {}",
        task.id,
        task.state.label(),
        task.attempts,
        task.title
    )
}

fn print_run_details(run: &lumen_orchestration::Run, as_json: bool) -> Result<(), CliError> {
    if as_json {
        print_json(&json!(run))?;
        return Ok(());
    }
    println!("{}", run_line(run));
    for task in &run.tasks {
        println!("{}", task_line(task));
        if let Some(error) = &task.error {
            println!("      error: {error}");
        }
        if let Some(summary) = &task.summary {
            println!("      summary: {}", one_line(summary, 120));
        }
        for gate in &task.gates {
            let GateSpec::Spec(spec) = gate else {
                continue;
            };
            for (number, criterion) in spec.numbered() {
                let verdict = task.judgement(number).map_or_else(
                    || "not judged".to_owned(),
                    |result| {
                        let word = if result.passed { "passed" } else { "failed" };
                        format!("{word} ({})", result.by.label())
                    },
                );
                println!(
                    "      {number}. {verdict}: {}",
                    one_line(&criterion.text, 120)
                );
            }
        }
        if task.waits_for_person() {
            println!(
                "      waiting for approval: lumen orchestrate gate --run {} --task {} --approve",
                run.meta.id, task.id
            );
        }
    }
    let unread = run.messages.iter().filter(|message| !message.read).count();
    if !run.messages.is_empty() {
        println!("  messages: {} ({} unread)", run.messages.len(), unread);
    }
    Ok(())
}

fn cmd_status(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--run"], &["--json"])?;
    let live_params = match args.value("--run") {
        Some(id) => json!({ "run": id }),
        None => json!({}),
    };
    if let Some(value) = live(dir, "orchestration.status", live_params)? {
        let run = live_run(value)?;
        print_run_details(&run, args.json())?;
        return Ok(0);
    }
    let mut orchestrator = Orchestrator::open(dir);
    let run_id = resolve_run_id(&orchestrator, args.value("--run"))?;
    orchestrator.poll(&run_id).map_err(runtime)?;
    let run = orchestrator.run(&run_id).map_err(runtime)?;
    print_run_details(&run, args.json())?;
    Ok(0)
}

fn one_line(text: &str, max: usize) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() <= max {
        joined
    } else {
        let mut out: String = joined.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn resolve_run_id(orchestrator: &Orchestrator, flag: Option<&str>) -> Result<String, CliError> {
    match flag {
        Some(id) => Ok(id.to_owned()),
        None => orchestrator
            .store()
            .latest_run_id()
            .map_err(runtime)?
            .ok_or_else(|| runtime("no orchestration runs yet")),
    }
}

fn cmd_tick(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(
        rest,
        &["--run", "--timeout", "--poll-ms"],
        &["--json", "--wait"],
    )?;
    let timeout = parse_u64(args.value("--timeout"), 0, "--timeout")?;
    let poll = parse_u64(args.value("--poll-ms"), 40, "--poll-ms")?;
    let requested_run = args.value("--run").map(str::to_owned);
    let live_run_result = if args.switch("--wait") {
        let run_id = match requested_run.clone() {
            Some(id) => Some(id),
            None => match live(dir, "orchestration.status", json!({}))? {
                Some(value) => Some(live_run(value)?.meta.id),
                None => None,
            },
        };
        match run_id {
            Some(id) => Some(drive_live(dir, &id, timeout, poll, false)?),
            None => None,
        }
    } else {
        let mut params = json!({});
        if let Some(id) = &requested_run {
            params["run"] = json!(id);
        }
        match live(dir, "orchestration.tick", params)? {
            Some(value) => Some(live_run(value.get("run").cloned().unwrap_or(value))?),
            None => None,
        }
    };
    let run = if let Some(run) = live_run_result {
        run
    } else {
        let mut orchestrator = Orchestrator::open(dir);
        let run_id = resolve_run_id(&orchestrator, requested_run.as_deref())?;
        if args.switch("--wait") {
            orchestrator
                .drive(&run_id, timeout, poll, false)
                .map_err(runtime)?
        } else {
            orchestrator.tick(&run_id).map_err(runtime)?.run
        }
    };
    if args.json() {
        print_json(&json!(run))?;
    } else {
        println!("{}", run_line(&run));
        for task in &run.tasks {
            println!("{}", task_line(task));
        }
    }
    Ok(if run.state == RunState::Failed { 1 } else { 0 })
}

fn cmd_send(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let valued = [
        "--run",
        "--from",
        "--to",
        "--subject",
        "--body",
        "--kind",
        "--task",
    ];
    let args = Args::parse(rest, &valued, &["--json"])?;
    let from = args.value("--from").unwrap_or("coordinator").to_owned();
    let to = args.required("--to")?.to_owned();
    let mut live_params = json!({
        "from": from,
        "to": to,
        "kind": args.value("--kind").unwrap_or("status"),
        "subject": args.value("--subject").unwrap_or(""),
        "body": args.value("--body").unwrap_or(""),
    });
    if let Some(run) = args.value("--run") {
        live_params["run"] = json!(run);
    }
    if let Some(task) = args.value("--task") {
        live_params["task"] = json!(task);
    }
    if let Some(value) = live(dir, "orchestration.send", live_params)? {
        let message: lumen_orchestration::Message =
            serde_json::from_value(value).map_err(|err| runtime(err.to_string()))?;
        if args.json() {
            print_json(&json!(message))?;
        } else {
            println!(
                "{}  {} -> {}  {}",
                message.id, message.from, message.to, message.subject
            );
        }
        return Ok(0);
    }
    let mut orchestrator = Orchestrator::open(dir);
    let run_id = resolve_run_id(&orchestrator, args.value("--run"))?;
    let kind = MessageKind::parse(args.value("--kind").unwrap_or("status"));
    let message = orchestrator
        .send(
            &run_id,
            &from,
            &to,
            kind,
            args.value("--subject").unwrap_or(""),
            args.value("--body").unwrap_or(""),
            args.value("--task"),
        )
        .map_err(runtime)?;
    if args.json() {
        print_json(&json!(message))?;
    } else {
        println!(
            "{}  {} -> {}  {}",
            message.id, message.from, message.to, message.subject
        );
    }
    Ok(0)
}

fn cmd_inbox(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--run", "--agent", "--to"], &["--json", "--peek"])?;
    let agent = args
        .value("--agent")
        .or_else(|| args.value("--to"))
        .ok_or_else(|| invalid("--agent is required"))?;
    let mut live_params = json!({
        "agent": agent,
        "peek": args.switch("--peek"),
    });
    if let Some(run) = args.value("--run") {
        live_params["run"] = json!(run);
    }
    if let Some(value) = live(dir, "orchestration.inbox", live_params)? {
        let messages: Vec<lumen_orchestration::Message> =
            serde_json::from_value(value.get("messages").cloned().unwrap_or(Value::Null))
                .map_err(|err| runtime(err.to_string()))?;
        print_messages(&messages, args.json())?;
        return Ok(0);
    }
    let mut orchestrator = Orchestrator::open(dir);
    let run_id = resolve_run_id(&orchestrator, args.value("--run"))?;
    let messages = orchestrator
        .inbox(&run_id, agent, args.switch("--peek"))
        .map_err(runtime)?;
    print_messages(&messages, args.json())?;
    Ok(0)
}

fn print_messages(
    messages: &[lumen_orchestration::Message],
    as_json: bool,
) -> Result<(), CliError> {
    if as_json {
        print_json(&json!(messages))?;
        return Ok(());
    }
    for message in messages {
        println!(
            "{}  {} [{}] {} -> {}: {}",
            message.id,
            message.created_at,
            message.kind.label(),
            message.from,
            message.to,
            if message.subject.is_empty() {
                message.body.as_str()
            } else {
                message.subject.as_str()
            }
        );
        if !message.subject.is_empty() && !message.body.is_empty() {
            println!("    {}", one_line(&message.body, 200));
        }
    }
    Ok(())
}

fn cmd_done(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(
        rest,
        &["--run", "--task", "--status", "--summary", "--body"],
        &["--json"],
    )?;
    let task = args.required("--task")?;
    let status = args.value("--status").unwrap_or("ok");
    let ok = !matches!(
        status.trim().to_ascii_lowercase().as_str(),
        "failed" | "fail" | "error"
    );
    let summary = args.value("--summary").or_else(|| args.value("--body"));
    let mut live_params = json!({ "task": task, "status": status });
    if let Some(run) = args.value("--run") {
        live_params["run"] = json!(run);
    }
    if let Some(summary) = summary {
        live_params["summary"] = json!(summary);
    }
    if let Some(value) = live(dir, "orchestration.done", live_params)? {
        let run = live_run(value)?;
        if args.json() {
            print_json(&json!(run))?;
        } else {
            println!("{}", run_line(&run));
        }
        return Ok(if run.state == RunState::Failed { 1 } else { 0 });
    }
    let run_id = resolve_run_id(&Orchestrator::open(dir), args.value("--run"))?;
    let mut orchestrator = Orchestrator::open(dir);
    let run = orchestrator
        .mark_done(&run_id, task, ok, summary)
        .map_err(runtime)?;
    if args.json() {
        print_json(&json!(run))?;
    } else {
        println!("{}", run_line(&run));
    }
    Ok(if run.state == RunState::Failed { 1 } else { 0 })
}

fn cmd_gate(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(
        rest,
        &["--run", "--task", "--note"],
        &["--json", "--approve", "--reject"],
    )?;
    let task = args.required("--task")?;
    let approved = if args.switch("--reject") {
        false
    } else if args.switch("--approve") {
        true
    } else {
        return Err(invalid("pass --approve or --reject"));
    };
    // An agent of the run never approves its own work.
    let role = lumen_common::proc::login_env::var("LUMEN_ORCHESTRATION_ROLE").unwrap_or_default();
    if approved && matches!(role.as_str(), "worker" | "reviewer") {
        return Err(invalid(format!(
            "a {role} cannot approve a gate; a person or the coordinator answers it"
        )));
    }
    let mut live_params = json!({ "task": task, "approved": approved });
    if let Some(run) = args.value("--run") {
        live_params["run"] = json!(run);
    }
    if let Some(note) = args.value("--note") {
        live_params["note"] = json!(note);
    }
    if let Some(value) = live(dir, "orchestration.gate", live_params)? {
        let run = live_run(value)?;
        if args.json() {
            print_json(&json!(run))?;
        } else {
            println!("{}", run_line(&run));
        }
        return Ok(if run.state == RunState::Failed { 1 } else { 0 });
    }
    let run_id = resolve_run_id(&Orchestrator::open(dir), args.value("--run"))?;
    let mut orchestrator = Orchestrator::open(dir);
    let run = orchestrator
        .gate_decision(&run_id, task, approved, args.value("--note"))
        .map_err(runtime)?;
    if args.json() {
        print_json(&json!(run))?;
    } else {
        println!("{}", run_line(&run));
    }
    Ok(if run.state == RunState::Failed { 1 } else { 0 })
}

fn permission_line(request: &PermissionRequest) -> String {
    let answer = match request.status {
        PermissionStatus::Pending => String::new(),
        status => {
            let by = request.decided_by.map_or("?", Decider::label);
            if request.decision_reason.is_empty() {
                format!(" {} by {by}", status.label())
            } else {
                format!(" {} by {by}: {}", status.label(), request.decision_reason)
            }
        }
    };
    format!(
        "{}  {}  {}  [{}]{answer}",
        request.id,
        request.task_id,
        request.action,
        request.status.label()
    )
}

/// `lumen orchestrate permission <request|allow|deny|list|status>`.
///
/// A worker asks with `request` (task defaults to `$LUMEN_ORCHESTRATION_TASK_ID`; `--wait <secs>`
/// polls for the answer and exits 0 when allowed, 1 when denied, 2 on timeout). `allow` and `deny`
/// answer as the coordinator, which the "coordinators approve worker permissions" setting must
/// allow and which needs `--reason`; `--user` answers as the user. The first answer counts.
fn cmd_permission(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let Some(verb) = rest.first().map(String::as_str) else {
        return Err(invalid(
            "usage: lumen orchestrate permission <request|allow|deny|list|status> [options]",
        ));
    };
    let args = Args::parse(
        &rest[1..],
        &["--run", "--task", "--action", "--reason", "--id", "--wait"],
        &["--json", "--user"],
    )?;
    let mut orchestrator = Orchestrator::open(dir);
    let env_run = lumen_common::proc::login_env::var("LUMEN_ORCHESTRATION_RUN_ID").ok();
    let run_id = match args.value("--run").or(env_run.as_deref()) {
        Some(id) => id.to_owned(),
        None => resolve_run_id(&orchestrator, None)?,
    };
    let print = |request: &PermissionRequest| -> Result<(), CliError> {
        if args.json() {
            print_json(&json!(request))
        } else {
            println!("{}", permission_line(request));
            Ok(())
        }
    };
    match verb {
        "request" => {
            let env_task = lumen_common::proc::login_env::var("LUMEN_ORCHESTRATION_TASK_ID").ok();
            let task = args
                .value("--task")
                .or(env_task.as_deref())
                .ok_or_else(|| invalid("permission request needs --task"))?;
            let action = args.required("--action")?;
            let reason = args.value("--reason").unwrap_or("");
            let wait = parse_u64(args.value("--wait"), 0, "--wait")?;
            // While this waits, a kill leaves the request marked as abandoned.
            let (request, waiter) = if wait == 0 {
                let request = orchestrator
                    .request_permission(&run_id, task, action, reason)
                    .map_err(runtime)?;
                (request, None)
            } else {
                let (request, waiter) = orchestrator
                    .request_permission_and_wait(&run_id, task, action, reason)
                    .map_err(runtime)?;
                (request, Some(waiter))
            };
            print(&request)?;
            let Some(waiter) = waiter else {
                return Ok(0);
            };
            let deadline = Instant::now() + Duration::from_secs(wait);
            loop {
                let current = orchestrator
                    .permission(&run_id, &request.id)
                    .map_err(runtime)?;
                match current.status {
                    PermissionStatus::Allowed => {
                        print(&current)?;
                        return Ok(0);
                    }
                    PermissionStatus::Denied => {
                        print(&current)?;
                        return Ok(1);
                    }
                    PermissionStatus::Pending => {}
                }
                if Instant::now() >= deadline {
                    // The worker may ask for the answer later with `status`.
                    waiter.give_up();
                    return Ok(2);
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        "allow" | "deny" => {
            let by = if args.switch("--user") {
                Decider::User
            } else {
                Decider::Coordinator
            };
            let request = orchestrator
                .decide_permission(
                    &run_id,
                    args.required("--id")?,
                    verb == "allow",
                    by,
                    args.value("--reason").unwrap_or(""),
                )
                .map_err(runtime)?;
            print(&request)?;
            Ok(0)
        }
        "status" => {
            let request = orchestrator
                .permission(&run_id, args.required("--id")?)
                .map_err(runtime)?;
            print(&request)?;
            Ok(match request.status {
                PermissionStatus::Allowed => 0,
                PermissionStatus::Denied => 1,
                PermissionStatus::Pending => 2,
            })
        }
        "list" => {
            let run = orchestrator.run(&run_id).map_err(runtime)?;
            if args.json() {
                print_json(&json!(run.permissions))?;
            } else if run.permissions.is_empty() {
                println!("no permission requests");
            } else {
                for request in &run.permissions {
                    println!("{}", permission_line(request));
                }
            }
            Ok(0)
        }
        other => Err(invalid(format!(
            "unknown permission command '{other}'. usage: lumen orchestrate permission <request|allow|deny|list|status>"
        ))),
    }
}

fn cmd_cancel(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--run", "--task"], &["--json"])?;
    let mut live_params = json!({});
    if let Some(run) = args.value("--run") {
        live_params["run"] = json!(run);
    }
    if let Some(task) = args.value("--task") {
        live_params["task"] = json!(task);
    }
    if let Some(value) = live(dir, "orchestration.cancel", live_params)? {
        let run = live_run(value)?;
        if args.json() {
            print_json(&json!(run))?;
        } else {
            println!("{}", run_line(&run));
        }
        return Ok(0);
    }
    let run_id = resolve_run_id(&Orchestrator::open(dir), args.value("--run"))?;
    let mut orchestrator = Orchestrator::open(dir);
    let run = orchestrator
        .cancel(&run_id, args.value("--task"))
        .map_err(runtime)?;
    if args.json() {
        print_json(&json!(run))?;
    } else {
        println!("{}", run_line(&run));
    }
    Ok(0)
}

fn cmd_retry(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--run", "--task"], &["--json"])?;
    let task = args.required("--task")?;
    let mut live_params = json!({ "task": task });
    if let Some(run) = args.value("--run") {
        live_params["run"] = json!(run);
    }
    let run = if let Some(value) = live(dir, "orchestration.retry", live_params)? {
        live_run(value)?
    } else {
        let mut orchestrator = Orchestrator::open(dir);
        let run_id = resolve_run_id(&orchestrator, args.value("--run"))?;
        orchestrator.retry(&run_id, task).map_err(runtime)?
    };
    if args.json() {
        print_json(&json!(run))?;
    } else {
        println!("{}", run_line(&run));
    }
    Ok(0)
}

fn cmd_recover(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(
        rest,
        &["--run", "--timeout", "--poll-ms"],
        &["--json", "--drive"],
    )?;
    let timeout = parse_u64(args.value("--timeout"), 0, "--timeout")?;
    let poll = parse_u64(args.value("--poll-ms"), 40, "--poll-ms")?;
    let mut live_params = json!({});
    if let Some(run) = args.value("--run") {
        live_params["run"] = json!(run);
    }
    if let Some(value) = live(dir, "orchestration.recover", live_params)? {
        let run = live_run(value.get("run").cloned().unwrap_or(Value::Null))?;
        let requeued: Vec<String> =
            serde_json::from_value(value.get("requeued").cloned().unwrap_or(Value::Null))
                .map_err(runtime)?;
        let run_id = run.meta.id.clone();
        if args.switch("--drive") {
            let run = drive_live(dir, &run_id, timeout, poll, false)?;
            if args.json() {
                print_json(&json!({"requeued": requeued, "run": run}))?;
            } else {
                println!("requeued: {}", requeued.join(", "));
                println!("{}", run_line(&run));
            }
            return Ok(0);
        }
        if args.json() {
            print_json(&json!({"run": run_id, "requeued": requeued}))?;
        } else {
            println!("requeued: {}", requeued.join(", "));
        }
        return Ok(0);
    }
    let mut orchestrator = Orchestrator::open(dir);
    let run_id = resolve_run_id(&orchestrator, args.value("--run"))?;
    let requeued = orchestrator.recover(&run_id).map_err(runtime)?;
    if args.switch("--drive") {
        let timeout = parse_u64(args.value("--timeout"), 0, "--timeout")?;
        let poll = parse_u64(args.value("--poll-ms"), 40, "--poll-ms")?;
        let run = orchestrator
            .drive(&run_id, timeout, poll, false)
            .map_err(runtime)?;
        if args.json() {
            print_json(&json!({"requeued": requeued, "run": run}))?;
        } else {
            println!("requeued: {}", requeued.join(", "));
            println!("{}", run_line(&run));
        }
        return Ok(0);
    }
    if args.json() {
        print_json(&json!({"run": run_id, "requeued": requeued}))?;
    } else {
        println!("requeued: {}", requeued.join(", "));
    }
    Ok(0)
}

fn cmd_wait(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--run", "--timeout", "--poll-ms"], &["--json"])?;
    let timeout = parse_u64(args.value("--timeout"), 900, "--timeout")?;
    let poll = parse_u64(args.value("--poll-ms"), 50, "--poll-ms")?;
    if let Some(run) = wait_live(dir, args.value("--run"), timeout, poll)? {
        if args.json() {
            print_json(&json!(run))?;
        } else {
            println!("{}", run_line(&run));
            for task in &run.tasks {
                println!("{}", task_line(task));
            }
        }
        return Ok(if run.state == RunState::Failed { 1 } else { 0 });
    }
    let orchestrator = Orchestrator::open(dir);
    let run_id = resolve_run_id(&orchestrator, args.value("--run"))?;
    let run = orchestrator.wait(&run_id, timeout, poll).map_err(runtime)?;
    if args.json() {
        print_json(&json!(run))?;
    } else {
        println!("{}", run_line(&run));
        for task in &run.tasks {
            println!("{}", task_line(task));
        }
    }
    Ok(if run.state == RunState::Failed { 1 } else { 0 })
}

fn cmd_config(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let valued = [
        "--concurrency",
        "--retries",
        "--timeout",
        "--coordinator-agent",
        "--coordinator-args",
        "--worker-agent",
        "--worker-args",
        "--reviewer-agent",
        "--reviewer-args",
        "--worker-kind",
        "--reviewer-kind",
        "--coordinator-prompt",
        "--prompt-file",
        "--tests-gate",
        "--review-gate",
        "--test-command",
        "--max-depth",
        "--auto-release",
        "--coordinator-approvals",
    ];
    let args = Args::parse(rest, &valued, &["--json", "--reset"])?;
    let store = Store::new(dir);
    let live_config = live(dir, "orchestration.config", json!({}))?;
    let app_live = live_config.is_some();
    let mut config = match live_config {
        Some(value) => serde_json::from_value::<OrchestrationConfig>(value)
            .map_err(|err| runtime(err.to_string()))?,
        None => store.load_config(),
    };
    if args.switch("--reset") {
        config = OrchestrationConfig::default();
    }
    if let Some(raw) = args.value("--concurrency") {
        config.max_concurrent = raw
            .parse::<u32>()
            .map_err(|_| invalid("--concurrency needs a number"))?;
    }
    if let Some(raw) = args.value("--retries") {
        config.max_retries = raw
            .parse::<u32>()
            .map_err(|_| invalid("--retries needs a number"))?;
    }
    if let Some(raw) = args.value("--timeout") {
        config.timeout_secs = raw
            .parse::<u64>()
            .map_err(|_| invalid("--timeout needs seconds"))?;
    }
    if let Some(raw) = args.value("--max-depth") {
        config.max_worker_depth = raw
            .parse::<u32>()
            .map_err(|_| invalid("--max-depth needs a number"))?;
    }
    if let Some(raw) = args.value("--tests-gate") {
        config.default_tests_gate = parse_on_off(raw, "--tests-gate")?;
    }
    if let Some(raw) = args.value("--review-gate") {
        config.default_review_gate = parse_on_off(raw, "--review-gate")?;
    }
    if let Some(raw) = args.value("--auto-release") {
        config.worker_auto_release = parse_on_off(raw, "--auto-release")?;
    }
    if let Some(raw) = args.value("--coordinator-approvals") {
        config.coordinator_approvals = parse_on_off(raw, "--coordinator-approvals")?;
    }
    if let Some(raw) = args.value("--test-command") {
        let command: Vec<String> = raw.split_whitespace().map(str::to_owned).collect();
        if command.is_empty() {
            return Err(invalid("--test-command needs a command"));
        }
        config.test_command = command;
    }
    if let Some(program) = args.value("--coordinator-agent") {
        config.coordinator_agent = agent_config(program, args.value("--coordinator-args"));
    }
    if let Some(program) = args.value("--worker-agent") {
        config.worker_agent = agent_config(program, args.value("--worker-args"));
    }
    if let Some(program) = args.value("--reviewer-agent") {
        config.reviewer_agent = agent_config(program, args.value("--reviewer-args"));
    }
    if let Some(raw) = args.value("--worker-kind") {
        config.worker_kind = parse_kind(raw, "--worker-kind")?;
    }
    if let Some(raw) = args.value("--reviewer-kind") {
        config.reviewer_kind = parse_kind(raw, "--reviewer-kind")?;
    }
    if let Some(file) = args.value("--prompt-file") {
        config.coordinator_prompt = std::fs::read_to_string(file)
            .map_err(|err| runtime(format!("cannot read {file}: {err}")))?
            .trim()
            .to_owned();
    }
    if let Some(prompt) = args.value("--coordinator-prompt") {
        config.coordinator_prompt = prompt.to_owned();
    }
    let changed = !args.values.is_empty() || args.switch("--reset");
    if changed {
        if app_live {
            if let Some(value) = live(dir, "orchestration.configure", json!({ "config": config }))?
            {
                config = serde_json::from_value::<OrchestrationConfig>(value)
                    .map_err(|err| runtime(err.to_string()))?;
            } else {
                store.save_config(&config).map_err(runtime)?;
            }
        } else {
            store.save_config(&config).map_err(runtime)?;
        }
    }
    if args.json() {
        print_json(&json!(config))?;
    } else {
        println!("concurrency: {}", config.max_concurrent);
        println!("retries: {}", config.max_retries);
        println!("timeout: {}s", config.timeout_secs);
        println!("worker depth: {}", config.max_worker_depth);
        println!(
            "tests gate: {} ({})",
            if config.default_tests_gate {
                "on"
            } else {
                "off"
            },
            config.test_command.join(" ")
        );
        println!(
            "review gate: {}",
            if config.default_review_gate {
                "on"
            } else {
                "off"
            }
        );
        println!(
            "auto release: {}",
            if config.worker_auto_release {
                "on"
            } else {
                "off"
            }
        );
        println!(
            "coordinator approvals: {}",
            if config.coordinator_approvals {
                "on"
            } else {
                "off"
            }
        );
        println!(
            "coordinator agent: {}",
            agent_line(&config.coordinator_agent)
        );
        println!(
            "worker agent: {} ({})",
            agent_line(&config.worker_agent),
            config.worker_kind.label()
        );
        println!(
            "reviewer agent: {} ({})",
            agent_line(&config.reviewer_agent),
            config.reviewer_kind.label()
        );
        println!("coordinator prompt: {}", config.coordinator_prompt);
    }
    Ok(0)
}

fn parse_on_off(raw: &str, flag: &str) -> Result<bool, CliError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "yes" => Ok(true),
        "off" | "false" | "0" | "no" => Ok(false),
        _ => Err(invalid(format!("{flag} needs on or off"))),
    }
}

fn parse_kind(raw: &str, flag: &str) -> Result<AgentKind, CliError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "command" => Ok(AgentKind::Command),
        "provider" => Ok(AgentKind::Provider),
        _ => Err(invalid(format!("{flag} needs command or provider"))),
    }
}

fn agent_config(program: &str, args: Option<&str>) -> AgentConfig {
    let args = args
        .map(|raw| raw.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();
    AgentConfig {
        program: program.to_owned(),
        args,
    }
}

fn agent_line(agent: &AgentConfig) -> String {
    if agent.args.is_empty() {
        agent.program.clone()
    } else {
        format!("{} {}", agent.program, agent.args.join(" "))
    }
}

fn cmd_serve(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--bind", "--port"], &["--json"])?;
    let bind = args.value("--bind").unwrap_or("127.0.0.1");
    let port = match args.value("--port") {
        Some(raw) => raw
            .parse::<u16>()
            .map_err(|_| invalid("--port needs a number"))?,
        None => 47_823,
    };
    let handle = server::start_server(dir, bind, port).map_err(runtime)?;
    let endpoint = lumen_orchestration::ApiEndpoint {
        url: handle.url(),
        token: handle.token.clone(),
    };
    if args.json() {
        print_json(&json!(endpoint))?;
    } else {
        println!("orchestration API listening on {}", handle.url());
        println!(
            "token written to {}",
            Store::new(dir).root().join("api.json").display()
        );
    }
    let _ = std::io::stdout().flush();
    // Serve until a termination signal; the endpoint file stays while this process runs and is
    // removed on the way out.
    lumen_core::shutdown::install();
    while !lumen_core::shutdown::requested() {
        std::thread::sleep(Duration::from_millis(200));
    }
    handle.shutdown();
    Ok(0)
}

fn cmd_api(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &[], &["--json"])?;
    let store = Store::new(dir);
    let endpoint = store
        .read_api_endpoint()
        .ok_or_else(|| runtime("no orchestration API is running"))?;
    if args.json() {
        print_json(&json!(endpoint))?;
    } else {
        println!("{}", endpoint.url);
        println!("token: {}", endpoint.token);
    }
    Ok(0)
}

fn cmd_mcp(dir: &Path) -> Result<i32, CliError> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    mcp::serve(dir, stdin.lock(), &mut out).map_err(|err| runtime(format!("mcp: {err}")))?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::start_repo;

    #[test]
    fn a_run_names_the_shells_repository_not_the_apps_folder() {
        let dir = lumen_common::testutil::temp_dir("orchestrate-repo");
        let root = lumen_common::paths::canonicalize(&dir).expect("root");
        assert_eq!(
            start_repo(None, &root.join("missing")),
            None,
            "nothing to look in"
        );
        assert_eq!(
            start_repo(Some("project"), &root),
            Some(root.join("project")),
            "a relative --repo is relative to this shell"
        );
        let status = lumen_common::proc::command("git")
            .args(["init", "-q"])
            .current_dir(&root)
            .status()
            .expect("git");
        assert!(status.success());
        let inside = root.join("src");
        std::fs::create_dir(&inside).expect("folder");
        let found = start_repo(None, &inside).expect("repository");
        assert_eq!(
            lumen_common::paths::canonicalize(&found).expect("canonical"),
            root
        );
    }
}
