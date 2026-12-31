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
use lumen_orchestration::actor::{Action, Actor};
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

pub(crate) mod actor;
mod args;
mod config;
mod gate;
mod messages;
mod plan_commands;
mod recover;
mod run;
mod signals;
mod trust;
use self::actor::{from_terminal, permit, permit_approval, permit_settings};
use self::args::{Args, data_dir_of, invalid, runtime};
use self::config::{cmd_api, cmd_budget, cmd_config, cmd_mcp, cmd_serve};
use self::gate::{cmd_gate, cmd_permission};
use self::messages::{cmd_done, cmd_inbox, cmd_send};
use self::recover::{cmd_cancel, cmd_recover, cmd_retry, cmd_wait};
pub(crate) use self::run::run_orchestrate;
use self::run::{drive_live, live, live_run, parse_u64, print_json, wait_live};
use self::signals::{INTERRUPTED, end_on_signal, interrupted};
use self::trust::cmd_trust;

const USAGE: &str = "usage: lumen orchestrate <start|run|add-task|list|status|tick|send|inbox|done|gate|permission|cancel|retry|recover|wait|config|budget|trust|serve|api|mcp> [options]";

/// The repository a new run works in: `--repo` (relative to this shell), else the Git checkout
/// around the shell's folder. `None` outside a repository.
fn start_repo(explicit: Option<&str>, cwd: &Path) -> Option<PathBuf> {
    match explicit {
        Some(path) => Some(cwd.join(path)),
        None => lumen_workspace::worktree_scan::repo_root(cwd).ok(),
    }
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
        if let Some(result) = &task.result {
            println!(
                "  result: {} files, commit {}",
                result.file_count,
                result.commit.get(..12).unwrap_or(&result.commit)
            );
            if result.tests_prove_nothing {
                println!("  warning: the new tests also pass without the change");
            }
            for (what, list) in [
                ("conflicts with the base in", &result.conflicts_with_base),
                ("conflicts with the result of", &result.conflicts_with),
                ("conflicts not known for", &result.conflicts_unknown),
            ] {
                if !list.is_empty() {
                    println!("  warning: {what} {}", list.join(", "));
                }
            }
            if let Some(why) = result.holds() {
                println!(
                    "  held: {why}; accept with: lumen orchestrate gate --run {} --task {} --approve",
                    run.meta.id, task.id
                );
            } else if task.state == lumen_orchestration::model::TaskState::Passed
                && result.commit != result.start
            {
                println!("  take it with: git merge --squash {}", task.branch);
            }
        }
        if task.waits_for_person() {
            println!(
                "      waiting for approval: lumen orchestrate gate --run {} --task {} --approve",
                run.meta.id, task.id
            );
        }
    }
    if run.state != RunState::Running
        && let Some(all) =
            lumen_orchestration::combined_preview(run).map_err(|err| runtime(err.to_string()))?
        && all.tasks.len() > 1
    {
        let tasks = all.tasks.join(", ");
        match (&all.commit, &all.conflict) {
            (Some(commit), _) => println!(
                "  all results of {tasks}, not tested together: git merge --squash {commit}"
            ),
            (None, Some((task, files))) => println!(
                "  the result of {task} conflicts with the others in: {}",
                files.join(", ")
            ),
            (None, None) => {}
        }
    }
    let spend = run.spend();
    if spend.measured + spend.not_measured > 0 {
        println!("  cost: {}", spend.words());
    }
    if run.tasks.iter().any(|task| {
        task.dispatches
            .iter()
            .any(|dispatch| dispatch.uncapped && dispatch.finished_at.is_none())
    }) {
        println!("  budget: an agent running now takes no cap; Lumen stops after its turn");
    }
    for question in lumen_orchestration::open_questions(run) {
        println!(
            "  needs you: {} asks ({}): {}",
            question.from,
            question.id,
            one_line(&question.subject, 120)
        );
    }
    let unread = run.messages.iter().filter(|message| !message.read).count();
    if !run.messages.is_empty() {
        println!("  messages: {} ({} unread)", run.messages.len(), unread);
    }
    Ok(())
}

fn cmd_status(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--run"], &["--json"])?;
    if !args.json()
        && let Some(notice) = Store::new(dir).prompt_notice_once()
    {
        println!("note: {notice}");
    }
    let live_params = match args.value("--run") {
        Some(id) => json!({ "run": id }),
        None => json!({}),
    };
    if let Some(value) = live(dir, "orchestration.status", live_params)? {
        let run = live_run(value)?;
        print_status(&run, dir, args.json())?;
        return Ok(0);
    }
    let mut orchestrator = Orchestrator::open(dir);
    let run_id = resolve_run_id(&orchestrator, args.value("--run"))?;
    orchestrator.poll(&run_id).map_err(runtime)?;
    let run = orchestrator.run(&run_id).map_err(runtime)?;
    print_status(&run, dir, args.json())?;
    Ok(0)
}

/// The run's details and, for a person, the limits it was started with.
fn print_status(run: &lumen_orchestration::Run, dir: &Path, as_json: bool) -> Result<(), CliError> {
    print_run_details(run, as_json)?;
    if !as_json {
        let added = Store::new(dir)
            .added_budget(&run.meta.id)
            .map_err(runtime)?;
        println!("{}", limits_line(&run.meta.config, added));
    }
    Ok(())
}

fn limits_line(config: &OrchestrationConfig, added: u64) -> String {
    let budget = match config.budget_microusd.saturating_add(added) {
        0 => "off".to_owned(),
        amount => lumen_orchestration::model::usd(amount),
    };
    format!(
        "limits: {} tasks at once, {} agents on this computer, budget {budget}",
        config.max_concurrent, config.max_agents
    )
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
        &["--json", "--wait", plan_commands::ALLOW],
    )?;
    let target = match args.value("--run") {
        Some(id) => Some(id.to_owned()),
        None => Store::new(dir).latest_run_id().map_err(runtime)?,
    };
    let actor = permit(dir, target.as_deref(), Action::Drive)?;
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
        if args.switch(plan_commands::ALLOW) {
            plan_commands::allow_commands(&mut orchestrator, &run_id, &actor, true, false)?;
        }
        end_on_signal(dir);
        let stepped = if args.switch("--wait") {
            orchestrator.drive(&run_id, timeout, poll, false)
        } else {
            orchestrator.tick(&run_id).and_then(|_| {
                if orchestrator.await_worktrees(&run_id) {
                    orchestrator.tick(&run_id)?;
                }
                // This process ends with the command: collect what the tick started.
                orchestrator.settle(&run_id)
            })
        };
        if interrupted(dir) {
            return Ok(INTERRUPTED);
        }
        stepped.map_err(runtime)?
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
