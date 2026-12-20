//! Scriptable headless CLI: status, session listing, one-shot prompts, worktree
//! management, workspace file inspection, and desktop queue requests.
//!
//! Designed for servers/automation so Lumen can be driven without the GUI. One module per
//! subcommand: [`ask`], [`session`], [`file`], [`worktree`] (with [`git`] for the process
//! plumbing); this file routes arguments and holds the shared error formatting.

mod agent;
mod ask;
mod control;
#[cfg(test)]
mod control_tests;
mod file;
mod git;
mod groups;
mod live;
pub(crate) mod orchestrate;
mod plugin;
#[cfg(test)]
mod plugin_tests;
mod serve;
#[cfg(test)]
mod serve_tests;
mod session;
mod spec;
mod spec_more;
#[cfg(test)]
mod tests;
mod worktree;

use std::path::Path;

use serde_json::{Value, json};

use crate::error::CliError;
use lumen_state::State;

/// Run a headless subcommand (`args[0]` names it); the result is the process exit code.
pub(crate) fn run(args: &[String]) -> Result<i32, CliError> {
    run_with_data_dir(args, None)
}

pub(super) fn state_with_data_dir(data_dir: Option<&Path>) -> State {
    match data_dir {
        Some(dir) => State::headless_with_data_dir(dir.to_path_buf()),
        None => State::headless(),
    }
}

fn run_with_data_dir(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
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
        let words: Vec<String> = if command == "help" {
            args[1..].to_vec()
        } else {
            args.iter()
                .filter(|arg| !arg.starts_with('-'))
                .cloned()
                .collect()
        };
        print!("{}", spec::resolve_help(&words)?);
        return Ok(0);
    }
    match command {
        "status" => {
            reject_extra_args("status", &args[1..])?;
            let json = args.iter().any(|arg| arg == "--json");
            // A running app answers with its live state; otherwise read the stored one.
            let live_dir = data_dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf);
            if let Some(Ok(mut live)) = control::try_live(&live_dir, "status", json!({})) {
                live["live"] = json!(true);
                live["app_running"] = json!(true);
                live["runtime_reachable"] = json!(true);
                if json {
                    println!("{}", json_result(&live)?);
                } else {
                    println!("{}", readiness_lines(&live));
                }
                return Ok(0);
            }
            // A read-only status query on a fresh data directory must not write stores.
            let dir_path = live_dir.clone();
            if !dir_path.join(lumen_core::paths::SESSIONS_FILE).exists() {
                let doc = json!({
                    "app_running": false,
                    "pid": null,
                    "desktopWindowStatus": "closed",
                    "runtime_state": "stopped",
                    "runtime_reachable": false,
                    "runtime_id": null,
                    "graph_state": "idle",
                    "live": false,
                    "provider": "",
                    "model": "",
                    "effort": "",
                    "mode": "",
                    "sessions": 0,
                    "active_session": null,
                    "tokens": 0,
                    "cost_usd": 0.0,
                    "cwd": "",
                    "active_agents": 0,
                });
                if json {
                    println!("{}", json_result(&doc)?);
                } else {
                    println!("{}", readiness_lines(&doc));
                }
                return Ok(0);
            }
            let state = state_with_data_dir(data_dir);
            if json {
                println!("{}", json_result(&state.status_json())?);
            } else {
                println!("{}", readiness_lines(&state.status_json()));
            }
            Ok(0)
        }
        "sessions" if args.get(1).map(String::as_str) == Some("show") => {
            live::run_session_show(&args[2..], data_dir)
        }
        "sessions" | "ls" => {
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
            let state = state_with_data_dir(data_dir);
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
        "ask" | "run" | "send" => ask::run_ask(&args[1..], data_dir),
        "agent" => match args.get(1).map(String::as_str) {
            Some("hooks" | "status") | None => agent::run_agent(&args[1..], data_dir),
            _ => groups::run_group(args, data_dir),
        },
        "serve" => match args.get(1).map(String::as_str) {
            Some("restore" | "reset-identity" | "service") => groups::run_group(args, data_dir),
            _ => serve::run_serve(&args[1..], data_dir),
        },
        "completions" => {
            let [shell] = &args[1..] else {
                return Err(invalid_argument("usage: lumen completions <bash|zsh|fish>"));
            };
            print!("{}", spec::completions(shell)?);
            Ok(0)
        }
        "ipc" => control::run_ipc(&args[1..], data_dir),
        "workspaces" => control::run_workspaces(&args[1..], data_dir),
        "approvals" => control::run_approvals(&args[1..], data_dir),
        "window" => live::run_window(&args[1..], data_dir),
        "project" => groups::run_group(args, data_dir),
        "notes" => live::run_notes(&args[1..], data_dir),
        "runs" => live::run_runs(&args[1..], data_dir),
        "browser" => live::run_browser(&args[1..], data_dir),
        "quit" => live::run_quit(&args[1..], data_dir),
        "open-url" => live::run_open_url(&args[1..], data_dir),
        "open" => control::run_open(&args[1..], data_dir),
        "mcp" => match args.get(1).map(String::as_str) {
            Some("list" | "env" | "exec" | "connect") => groups::run_group(args, data_dir),
            _ => control::run_mcp(&args[1..], data_dir),
        },
        "update" => control::run_update(&args[1..], data_dir),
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
        "repo" | "tab" | "terminal" | "environment" | "host" | "vm" | "terminal-daemon"
        | "automations" | "bot" | "linear" | "jira" | "slack" | "google" | "gmail" | "calendar"
        | "drive" | "docs" | "sheets" | "contacts" | "computer" | "emulator" | "skills"
        | "artifacts" | "reference" | "webhooks" | "account" | "auth" | "profile" | "pair"
        | "diagnostics" | "agent-context" | "extension" | "workspace" | "orchestration"
        | "click" | "type" | "keypress" | "mouse" | "fill" | "select" | "check" | "uncheck"
        | "hover" | "drag" | "upload" | "scroll" | "scrollintoview" | "screenshot"
        | "full-screenshot" | "snapshot" | "viewport" | "geolocation" | "highlight"
        | "download" | "eval" | "exec" | "find" | "get" | "is" | "wait" | "reload" | "forward"
        | "back" | "goto" | "storage" | "cookie" | "dialog" | "capture" | "set" | "intercept"
        | "console" | "network" | "pdf" | "dblclick" | "focus" | "clear" | "inserttext"
        | "select-all" | "search" | "ports" | "speech" | "chat" | "claude-teams" => {
            groups::run_group(args, data_dir)
        }
        "--help" | "-h" => {
            print!("{}", help_text());
            Ok(0)
        }
        "version" | "--version" | "-v" | "-V" => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        other => {
            let suggestion = spec::command_suggestion(std::slice::from_ref(&args[0]))
                .map(|name| format!(" Did you mean '{name}'?"))
                .unwrap_or_default();
            let _ = other;
            Err(format!("unknown command '{}'.{suggestion} Try: lumen help", args[0]).into())
        }
    }
}

