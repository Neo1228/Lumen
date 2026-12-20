//! Live and registry-backed commands: open windows, projects, notes, runs, sessions, browser
//! and quitting the running app.

use std::path::Path;

use serde_json::{Value, json};

use super::{invalid_argument, spec};
use crate::error::CliError;

fn data_dir(dir: Option<&Path>) -> std::path::PathBuf {
    dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf)
}

fn print_json(value: &Value) -> Result<(), CliError> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).map_err(|err| err.to_string())?
    );
    Ok(())
}

fn find(path: &[&str]) -> Result<&'static spec::Command, CliError> {
    let owned: Vec<String> = path.iter().map(|word| (*word).to_owned()).collect();
    spec::find(&owned)
        .map(|(command, _)| command)
        .ok_or_else(|| {
            CliError::from(format!(
                "internal: `{}` is missing from the command table",
                path.join(" ")
            ))
        })
}

fn runtime_error(err: impl std::fmt::Display) -> CliError {
    CliError::coded("unavailable", err)
}

fn live(data_dir: &Path, method: &str, params: Value) -> Result<Value, CliError> {
    let mut client =
        lumen_platform::ipc::Client::connect(data_dir).map_err(runtime_error)?;
    client.call(method, params).map_err(runtime_error)
}

/// `lumen window list|focus <window>`
pub(super) fn run_window(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let dir = data_dir(dir);
    let sub = args.first().map(String::as_str).unwrap_or("");
    match sub {
        "list" => {
            let parsed = spec::parse(find(&["window", "list"])?, &args[1..])?;
            let windows = lumen_state::window_registry::live_windows(&dir);
            let rows: Vec<Value> = windows
                .iter()
                .map(|window| {
                    json!({
                        "id": window.id,
                        "pid": window.pid,
                        "workspace": window.workspace,
                        "title": window.label(),
                        "started": window.started,
                    })
                })
                .collect();
            if parsed.has("--json") {
                print_json(&json!({ "windows": rows }))?;
            } else if rows.is_empty() {
                println!("no open Lumen windows");
            } else {
                for window in &windows {
                    println!(
                        "{}  pid={}  {}",
                        window.id,
                        window.pid,
                        if window.workspace.is_empty() {
                            "-"
                        } else {
                            window.workspace.as_str()
                        }
                    );
                }
            }
            Ok(0)
        }
        "focus" => {
            let parsed = spec::parse(find(&["window", "focus"])?, &args[1..])?;
            let [target] = parsed.positionals.as_slice() else {
                return Err(invalid_argument("usage: lumen window focus <window>"));
            };
            let windows = lumen_state::window_registry::live_windows(&dir);
            let canonical = lumen_state::window_registry::workspace_key(Path::new(target));
            let found = windows
                .iter()
                .find(|window| {
                    window.id == *target
                        || (!window.workspace.is_empty()
                            && (window.workspace == *target || window.workspace == canonical))
                        || window.label() == *target
                })
                .ok_or_else(|| {
                    CliError::coded(
                        "not_found",
                        format!("no open window matches '{target}'"),
                    )
                })?;
            lumen_state::window_registry::request_focus(&dir, &found.id, "cli")
                .map_err(runtime_error)?;
            if parsed.has("--json") {
                print_json(&json!({ "focused": found.id, "workspace": found.workspace }))?;
            } else {
                println!("focused {} ({})", found.id, found.label());
            }
            Ok(0)
        }
        other => Err(invalid_argument(format!(
            "unknown window subcommand '{other}'. Try: lumen window list|focus <window>"
        ))),
    }
}

