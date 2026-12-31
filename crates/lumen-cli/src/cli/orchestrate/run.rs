//! Starting and driving a run.

use lumen_orchestration::actor::PROOF_VAR;

use super::*;

/// Call one IPC method when the desktop app is running; `None` when no app answers.
pub(crate) fn live(dir: &Path, method: &str, params: Value) -> Result<Option<Value>, CliError> {
    let Ok(mut client) = Client::connect(dir) else {
        return Ok(None);
    };
    let mut params = params;
    // The app answers for an agent as an agent.
    if let Ok(proof) = lumen_common::proc::login_env::var(PROOF_VAR)
        && !proof.is_empty()
    {
        params["proof"] = json!(proof);
    }
    client
        .call(method, params)
        .map(Some)
        .map_err(|err| runtime(err.to_string()))
}

pub(crate) fn live_run(value: Value) -> Result<lumen_orchestration::Run, CliError> {
    serde_json::from_value(value).map_err(|err| runtime(format!("unexpected run response: {err}")))
}

/// Drive a run on the running app until it finishes or the timeout elapses.
pub(crate) fn drive_live(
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
pub(crate) fn wait_live(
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
    // These may stay for as long as a run takes; the others only pass a message on.
    if matches!(
        verb,
        "run" | "drive" | "tick" | "dispatch" | "recover" | "wait" | "serve" | "mcp"
    ) {
        lumen_core::scratch::sweep_in_background();
    }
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
        "budget" => cmd_budget(rest, &dir),
        "trust" => cmd_trust(rest, &dir),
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

pub(crate) fn extract_data_dir(
    args: &[String],
) -> Result<(Vec<String>, Option<PathBuf>), CliError> {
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

pub(crate) fn print_json(value: &Value) -> Result<(), CliError> {
    let text = super::super::json_result(value).map_err(|err| runtime(err.to_string()))?;
    println!("{text}");
    Ok(())
}

pub(crate) fn task_spec_from_args(args: &Args) -> Result<TaskSpec, CliError> {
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

pub(crate) fn cmd_start(rest: &[String], dir: &Path, drive: bool) -> Result<i32, CliError> {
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
    let switches = ["--json", "--recover", "--no-recover", plan_commands::ALLOW];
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
            // An agent's depth is already one deeper than its run.
            parent
        }
    };
    let goal_text = if goal.trim().is_empty() {
        "Orchestrated plan".to_owned()
    } else {
        goal.to_owned()
    };
    let actor = permit(dir, None, Action::Start)?;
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
        // The app holds them: only its window can say yes.
        let held = !started.unapproved_commands().is_empty();
        let how = if plan_file.is_some() {
            "the running app cannot know the plan file is yours: look at the Lumen window and \
             approve them there"
        } else {
            "approve them in the Lumen window"
        };
        plan_commands::say_waiting(&started, how);
        let run = if drive && !held {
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
    if let Actor::Agent(agent) = &actor {
        orchestrator.nest_under(agent.clone());
        orchestrator.on_an_agents_behalf();
    }
    end_on_signal(dir);
    let started = orchestrator.start(
        &goal_text,
        repo.as_deref(),
        args.value("--base"),
        plan_file.as_deref(),
        depth,
    );
    if interrupted(dir) {
        return Ok(INTERRUPTED);
    }
    let run = started.map_err(runtime)?;
    let run_id = run.meta.id.clone();
    let allow = args.switch(plan_commands::ALLOW);
    let may_start =
        plan_commands::allow_commands(&mut orchestrator, &run_id, &actor, allow, drive)?;
    let run = if drive && may_start {
        permit(dir, Some(&run_id), Action::Drive)?;
        let timeout = parse_u64(args.value("--timeout"), 0, "--timeout")?;
        let poll = parse_u64(args.value("--poll-ms"), 40, "--poll-ms")?;
        let recover = !args.switch("--no-recover");
        let driven = orchestrator.drive(&run_id, timeout, poll, recover);
        if interrupted(dir) {
            return Ok(INTERRUPTED);
        }
        driven.map_err(runtime)?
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
    Ok(match run.state {
        RunState::Failed => 1,
        _ if drive && !may_start => 2,
        _ => 0,
    })
}

pub(crate) fn parse_u64(value: Option<&str>, default: u64, flag: &str) -> Result<u64, CliError> {
    match value {
        Some(raw) => raw
            .parse::<u64>()
            .map_err(|_| invalid(format!("{flag} needs a number"))),
        None => Ok(default),
    }
}

pub(crate) fn cmd_plan(rest: &[String]) -> Result<i32, CliError> {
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

pub(crate) fn cmd_add_task(rest: &[String], dir: &Path) -> Result<i32, CliError> {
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
    let actor = permit(dir, Some(run_id), Action::Change)?;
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
    if let Actor::Agent(agent) = actor {
        orchestrator.nest_under(agent);
        orchestrator.on_an_agents_behalf();
    }
    let task = orchestrator.add_task(run_id, spec).map_err(runtime)?;
    if args.json() {
        print_json(&json!(task))?;
    } else {
        println!("{}", task_line(&task));
    }
    Ok(0)
}