/// Usage text for `lumen help`; also printed above the framework flags by `lumen --help`.
pub(crate) fn help_text() -> String {
    spec::help_text()
}

/// The readiness report lines the reference `status` text prints.
fn readiness_lines(doc: &Value) -> String {
    format!(
        "appRunning: {}\npid: {}\ndesktopWindowStatus: {}\nruntimeState: {}\nruntimeReachable: {}\nruntimeId: {}\ngraphState: {}",
        doc["app_running"].as_bool().unwrap_or(false),
        doc["pid"]
            .as_u64()
            .map_or_else(|| "-".to_owned(), |pid| pid.to_string()),
        if doc["app_running"].as_bool().unwrap_or(false) {
            "open"
        } else {
            "closed"
        },
        doc["runtime_state"].as_str().unwrap_or("stopped"),
        doc["runtime_reachable"].as_bool().unwrap_or(false),
        doc["runtime_id"].as_str().unwrap_or("null"),
        doc["graph_state"].as_str().unwrap_or("idle"),
    )
}

/// Wrap a `--json` success in the reference envelope `{id, ok:true, result, _meta}`.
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
    match rest.iter().find(|arg| arg.as_str() != "--json") {
        Some(arg) if arg.starts_with('-') => Err(invalid_argument(format!(
            "unknown flag '{arg}' for {command}"
        ))),
        Some(arg) => Err(invalid_argument(format!(
            "{command} takes no arguments, got '{arg}'"
        ))),
        None => Ok(()),
    }
}

pub(super) fn git_failed(message: impl AsRef<str>) -> CliError {
    CliError::git_failed(message.as_ref())
}
