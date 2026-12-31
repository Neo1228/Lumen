//! Cancel, retry, recover and wait.

use super::*;

/// The run a verb works on: `--run`, else the newest.
fn target(dir: &Path, flag: Option<&str>) -> Result<String, CliError> {
    resolve_run_id(&Orchestrator::open(dir), flag)
}

pub(crate) fn cmd_cancel(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--run", "--task"], &["--json"])?;
    permit(
        dir,
        Some(&target(dir, args.value("--run"))?),
        Action::Change,
    )?;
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

pub(crate) fn cmd_retry(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--run", "--task"], &["--json"])?;
    let task = args.required("--task")?;
    permit(
        dir,
        Some(&target(dir, args.value("--run"))?),
        Action::Change,
    )?;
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

pub(crate) fn cmd_recover(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(
        rest,
        &["--run", "--timeout", "--poll-ms"],
        &["--json", "--drive"],
    )?;
    let timeout = parse_u64(args.value("--timeout"), 0, "--timeout")?;
    let poll = parse_u64(args.value("--poll-ms"), 40, "--poll-ms")?;
    permit(dir, Some(&target(dir, args.value("--run"))?), Action::Drive)?;
    let mut live_params = json!({});
    if let Some(run) = args.value("--run") {
        live_params["run"] = json!(run);
    }
    if let Some(value) = live(dir, "orchestration.recover", live_params)? {
        let run = live_run(value.get("run").cloned().unwrap_or(Value::Null))?;
        let requeued: Vec<String> =
            serde_json::from_value(value.get("requeued").cloned().unwrap_or(Value::Null))
                .map_err(runtime)?;
        let run_id = run.meta.id;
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
    if requeued.is_empty() && orchestrator.store().driver_held(&run_id) && !args.json() {
        println!("live, nothing to do");
    }
    if args.switch("--drive") {
        let timeout = parse_u64(args.value("--timeout"), 0, "--timeout")?;
        let poll = parse_u64(args.value("--poll-ms"), 40, "--poll-ms")?;
        end_on_signal(dir);
        let driven = orchestrator.drive(&run_id, timeout, poll, false);
        if interrupted(dir) {
            return Ok(INTERRUPTED);
        }
        let run = driven.map_err(runtime)?;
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

pub(crate) fn cmd_wait(rest: &[String], dir: &Path) -> Result<i32, CliError> {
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
