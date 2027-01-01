//! Scriptable headless CLI: status, session listing, one-shot prompts, worktree
//! management, workspace file inspection, and desktop queue requests.
//!
//! Designed for servers/automation so Lumen can be driven without the GUI. One module per
//! subcommand: [`ask`], [`session`], [`file`], [`worktree`] (with [`git`] for the process
//! plumbing); this file routes arguments and holds the shared error formatting.

mod accounts;
mod agent;
mod approvals;
mod ask;
mod cleanup;
mod control;
#[cfg(test)]
mod control_tests;
mod devices;
mod emulator;
mod file;
mod git;
mod groups;
mod hook;
mod live;
mod mcp_proxy;
pub(crate) mod orchestrate;
mod plugin;
#[cfg(test)]
mod plugin_tests;
mod serve;
#[cfg(test)]
mod serve_tests;
mod session;
mod spec;
#[cfg(test)]
mod surface_tests;
mod task;
#[cfg(test)]
mod task_tests;
#[cfg(test)]
mod tests;
mod tools;
mod tracker;
mod uninstall;
mod worktree;

use std::path::Path;

use serde_json::{Value, json};

use crate::error::CliError;
use lumen_state::State;

pub(crate) use self::worktree::tell_plugins;

/// Run a headless subcommand (`args[0]` names it); the result is the process exit code.
pub(crate) fn run(args: &[String]) -> Result<i32, CliError> {
    // An ignored or broken administrator policy is worth a line on every command.
    if args.first().is_some_and(|command| command != "policy")
        && let Some(warning) = lumen_common::admin_policy::current().warning()
    {
        eprintln!("{warning}");
    }
    run_with_data_dir(args, None)
}

/// The state of a command that starts agents.
pub(super) fn state_with_data_dir(data_dir: Option<&Path>) -> State {
    open_state(data_dir, lumen_state::HeadlessRun::Agents)
}

fn open_state(data_dir: Option<&Path>, run: lumen_state::HeadlessRun) -> State {
    let data_dir = data_dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf);
    State::headless(data_dir, run)
}

/// `lumen mcp tools [--root DIR]`: Lumen's browser and computer tools over MCP stdio.
fn serve_tools(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let root = match args {
        [] => std::env::current_dir().map_err(|err| CliError::from(format!("cwd: {err}")))?,
        [flag, dir] if flag == "--root" => std::path::PathBuf::from(dir),
        _ => return Err("usage: lumen mcp tools [--root DIR]".into()),
    };
    let data_dir = data_dir.map_or_else(lumen_provider::lumen_data_dir, Path::to_path_buf);
    lumen_core::scratch::sweep_in_background();
    let stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    lumen_provider::serve_agent_tools(&root, &data_dir, stdin, &mut stdout)
        .map_err(|err| CliError::from(format!("mcp tools: {err}")))?;
    Ok(0)
}