/// `lumen project list`
pub(super) fn run_project(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let sub = args.first().map(String::as_str).unwrap_or("");
    if sub != "list" {
        return Err(invalid_argument(format!(
            "unknown project subcommand '{sub}'. Try: lumen project list"
        )));
    }
    let parsed = spec::parse(find(&["project", "list"])?, &args[1..])?;
    let dir = data_dir(dir);
    let store = lumen_workspace::projects::load(&dir);
    let projects: Vec<Value> = store
        .projects
        .iter()
        .map(|project| {
            json!({
                "id": project.id,
                "name": project.name,
                "task_root": project.task_root,
                "active": store.active.as_deref() == Some(project.id.as_str()),
                "members": project.members.iter().map(|member| json!({
                    "name": member.name,
                    "path": member.path,
                    "base_ref": member.base_ref,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    if parsed.has("--json") {
        print_json(&json!({ "active": store.active, "projects": projects }))?;
    } else if projects.is_empty() {
        println!("no projects");
    } else {
        for project in &store.projects {
            let mark = if store.active.as_deref() == Some(project.id.as_str()) {
                "*"
            } else {
                " "
            };
            println!(
                "{mark} {}  {}  ({} repos)",
                project.id,
                project.name,
                project.members.len()
            );
            for member in &project.members {
                println!("    {}  {}", member.name, member.path);
            }
        }
    }
    Ok(0)
}

/// `lumen notes list|add <text>`
pub(super) fn run_notes(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let dir = data_dir(dir);
    let sub = args.first().map(String::as_str).unwrap_or("");
    match sub {
        "list" => {
            let parsed = spec::parse(find(&["notes", "list"])?, &args[1..])?;
            let listed = live(&dir, "notes.list", json!({}))?;
            if parsed.has("--json") {
                print_json(&listed)?;
            } else {
                let notes = listed["notes"].as_array().cloned().unwrap_or_default();
                if notes.is_empty() {
                    println!("no notes");
                }
                for note in notes {
                    println!(
                        "{}  {}  {}",
                        note["file"].as_str().unwrap_or(""),
                        note["title"].as_str().unwrap_or(""),
                        note["modified"].as_u64().unwrap_or(0)
                    );
                }
            }
            Ok(0)
        }
        "add" => {
            let parsed = spec::parse(find(&["notes", "add"])?, &args[1..])?;
            let text = parsed.positionals.join(" ");
            if text.trim().is_empty() {
                return Err(invalid_argument("usage: lumen notes add <text>"));
            }
            let added = live(&dir, "notes.add", json!({ "text": text }))?;
            if parsed.has("--json") {
                print_json(&added)?;
            } else {
                println!(
                    "note saved: {}",
                    added["file"].as_str().unwrap_or("")
                );
            }
            Ok(0)
        }
        other => Err(invalid_argument(format!(
            "unknown notes subcommand '{other}'. Try: lumen notes list|add <text>"
        ))),
    }
}

/// `lumen runs` — the running app's busy state and agent work in flight.
pub(super) fn run_runs(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let parsed = spec::parse(find(&["runs"])?, args)?;
    let listed = live(&data_dir(dir), "runs.list", json!({}))?;
    if parsed.has("--json") {
        print_json(&listed)?;
    } else {
        println!(
            "busy={}  active_agents={}  queued_prompts={}",
            listed["busy"], listed["active_agents"], listed["queued_prompts"]
        );
    }
    Ok(0)
}

/// `lumen sessions show <id>` — the messages of one session from the running app.
pub(super) fn run_session_show(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let parsed = spec::parse(find(&["sessions", "show"])?, args)?;
    let [id] = parsed.positionals.as_slice() else {
        return Err(invalid_argument("usage: lumen sessions show <id>"));
    };
    let mut params = json!({ "id": id });
    if let Some(limit) = parsed.value("--limit") {
        let limit: u64 = limit
            .parse()
            .map_err(|_| invalid_argument("--limit expects a number"))?;
        params["limit"] = json!(limit);
    }
    let session = live(&data_dir(dir), "sessions.read", params)?;
    if parsed.has("--json") {
        print_json(&session)?;
    } else {
        println!(
            "{}  {}",
            session["id"].as_str().unwrap_or(id),
            session["title"].as_str().unwrap_or("")
        );
        for message in session["messages"].as_array().into_iter().flatten() {
            println!(
                "[{}] {}",
                message["role"].as_str().unwrap_or(""),
                message["text"].as_str().unwrap_or("")
            );
        }
    }
    Ok(0)
}

/// `lumen browser tabs|navigate <url>`
pub(super) fn run_browser(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let dir = data_dir(dir);
    let sub = args.first().map(String::as_str).unwrap_or("");
    match sub {
        "tabs" => {
            let parsed = spec::parse(find(&["browser", "tabs"])?, &args[1..])?;
            let tabs = live(&dir, "browser.tabs", json!({}))?;
            if parsed.has("--json") {
                print_json(&tabs)?;
            } else {
                let rows = tabs["tabs"].as_array().cloned().unwrap_or_default();
                if rows.is_empty() {
                    println!("no browser tabs");
                }
                for tab in rows {
                    println!(
                        "{}  {}  {}",
                        tab["id"].as_str().unwrap_or(""),
                        tab["title"].as_str().unwrap_or(""),
                        tab["url"].as_str().unwrap_or("")
                    );
                }
            }
            Ok(0)
        }
        "navigate" => {
            let parsed = spec::parse(find(&["browser", "navigate"])?, &args[1..])?;
            let [url] = parsed.positionals.as_slice() else {
                return Err(invalid_argument("usage: lumen browser navigate <url>"));
            };
            let navigated = live(&dir, "browser.navigate", json!({ "url": url }))?;
            if parsed.has("--json") {
                print_json(&navigated)?;
            } else {
                println!("navigating {url}");
            }
            Ok(0)
        }
        other => Err(invalid_argument(format!(
            "unknown browser subcommand '{other}'. Try: lumen browser tabs|navigate <url>"
        ))),
    }
}

/// `lumen quit` — ask the running app to quit.
pub(super) fn run_quit(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let parsed = spec::parse(find(&["quit"])?, args)?;
    if let Some(arg) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "quit takes no arguments, got '{arg}'"
        )));
    }
    let result = live(&data_dir(dir), "app.quit", json!({}))?;
    if parsed.has("--json") {
        print_json(&result)?;
    } else {
        println!("quit requested");
    }
    Ok(0)
}

/// `lumen open-url --url <url>` — open an http(s) URL in the running app's browser.
pub(super) fn run_open_url(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let parsed = spec::parse(find(&["open-url"])?, args)?;
    let url = parsed
        .value("--url")
        .map(str::to_owned)
        .or_else(|| {
            let mut words = parsed.positionals.iter().cloned();
            let first = words.next()?;
            Some(std::iter::once(first).chain(words).collect::<Vec<_>>().join(" "))
        })
        .filter(|url| !url.trim().is_empty())
        .ok_or_else(|| invalid_argument("usage: lumen open-url --url <url>"))?;
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(invalid_argument("--url must be an http:// or https:// URL"));
    }
    let result = live(&data_dir(dir), "browser.navigate", json!({ "url": url }))?;
    if parsed.has("--json") {
        print_json(&result)?;
    } else {
        println!("opening {url}");
    }
    Ok(0)
}
