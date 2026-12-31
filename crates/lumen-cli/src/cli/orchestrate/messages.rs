//! `send`, `inbox` and `done`.

use lumen_orchestration::Outgoing;

use super::*;

pub(crate) fn cmd_send(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let valued = [
        "--run",
        "--from",
        "--to",
        "--subject",
        "--body",
        "--kind",
        "--task",
        "--reply-to",
        "--key",
    ];
    let args = Args::parse(rest, &valued, &["--json"])?;
    let from = args.value("--from").unwrap_or("coordinator").to_owned();
    let to = args.required("--to")?.to_owned();
    let target = resolve_run_id(&Orchestrator::open(dir), args.value("--run"))?;
    permit(dir, Some(&target), Action::Send { from: &from })?;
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
    if let Some(id) = args.value("--reply-to") {
        live_params["reply_to"] = json!(id);
    }
    if let Some(key) = args.value("--key") {
        live_params["key"] = json!(key);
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
    let mail = Outgoing {
        from: &from,
        to: &to,
        kind,
        subject: args.value("--subject").unwrap_or(""),
        body: args.value("--body").unwrap_or(""),
        task_id: args.value("--task"),
        reply_to: args.value("--reply-to"),
        key: args.value("--key"),
    };
    let message = orchestrator.post(&run_id, mail).map_err(runtime)?;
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

pub(crate) fn cmd_inbox(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--run", "--agent", "--to"], &["--json", "--peek"])?;
    let agent = args
        .value("--agent")
        .or_else(|| args.value("--to"))
        .ok_or_else(|| invalid("--agent is required"))?;
    let target = resolve_run_id(&Orchestrator::open(dir), args.value("--run"))?;
    permit(dir, Some(&target), Action::ReadInbox { agent })?;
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

pub(crate) fn print_messages(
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

pub(crate) fn cmd_done(rest: &[String], dir: &Path) -> Result<i32, CliError> {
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
    let target = resolve_run_id(&Orchestrator::open(dir), args.value("--run"))?;
    permit(dir, Some(&target), Action::Report { task })?;
    let dispatch = own_dispatch(args.value("--run"), task);
    let mut live_params = json!({ "task": task, "status": status });
    if let Some(dispatch) = &dispatch {
        live_params["dispatch"] = json!(dispatch);
    }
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
    let (mut run, next) = orchestrator
        .record_done_from(&run_id, task, dispatch.as_deref(), ok, summary)
        .map_err(runtime)?;
    if let Some(next) = next {
        // With no driver the owed gates run here; otherwise the driver runs them.
        end_on_signal(dir);
        let resumed = orchestrator.resume(next);
        if interrupted(dir) {
            return Ok(INTERRUPTED);
        }
        match resumed {
            Ok(resumed) => run = resumed,
            // The report stands; nothing is started until the folder is reviewed.
            Err(err @ lumen_orchestration::OrchestrationError::Untrusted(_)) => {
                eprintln!("{err}");
            }
            Err(err) => return Err(runtime(err)),
        }
    }
    if args.json() {
        print_json(&json!(run))?;
    } else {
        println!("{}", run_line(&run));
    }
    Ok(if run.state == RunState::Failed { 1 } else { 0 })
}

/// The dispatch of the agent that runs this command, when it reports on its own task.
fn own_dispatch(run: Option<&str>, task: &str) -> Option<String> {
    let env = |name| lumen_common::proc::login_env::var(name).ok();
    let own_run = run.is_none_or(|run| env("LUMEN_ORCHESTRATION_RUN_ID").as_deref() == Some(run));
    let own_task = env("LUMEN_ORCHESTRATION_TASK_ID").as_deref() == Some(task);
    env("LUMEN_ORCHESTRATION_DISPATCH_ID").filter(|_| own_run && own_task)
}