fn run_with_data_dir(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    lumen_state::install_plugin_net();
    // A lone http(s) URL (tools invoking Lumen as $BROWSER) opens in the in-app browser.
    if args.len() == 1 {
        let only = args[0].as_str();
        if only.starts_with("http://") || only.starts_with("https://") {
            let rewritten = vec!["open-url".to_owned(), "--url".to_owned(), only.to_owned()];
            return run_with_data_dir(&rewritten, data_dir);
        }
    }
    let Some(command) = args.first().map(String::as_str) else {
        return Err("usage: lumen <remote|companion|serve|status|sessions|ask|worktree|file|session|orchestrate> [options], try: lumen help".into());
    };
    // `--help`/`-h` anywhere after the command (or `lumen help [path]`) prints help for that
    // command or group; an unknown path there fails with exit 1 and a suggestion.
    if command == "help" || spec::wants_help(args) {
        return run_help(command, args);
    }
    match command {
        "status" => run_status(args, data_dir),
        "doctor" => run_doctor(args, data_dir),
        "sessions" if args.get(1).map(String::as_str) == Some("show") => {
            live::run_session_show(&args[2..], data_dir)
        }
        "sessions" | "ls" => run_sessions(args, data_dir),
        "ask" | "run" | "send" => ask::run_ask(&args[1..], data_dir),
        "agent" => match args.get(1).map(String::as_str) {
            Some("hooks" | "status") | None => agent::run_agent(&args[1..], data_dir),
            _ => groups::run_group(args, data_dir),
        },
        "serve" => serve::run_serve(&args[1..], data_dir),
        "policy" => run_policy(&args[1..]),
        "completions" => {
            let [shell] = &args[1..] else {
                return Err(invalid_argument("usage: lumen completions <bash|zsh|fish>"));
            };
            print!("{}", spec::completions(shell)?);
            Ok(0)
        }
        "ipc" => control::run_ipc(&args[1..], data_dir),
        "hook" => hook::run_hook(&args[1..], data_dir),
        "workspaces" => control::run_workspaces(&args[1..], data_dir),
        "approvals" => approvals::run_approvals(&args[1..], data_dir),
        "window" => live::run_window(&args[1..], data_dir),
        "project" => groups::run_group(args, data_dir),
        "notes" => live::run_notes(&args[1..], data_dir),
        "runs" => live::run_runs(&args[1..], data_dir),
        "browser" => live::run_browser(&args[1..], data_dir),
        "quit" => live::run_quit(&args[1..], data_dir),
        "open-url" => live::run_open_url(&args[1..], data_dir),
        "open" => control::run_open(&args[1..], data_dir),
        "mcp" => match args.get(1).map(String::as_str) {
            Some("tools") => serve_tools(&args[2..], data_dir),
            Some("proxy") => mcp_proxy::run(&args[2..], data_dir),
            Some("list") => groups::run_group(args, data_dir),
            _ => control::run_mcp(&args[1..], data_dir),
        },
        "update" => control::run_update(&args[1..], data_dir),
        "uninstall" => uninstall::run(&args[1..], data_dir),
        "telemetry" => control::run_telemetry(&args[1..], data_dir),
        "crash" => control::run_crash(&args[1..], data_dir),
        "worktree" => groups::run_group(args, data_dir),
        "file" => match args.get(1).map(String::as_str) {
            Some("open") | None => file::run_file(&args[1..], data_dir),
            _ => groups::run_group(args, data_dir),
        },
        "session" => session::run_session(&args[1..], data_dir),
        "orchestrate" => orchestrate::run_orchestrate(&args[1..], data_dir),
        "plugin" => plugin::run_plugin(&args[1..], data_dir),
        "repo" | "tab" | "terminal" | "host" | "terminal-daemon" | "automations" | "bot"
        | "linear" | "jira" | "computer" | "emulator" | "skills" | "artifacts" | "account"
        | "pair" | "diagnostics" | "workspace" | "click" | "type" | "screenshot" | "snapshot"
        | "eval" | "wait" | "reload" | "forward" | "back" | "goto" | "network" | "search"
        | "ports" | "clipboard" => groups::run_group(args, data_dir),
        "--help" | "-h" => {
            print!("{}", help_text());
            Ok(0)
        }
        "version" | "--version" | "-v" | "-V" => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        _ => Err(spec::unknown_command_error(std::slice::from_ref(&args[0]))),
    }
}

/// Print the help of the command or group the words name.
fn run_help(command: &str, args: &[String]) -> Result<i32, CliError> {
    let global = ["--json", "--help", "-h", "--version", "-v", "-V"];
    let words: Vec<String> = if command == "help" {
        args[1..]
            .iter()
            .filter(|arg| !global.contains(&arg.as_str()))
            .cloned()
            .collect()
    } else {
        args.iter()
            .filter(|arg| !arg.starts_with('-'))
            .cloned()
            .collect()
    };
    let json = args.iter().any(|arg| arg == "--json");
    let (text, code) = spec::resolve_help(&words)?;
    if json {
        if code != 0 {
            return Err(spec::unknown_command_error(&words));
        }
        println!("{}", json_result(&json!({"help": text}))?);
    } else {
        print!("{text}");
    }
    Ok(code)
}

