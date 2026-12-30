//! Gates and permissions.

use super::*;

pub(crate) fn cmd_gate(rest: &[String], dir: &Path) -> Result<i32, CliError> {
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
    let target = resolve_run_id(&Orchestrator::open(dir), args.value("--run"))?;
    let terminal = permit_approval(dir, Some(&target), Action::Judge { task }, false)?;
    let note = if terminal {
        Some(from_terminal(args.value("--note")))
    } else {
        args.value("--note").map(str::to_owned)
    };
    let mut live_params = json!({ "task": task, "approved": approved });
    if let Some(run) = args.value("--run") {
        live_params["run"] = json!(run);
    }
    if let Some(note) = &note {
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
        .gate_decision(&run_id, task, approved, note.as_deref())
        .map_err(runtime)?;
    if args.json() {
        print_json(&json!(run))?;
    } else {
        println!("{}", run_line(&run));
    }
    Ok(if run.state == RunState::Failed { 1 } else { 0 })
}

pub(crate) fn permission_line(request: &PermissionRequest) -> String {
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
pub(crate) fn cmd_permission(rest: &[String], dir: &Path) -> Result<i32, CliError> {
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
            permit(dir, Some(&run_id), Action::AskPermission { task })?;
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
            // `--user` claims a person's answer, which only a terminal can stand for here.
            let terminal = permit_approval(
                dir,
                Some(&run_id),
                Action::DecidePermission,
                by == Decider::User,
            )?;
            let reason = if terminal {
                from_terminal(args.value("--reason"))
            } else {
                args.value("--reason").unwrap_or("").to_owned()
            };
            let request = orchestrator
                .decide_permission(
                    &run_id,
                    args.required("--id")?,
                    verb == "allow",
                    by,
                    &reason,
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
