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
#[cfg(test)]
mod tests;
mod worktree;

use std::path::Path;

use serde_json::json;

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
    match command {
        "status" => {
            reject_extra_args("status", &args[1..])?;
            let json = args.iter().any(|arg| arg == "--json");
            // A running app answers with its live state; otherwise read the stored one.
            let live_dir = data_dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf);
            if let Some(Ok(mut live)) = control::try_live(&live_dir, "status", json!({})) {
                live["live"] = json!(true);
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&live).map_err(|e| e.to_string())?
                    );
                } else {
                    println!(
                        "{} · {} · {} session(s) (running app, pid in `lumen ipc status`)",
                        live["provider"].as_str().unwrap_or(""),
                        live["cwd"].as_str().unwrap_or(""),
                        live["sessions"]
                    );
                }
                return Ok(0);
            }
            let state = state_with_data_dir(data_dir);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&state.status_json()).map_err(|e| e.to_string())?
                );
            } else {
                println!("{}", state.status_line());
            }
            Ok(0)
        }
        "sessions" if args.get(1).map(String::as_str) == Some("show") => {
            live::run_session_show(&args[2..], data_dir)
        }
        "sessions" | "ls" => {
            reject_extra_args("sessions", &args[1..])?;
            let json = args.iter().any(|arg| arg == "--json");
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
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())?
                );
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
        "agent" => agent::run_agent(&args[1..], data_dir),
        "serve" => serve::run_serve(&args[1..], data_dir),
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
        "project" => live::run_project(&args[1..], data_dir),
        "notes" => live::run_notes(&args[1..], data_dir),
        "runs" => live::run_runs(&args[1..], data_dir),
        "browser" => live::run_browser(&args[1..], data_dir),
        "quit" => live::run_quit(&args[1..], data_dir),
        "open-url" => live::run_open_url(&args[1..], data_dir),
        "open" => control::run_open(&args[1..], data_dir),
        "mcp" => control::run_mcp(&args[1..], data_dir),
        "update" => control::run_update(&args[1..], data_dir),
        "telemetry" => control::run_telemetry(&args[1..], data_dir),
        "crash" => control::run_crash(&args[1..], data_dir),
        "worktree" => worktree::run_worktree(&args[1..], data_dir),
        "file" => file::run_file(&args[1..], data_dir),
        "session" => session::run_session(&args[1..], data_dir),
        "orchestrate" => orchestrate::run_orchestrate(&args[1..], data_dir),
        "plugin" => plugin::run_plugin(&args[1..], data_dir),
        "--help" | "-h" | "help" => {
            print!("{}", help_text());
            Ok(0)
        }
        "version" | "--version" | "-V" => {
            println!("lumen {}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        other => Err(format!("unknown command '{other}'. Try: lumen help").into()),
    }
}

/// Usage text for `lumen help`; also printed above the framework flags by `lumen --help`.
pub(crate) fn help_text() -> String {
    spec::help_text()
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