/// What outgoing HTTPS trusts and where it goes, as this process would do it.
fn run_doctor(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let json = match &args[1..] {
        [] => false,
        [flag] if flag == "--json" => true,
        _ => return Err(invalid_argument("usage: lumen doctor [--json]")),
    };
    // Loading the state applies the proxy setting.
    let _state = open_state(data_dir, lumen_state::HeadlessRun::NoAgent);
    let certificates = lumen_common::net_trust::cert_override().map_or_else(
        || "the system's certificate store".to_owned(),
        |replaced| replaced.notice(),
    );
    let proxy = lumen_common::net_proxy::describe();
    if json {
        let value = json!({"certificates": certificates, "proxy": proxy});
        println!("{}", json_result(&value)?);
    } else {
        println!("certificates: {certificates}\nproxy: {proxy}");
    }
    Ok(0)
}

/// Readiness of the app, live when it is running.
fn run_status(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    reject_extra_args("status", &args[1..])?;
    let json = args.iter().any(|arg| arg == "--json");
    // A running app answers with its live state; otherwise the app is offline.
    let live_dir = data_dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf);
    if let Some(Ok(live)) = control::try_live(&live_dir, "status", json!({})) {
        let doc = status_result(Some(&live));
        if json {
            println!("{}", status_json(&doc, true)?);
        } else {
            println!("{}", readiness_lines(&doc));
        }
        return Ok(0);
    }
    // A read-only status query on a fresh data directory must not write stores.
    let doc = status_result(None);
    if json {
        println!("{}", status_json(&doc, false)?);
        return Ok(0);
    }
    println!("{}", readiness_lines(&doc));
    // The text status reports readiness and fails while the runtime is down, so that a script can
    // test the exit code.
    Ok(1)
}

/// The saved chats, or one of them.
fn run_sessions(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    reject_extra_args("sessions", &args[1..])?;
    let json = args.iter().any(|arg| arg == "--json");
    let dir_path = data_dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf);
    if !dir_path.join(lumen_core::paths::SESSIONS_FILE).exists() {
        if json {
            println!("{}", json_result(&json!([]))?);
        } else {
            println!("no saved sessions");
        }
        return Ok(0);
    }
    let state = open_state(data_dir, lumen_state::HeadlessRun::NoAgent);
    if json {
        let rows: Vec<_> = state
            .sessions()
            .iter()
            .enumerate()
            .map(|(index, session)| {
                json!({
                    "index": index,
                    "id": session.id,
                    "parent_id": session.parent_id,
                    "title": session.title,
                    "messages": session.messages.len(),
                    "updated": session.updated,
                })
            })
            .collect();
        println!("{}", json_result(&json!(rows))?);
    } else {
        for (index, session) in state.sessions().iter().enumerate() {
            println!(
                "{index:02}  {}  {}  ({})",
                session.id,
                session.title,
                lumen_provider::count_noun(session.messages.len(), "message", "messages")
            );
        }
    }
    Ok(0)
}

/// `lumen policy [--json]`: the administrator policy in force. Fails when the file is invalid.
fn run_policy(args: &[String]) -> Result<i32, CliError> {
    let (command, _) = spec::find(&["policy".to_owned()])
        .ok_or_else(|| invalid_argument("policy is missing from the command table"))?;
    let parsed = spec::parse(command, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "policy takes no arguments, got '{extra}'"
        )));
    }
    let policy = lumen_common::admin_policy::current();
    let report = policy.to_json();
    if args.iter().any(|arg| arg == "--json") {
        println!("{}", json_result(&report)?);
    } else {
        println!("{}", policy.describe());
    }
    Ok(i32::from(report["status"] == "invalid"))
}

/// Usage text for `lumen help`; also printed above the framework flags by `lumen --help`.
pub(crate) fn help_text() -> String {
    spec::help_text()
}

/// The status document: `{target, app, runtime, graph}`.
fn status_result(live: Option<&Value>) -> Value {
    match live {
        None => json!({
            "target": { "kind": "local" },
            "app": { "running": false, "pid": null },
            "runtime": { "state": "not_running", "reachable": false, "runtimeId": null },
            "graph": { "state": "not_running" },
        }),
        Some(status) => {
            let running = status["app_running"].as_bool().unwrap_or(true);
            let graph_ready = status["graph_state"].as_str() == Some("ready")
                || status["graph_state"].as_str() == Some("running");
            let graph_state = if graph_ready { "ready" } else { "not_running" };
            let runtime_state = if graph_ready {
                "ready"
            } else {
                "graph_not_ready"
            };
            let mut app = json!({
                "running": running,
                "pid": status["pid"].as_u64(),
            });
            if running {
                app["desktopWindowStatus"] = json!("open");
            }
            let mut runtime = json!({
                "state": if running { runtime_state } else { "not_running" },
                "reachable": running,
                "runtimeId": status["runtime_id"].as_str(),
            });
            if let Some(version) = status.get("version").and_then(Value::as_str) {
                runtime["appVersion"] = json!(version);
            }
            json!({
                "target": { "kind": "local" },
                "app": app,
                "runtime": runtime,
                "graph": { "state": if running { graph_state } else { "not_running" } },
            })
        }
    }
}

/// The readiness report in lines of text.
fn readiness_lines(doc: &Value) -> String {
    let app = &doc["app"];
    let runtime = &doc["runtime"];
    let pid = app["pid"]
        .as_u64()
        .map_or_else(|| "none".to_owned(), |pid| pid.to_string());
    let runtime_id = runtime["runtimeId"].as_str().unwrap_or("none");
    format!(
        "appRunning: {}\npid: {}\ndesktopWindowStatus: {}\nruntimeState: {}\nruntimeReachable: {}\nruntimeConnectionState: {}\nruntimeId: {}\ngraphState: {}",
        app["running"].as_bool().unwrap_or(false),
        pid,
        app["desktopWindowStatus"].as_str().unwrap_or("unknown"),
        runtime["state"].as_str().unwrap_or("not_running"),
        runtime["reachable"].as_bool().unwrap_or(false),
        runtime["connectionState"].as_str().unwrap_or("unknown"),
        runtime_id,
        doc["graph"]["state"].as_str().unwrap_or("not_running"),
    )
}

/// `status --json`: the document in the JSON envelope (`id: local-status`, `_meta.runtimeId`).
fn status_json(result: &Value, live: bool) -> Result<String, CliError> {
    let envelope = json!({
        "id": "local-status",
        "ok": true,
        "result": result,
        "_meta": { "runtimeId": if live {
            result["runtime"]["runtimeId"].as_str().unwrap_or("none")
        } else {
            "none"
        } },
    });
    serde_json::to_string_pretty(&envelope).map_err(|err| CliError::from(err.to_string()))
}

/// Wrap a `--json` success in the envelope `{id, ok:true, result, _meta}`.
pub(super) fn json_result(value: &Value) -> Result<String, CliError> {
    let envelope = json!({
        "id": "local",
        "ok": true,
        "result": value,
        "_meta": { "runtimeId": "local" },
    });
    serde_json::to_string_pretty(&envelope).map_err(|err| CliError::from(err.to_string()))
}

pub(super) fn invalid_argument(message: impl AsRef<str>) -> CliError {
    CliError::invalid_argument(message.as_ref())
}

/// `status` and `sessions` take only `--json`; anything else is a usage error.
fn reject_extra_args(command: &str, rest: &[String]) -> Result<(), CliError> {
    let (spec_command, _) = spec::find(&[command.to_owned()])
        .ok_or_else(|| invalid_argument(format!("{command} is missing from the command table")))?;
    let parsed = spec::parse(spec_command, rest)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "{command} takes no arguments, got '{extra}'"
        )));
    }
    Ok(())
}

pub(super) fn git_failed(message: impl AsRef<str>) -> CliError {
    CliError::git_failed(message.as_ref())
}
