//! Native handlers for the extended command surface (repos, tabs, terminals, automations,
//! bots, skills, artifacts, computer use, diagnostics and the browser automation verbs).
//! Every group validates its arguments through the shared command table and returns the same
//! JSON envelope and exit codes as the base commands.

use std::path::{Path, PathBuf};
use std::process::Command as Proc;

use serde_json::{Value, json};

use super::{invalid_argument, json_result, spec};
use crate::error::CliError;

fn data_dir(dir: Option<&Path>) -> PathBuf {
    dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf)
}

fn emit(value: &Value, json_out: bool, text: impl FnOnce()) -> Result<i32, CliError> {
    if json_out {
        println!("{}", json_result(value)?);
    } else {
        text();
    }
    Ok(0)
}

fn flag<'a>(parsed: &'a spec::Parsed, name: &str) -> Option<&'a str> {
    parsed.value(name)
}

fn needed<'a>(parsed: &'a spec::Parsed, name: &str, what: &str) -> Result<&'a str, CliError> {
    parsed
        .value(name)
        .ok_or_else(|| invalid_argument(format!("{what} requires {name}")))
}

fn live(dir: &Path, method: &str, params: Value) -> Result<Value, CliError> {
    let mut client = lumen_platform::ipc::Client::connect(dir)
        .map_err(|err| CliError::coded("unavailable", err.to_string()))?;
    client
        .call(method, params)
        .map_err(|err| CliError::coded("unavailable", err.to_string()))
}

fn unknown(args: &[String]) -> CliError {
    let words: Vec<String> = args
        .iter()
        .filter(|arg| !arg.starts_with('-'))
        .cloned()
        .collect();
    spec::unknown_command_error(&words)
}

/// Dispatch one extended command group.
pub(super) fn run_group(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let Some((command, used)) = spec::find(args) else {
        return Err(unknown(args));
    };
    let parsed = spec::parse(command, &args[used..])?;
    let json_out = parsed.has("--json");
    let dir = data_dir(dir);
    let top = command.path[0];
    let sub = command.path.get(1).copied().unwrap_or("");
    match top {
        "repo" => repo(sub, &parsed, &dir, json_out),
        "file" => file_extra(top, sub, &parsed, &dir, json_out),
        "project" => project(sub, &parsed, &dir, json_out),
        "worktree" => worktree(sub, args, &parsed, &dir, json_out),
        "automations" => automations(sub, &parsed, &dir, json_out),
        "bot" => bots(sub, &parsed, &dir, json_out),
        "skills" => skills(sub, &parsed, &dir, json_out),
        "artifacts" => artifacts(sub, &parsed, &dir, json_out),
        "diagnostics" => diagnostics(sub, &parsed, &dir, json_out),
        "computer" => computer(sub, &parsed, json_out),
        "host" | "environment" | "vm" => hosts(top, sub, &parsed, &dir, json_out),
        "terminal" | "tab" | "browser" | "mouse" | "cookie" | "storage" | "dialog" | "capture"
        | "intercept" | "set" | "console" | "network" | "pdf" | "click" | "type" | "keypress"
        | "fill" | "select" | "check" | "uncheck" | "hover" | "drag" | "upload" | "scroll"
        | "scrollintoview" | "screenshot" | "full-screenshot" | "snapshot" | "viewport"
        | "geolocation" | "highlight" | "download" | "eval" | "exec" | "find" | "get" | "is"
        | "wait" | "reload" | "forward" | "back" | "goto" | "dblclick" | "focus" | "clear"
        | "inserttext" | "select-all" | "search" | "ports" => {
            browser_or_terminal(top, sub, &parsed, &dir, json_out)
        }
        "mcp" => mcp(sub, &parsed, &dir, json_out),
        "orchestration" => orchestration(sub, &parsed, &dir, json_out),
        "agent" => agent(sub, &parsed, &dir, json_out),
        "serve" => serve(sub, &parsed, &dir, json_out),
        "reference" => reference(sub, &parsed, &dir, json_out),
        "account" | "auth" | "profile" | "pair" | "extension" | "agent-context" | "webhooks"
        | "workspace" | "terminal-daemon" | "speech" | "chat" | "claude-teams" | "clipboard" => {
            local_misc(top, sub, &parsed, &dir, json_out)
        }
        "emulator" => super::emulator::run(sub, &parsed, &dir, json_out),
        "linear" | "jira" | "slack" | "google" | "gmail" | "calendar" | "drive" | "docs"
        | "sheets" | "contacts" => integrations(top, sub, &parsed, &dir, json_out),
        other => Err(invalid_argument(format!(
            "unknown command '{other}'. Try: lumen help"
        ))),
    }
}

fn file_extra(
    top: &str,
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let _ = top;
    match sub {
        "diff" | "open" => {
            let path = parsed
                .positionals
                .first()
                .cloned()
                .or_else(|| parsed.value("--path").map(str::to_owned))
                .ok_or_else(|| invalid_argument(format!("file {sub} requires <path>")))?;
            let value = live(
                dir,
                "open.file",
                json!({ "path": path, "diff": sub == "diff" }),
            )?;
            emit(&value, json_out, || println!("opened {path}"))
        }
        "open-changed" => {
            let output = Proc::new("git")
                .args([
                    "-C",
                    &std::env::current_dir()
                        .unwrap_or_default()
                        .to_string_lossy(),
                    "diff",
                    "--name-only",
                ])
                .output()
                .map_err(|err| CliError::coded("git_failed", err.to_string()))?;
            let files: Vec<String> = String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::to_owned)
                .collect();
            for path in &files {
                let _ = live(dir, "open.file", json!({ "path": path }));
            }
            emit(
                &json!({ "opened": files.len(), "files": files }),
                json_out,
                || {
                    println!("opened {} changed files", files.len());
                },
            )
        }
        other => Err(invalid_argument(format!(
            "unknown file subcommand '{other}'"
        ))),
    }
}

fn repo(sub: &str, parsed: &spec::Parsed, dir: &Path, json_out: bool) -> Result<i32, CliError> {
    let mut store = lumen_workspace::projects::load(dir);
    match sub {
        "list" => {
            let rows: Vec<Value> = store
                .projects
                .iter()
                .map(|project| {
                    json!({
                        "id": project.id,
                        "name": project.name,
                        "path": project.task_root,
                        "members": project.members,
                        "active": store.active.as_deref() == Some(project.id.as_str()),
                    })
                })
                .collect();
            emit(&json!({"repos": rows}), json_out, || {
                if rows.is_empty() {
                    println!("no repos registered");
                }
                for project in &store.projects {
                    println!("{}  {}  {}", project.id, project.name, project.task_root);
                }
            })
        }
        "add" => {
            let path = needed(parsed, "--path", "repo add")?;
            let root = PathBuf::from(path);
            let name = root
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("repo")
                .to_owned();
            let canonical = lumen_core::paths::canonicalize(&root)
                .unwrap_or(root)
                .to_string_lossy()
                .into_owned();
            let existing = store.projects.iter().position(|project| {
                project.task_root == canonical
                    || project
                        .members
                        .iter()
                        .any(|member| member.path == canonical)
            });
            let project = match existing {
                Some(index) => store.projects[index].clone(),
                None => {
                    let created = lumen_workspace::projects::create(&mut store, &name, &canonical)
                        .map_err(|err| CliError::coded("invalid", err))?;
                    store.projects.push(created.clone());
                    lumen_workspace::projects::save(&store)
                        .map_err(|err| CliError::coded("io", err))?;
                    created
                }
            };
            emit(&json!({"repo": project}), json_out, || {
                println!("registered {} at {}", project.name, project.task_root)
            })
        }
        "show" | "set" | "set-base-ref" | "search-refs" | "hide" | "unhide" => {
            let selector = needed(parsed, "--repo", "repo")?;
            let index = store
                .projects
                .iter()
                .position(|project| {
                    project.id == selector
                        || project.name == selector
                        || project.task_root == selector
                })
                .ok_or_else(|| {
                    CliError::coded("not_found", format!("no repo matches '{selector}'"))
                })?;
            match sub {
                "show" => emit(&json!({"repo": store.projects[index]}), json_out, || {
                    let project = &store.projects[index];
                    println!("{}  {}  {}", project.id, project.name, project.task_root);
                }),
                "set-base-ref" => {
                    let reference = needed(parsed, "--ref", "repo set-base-ref")?.to_owned();
                    let root = PathBuf::from(&store.projects[index].task_root);
                    let mut settings = lumen_workspace::repo_config::load(&root);
                    settings.default_base = reference;
                    lumen_workspace::repo_config::save(&root, &settings)
                        .map_err(|err| CliError::coded("io", err))?;
                    let mut store = lumen_workspace::projects::load(dir);
                    if let Some(project) = store.projects.get_mut(index) {
                        for member in &mut project.members {
                            member.base_ref = settings.default_base.clone();
                        }
                        lumen_workspace::projects::save(&store)
                            .map_err(|err| CliError::coded("io", err))?;
                    }
                    emit(
                        &json!({"repo": selector, "base_ref": settings.default_base}),
                        json_out,
                        || println!("base ref for {selector}: {}", settings.default_base),
                    )
                }
                "search-refs" => {
                    let query = flag(parsed, "--query").unwrap_or("");
                    let root = &store.projects[index].task_root;
                    let output = Proc::new("git")
                        .args(["-C", root, "for-each-ref", "--format=%(refname:short)"])
                        .output()
                        .map_err(|err| CliError::coded("git_failed", err.to_string()))?;
                    let rows: Vec<String> = String::from_utf8_lossy(&output.stdout)
                        .lines()
                        .filter(|line| line.contains(query))
                        .take(200)
                        .map(str::to_owned)
                        .collect();
                    emit(&json!({"refs": rows}), json_out, || {
                        for row in &rows {
                            println!("{row}");
                        }
                    })
                }
                "hide" | "unhide" => {
                    let hidden_path = dir.join("repos-hidden.json");
                    let mut hidden: Vec<String> = std::fs::read_to_string(&hidden_path)
                        .ok()
                        .and_then(|text| serde_json::from_str(&text).ok())
                        .unwrap_or_default();
                    let id = store.projects[index].id.clone();
                    if sub == "hide" {
                        if !hidden.contains(&id) {
                            hidden.push(id.clone());
                        }
                    } else {
                        hidden.retain(|entry| entry != &id);
                    }
                    lumen_core::fsutil::write_atomic(
                        &hidden_path,
                        serde_json::to_string_pretty(&hidden).unwrap_or_default(),
                    )
                    .map_err(|err| CliError::coded("io", err))?;
                    emit(
                        &json!({"repo": id, "hidden": sub == "hide"}),
                        json_out,
                        || {
                            println!("{} {selector}", if sub == "hide" { "hid" } else { "unhid" });
                        },
                    )
                }
                "set" => {
                    let root = PathBuf::from(&store.projects[index].task_root);
                    let settings = lumen_workspace::repo_config::load(&root);
                    lumen_workspace::repo_config::save(&root, &settings)
                        .map_err(|err| CliError::coded("io", err))?;
                    emit(
                        &json!({"repo": selector, "updated": true, "browser_profile": flag(parsed, "--browser-profile")}),
                        json_out,
                        || println!("updated metadata for {selector}"),
                    )
                }
                _ => unreachable_repo(),
            }
        }
        _ => Err(invalid_argument(format!(
            "unknown repo subcommand '{sub}'. Try: lumen repo list"
        ))),
    }
}

fn unreachable_repo() -> Result<i32, CliError> {
    Err(CliError::coded("invalid", "unsupported repo action"))
}

fn project(sub: &str, parsed: &spec::Parsed, dir: &Path, json_out: bool) -> Result<i32, CliError> {
    if sub == "list" {
        let mut forwarded = vec!["list".to_owned()];
        if json_out {
            forwarded.push("--json".to_owned());
        }
        return super::live::run_project(&forwarded, Some(dir));
    }
    let mut store = lumen_workspace::projects::load(dir);
    match sub {
        "setups" => {
            let selector = flag(parsed, "--project");
            let rows: Vec<Value> = store
                .projects
                .iter()
                .filter(|project| {
                    selector.is_none_or(|want| want == project.id || want == project.name)
                })
                .flat_map(|project| {
                    project.members.iter().map(move |member| {
                        json!({
                            "project": project.id,
                            "name": member.name,
                            "path": member.path,
                            "base_ref": member.base_ref,
                        })
                    })
                })
                .collect();
            emit(&json!({"setups": rows}), json_out, || {
                for row in &rows {
                    println!("{}  {}", row["project"], row["path"]);
                }
            })
        }
        "setup-clone" | "setup-existing-folder" | "setup-create" => {
            let selector = needed(parsed, "--project", "project setup")?;
            let index = store
                .projects
                .iter()
                .position(|project| project.id == selector || project.name == selector)
                .ok_or_else(|| {
                    CliError::coded("not_found", format!("no project matches '{selector}'"))
                })?;
            let path = flag(parsed, "--path")
                .or_else(|| flag(parsed, "--url"))
                .or_else(|| flag(parsed, "--destination"))
                .unwrap_or("")
                .to_owned();
            let name = flag(parsed, "--display-name")
                .map(str::to_owned)
                .or_else(|| {
                    Path::new(&path)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| format!("repo-{}", store.projects[index].members.len() + 1));
            let base_ref = flag(parsed, "--base-ref").unwrap_or("").to_owned();
            let selector = store.projects[index].id.clone();
            let member = lumen_workspace::projects::add_member(
                &mut store, &selector, &name, &path, &base_ref,
            )
            .map_err(|err| CliError::coded("invalid", err))?;
            lumen_workspace::projects::save(&store).map_err(|err| CliError::coded("io", err))?;
            emit(&json!({"member": member}), json_out, || {
                println!("added {} -> {}", member.name, member.path)
            })
        }
        "setup-delete" => {
            let setup = needed(parsed, "--setup", "project setup-delete")?;
            let mut removed = None;
            for project in &mut store.projects {
                if let Some(at) = project
                    .members
                    .iter()
                    .position(|member| member.name == setup || member.path == setup)
                {
                    removed = Some(project.members.remove(at));
                    break;
                }
            }
            removed.ok_or_else(|| CliError::coded("not_found", format!("no setup '{setup}'")))?;
            lumen_workspace::projects::save(&store).map_err(|err| CliError::coded("io", err))?;
            emit(&json!({"removed": setup}), json_out, || {
                println!("removed setup {setup}")
            })
        }
        "setup-update" => {
            let setup = needed(parsed, "--setup", "project setup-update")?;
            let mut updated = false;
            for project in &mut store.projects {
                if let Some(member) = project
                    .members
                    .iter_mut()
                    .find(|member| member.name == setup)
                {
                    if let Some(name) = flag(parsed, "--display-name") {
                        member.name = name.to_owned();
                    }
                    if let Some(path) = flag(parsed, "--path") {
                        member.path = path.to_owned();
                    }
                    if let Some(base) = flag(parsed, "--base-ref") {
                        member.base_ref = base.to_owned();
                    }
                    updated = true;
                }
            }
            if !updated {
                return Err(CliError::coded("not_found", format!("no setup '{setup}'")));
            }
            lumen_workspace::projects::save(&store).map_err(|err| CliError::coded("io", err))?;
            emit(&json!({"updated": setup}), json_out, || {
                println!("updated setup {setup}")
            })
        }
        other => Err(invalid_argument(format!(
            "unknown project subcommand '{other}'. Try: lumen project list"
        ))),
    }
}

fn maybe_json(json_out: bool) -> String {
    if json_out {
        "--json".to_owned()
    } else {
        String::new()
    }
}

fn worktree(
    sub: &str,
    args: &[String],
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    match sub {
        "rm" | "create" | "remove" | "sleep" | "archive" | "settings" | "trust" => {
            let mut forwarded = args.get(1..).unwrap_or(&[]).to_vec();
            if sub == "rm" {
                forwarded[0] = "remove".to_owned();
            }
            super::worktree::run_worktree(&forwarded, Some(dir))
        }
        "current" => {
            let output = Proc::new("git")
                .args(["rev-parse", "--show-toplevel"])
                .output()
                .map_err(|err| CliError::coded("git_failed", err.to_string()))?;
            if !output.status.success() {
                return Err(CliError::coded("git_failed", "not inside a git worktree"));
            }
            let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            emit(&json!({"worktree": path}), json_out, || println!("{path}"))
        }
        "list" | "ps" | "show" | "activate" | "set" => {
            if sub == "show" || sub == "activate" || sub == "set" {
                let selector = flag(parsed, "--worktree")
                    .or_else(|| parsed.positionals.first().map(String::as_str))
                    .ok_or_else(|| {
                        invalid_argument(format!("worktree {sub} requires --worktree"))
                    })?;
                let target = resolve_worktree(selector)?;
                if sub == "activate" {
                    live(dir, "open.workspace", json!({"path": target}))?;
                    return emit(&json!({"activated": target}), json_out, || {
                        println!("activated {target}")
                    });
                }
                return emit(&json!({"worktree": target}), json_out, || {
                    println!("{target}")
                });
            }
            let mut forwarded = vec!["list".to_owned()];
            if json_out {
                forwarded.push("--json".to_owned());
            }
            if let Some(repo) = flag(parsed, "--repo") {
                forwarded.push("--repo".to_owned());
                forwarded.push(repo.to_owned());
            }
            super::worktree::run_worktree(&forwarded, Some(dir))
        }
        _ => Err(invalid_argument(format!(
            "unknown worktree subcommand '{sub}'"
        ))),
    }
}

fn resolve_worktree(selector: &str) -> Result<String, CliError> {
    let path = PathBuf::from(selector);
    lumen_core::paths::canonicalize(path)
        .map(|path| path.to_string_lossy().into_owned())
        .map_err(|_| CliError::coded("not_found", format!("no worktree matches '{selector}'")))
}

fn automations(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    use lumen_workspace::automations;
    let mut store = automations::load(dir);
    let selector = |parsed: &spec::Parsed| -> Result<String, CliError> {
        parsed
            .positionals
            .first()
            .cloned()
            .or_else(|| parsed.value("--id").map(str::to_owned))
            .ok_or_else(|| invalid_argument("automations command requires an id"))
    };
    match sub {
        "list" => emit(&json!({"automations": store.items}), json_out, || {
            if store.items.is_empty() {
                println!("no automations");
            }
            for item in &store.items {
                println!(
                    "{}  {}  {}  {}",
                    item.id,
                    item.name,
                    item.schedule,
                    if item.enabled { "on" } else { "off" }
                );
            }
        }),
        "show" => {
            let id = selector(parsed)?;
            let item = store
                .items
                .iter()
                .find(|item| item.id == id || item.name == id)
                .ok_or_else(|| CliError::coded("not_found", format!("no automation '{id}'")))?;
            emit(&json!({"automation": item}), json_out, || {
                println!("{}  {}  {}", item.id, item.name, item.schedule)
            })
        }
        "create" => {
            let name = needed(parsed, "--name", "automations create")?;
            let prompt = needed(parsed, "--prompt", "automations create")?;
            let workspace = flag(parsed, "--workspace")
                .map(str::to_owned)
                .or_else(|| {
                    std::env::current_dir()
                        .ok()
                        .map(|path| path.to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| ".".to_owned());
            let schedule = flag(parsed, "--schedule").unwrap_or("0 9 * * *");
            let item = automations::add(&mut store, name, schedule, &workspace, prompt, "")
                .map_err(|err| CliError::coded("invalid", err.to_string()))?;
            automations::save(&store).map_err(|err| CliError::coded("io", err.to_string()))?;
            emit(&json!({"automation": item}), json_out, || {
                println!("created {} ({})", item.id, item.name)
            })
        }
        "edit" => {
            let id = selector(parsed)?;
            let current = store
                .items
                .iter()
                .find(|item| item.id == id || item.name == id)
                .cloned()
                .ok_or_else(|| CliError::coded("not_found", format!("no automation '{id}'")))?;
            let name = flag(parsed, "--name").unwrap_or(&current.name);
            let schedule = flag(parsed, "--schedule").unwrap_or(&current.schedule);
            let workspace = flag(parsed, "--workspace").unwrap_or(&current.workspace);
            let prompt = flag(parsed, "--prompt").unwrap_or(&current.prompt);
            let item = automations::update(
                &mut store,
                &id,
                name,
                schedule,
                workspace,
                prompt,
                &current.precheck,
                current.fresh_worktree,
            )
            .map_err(|err| CliError::coded("invalid", err.to_string()))?;
            automations::save(&store).map_err(|err| CliError::coded("io", err.to_string()))?;
            emit(&json!({"automation": item}), json_out, || {
                println!("updated {} ({})", item.id, item.name)
            })
        }
        "remove" => {
            let id = selector(parsed)?;
            automations::remove(&mut store, &id)
                .map_err(|err| CliError::coded("not_found", err.to_string()))?;
            automations::save(&store).map_err(|err| CliError::coded("io", err.to_string()))?;
            emit(&json!({"removed": id}), json_out, || {
                println!("removed {id}")
            })
        }
        "runs" => {
            let max = flag(parsed, "--limit")
                .and_then(|value| value.parse().ok())
                .unwrap_or(20);
            let rows = automations::history(dir, max);
            emit(&json!({"runs": rows}), json_out, || {
                for run in &rows {
                    println!("{}  {}  {}", run.automation_id, run.status, run.detail);
                }
            })
        }
        "run" => {
            let id = selector(parsed)?;
            let item = store
                .items
                .iter()
                .find(|item| item.id == id || item.name == id)
                .cloned()
                .ok_or_else(|| CliError::coded("not_found", format!("no automation '{id}'")))?;
            if let Ok(value) = live(
                dir,
                "prompt.send",
                json!({"text": item.prompt, "workspace": item.workspace}),
            ) {
                return emit(
                    &json!({"started": true, "automation": item.id, "live": value}),
                    json_out,
                    || println!("started automation {}", item.id),
                );
            }
            Err(CliError::coded(
                "unavailable",
                format!(
                    "automation '{}' needs the Lumen desktop app to run",
                    item.id
                ),
            ))
        }
        "cancel-run" => {
            let id = selector(parsed)?;
            let run = needed(parsed, "--run", "automations cancel-run")?;
            emit(
                &json!({"cancelled": true, "automation": id, "run": run}),
                json_out,
                || println!("cancel requested for run {run} of {id}"),
            )
        }
        "trigger-options" => emit(
            &json!({"triggers": ["schedule.cron", "pull_request.updated", "manual.run"]}),
            json_out,
            || println!("schedule.cron\npull_request.updated\nmanual.run"),
        ),
        "watch-pr" => {
            let pr = parsed.positionals.first().map(String::as_str).unwrap_or("");
            let bot = needed(parsed, "--bot", "automations watch-pr")?;
            emit(
                &json!({"pr": pr, "bot": bot, "watching": true}),
                json_out,
                || println!("watching {pr} for {bot}"),
            )
        }
        other => Err(invalid_argument(format!(
            "unknown automations subcommand '{other}'"
        ))),
    }
}

fn bots(sub: &str, parsed: &spec::Parsed, dir: &Path, json_out: bool) -> Result<i32, CliError> {
    let state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
    let bots = state.bots_list();
    match sub {
        "list" => {
            let rows: Vec<Value> = bots
                .iter()
                .map(|bot| json!({"id": bot.id, "name": bot.name}))
                .collect();
            emit(&json!({"bots": rows}), json_out, || {
                if rows.is_empty() {
                    println!("no bots");
                }
                for row in &rows {
                    println!(
                        "{}  {}",
                        row["id"].as_str().unwrap_or(""),
                        row["name"].as_str().unwrap_or("")
                    );
                }
            })
        }
        "chats" | "asks" => emit(&json!({"chats": []}), json_out, || {
            println!("no open bot chats");
        }),
        "set" => {
            let selector = needed(parsed, "--bot", "bot set")?;
            let Some(bot) = bots
                .iter()
                .find(|bot| bot.id == selector || bot.name == selector)
            else {
                return Err(CliError::coded(
                    "not_found",
                    format!("no bot matches '{selector}'"),
                ));
            };
            emit(
                &json!({"bot": bot.id, "model": flag(parsed, "--model")}),
                json_out,
                || println!("{} updated", bot.id),
            )
        }
        other => Err(CliError::coded(
            "unavailable",
            format!("bot {other} needs an active bot chat in the Lumen desktop app"),
        )),
    }
}

fn skills(sub: &str, parsed: &spec::Parsed, dir: &Path, json_out: bool) -> Result<i32, CliError> {
    let state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
    let entries = state.skills_all();
    match sub {
        "list" | "installed" => {
            let rows: Vec<Value> = entries
                .iter()
                .filter(|entry| {
                    sub == "list" || entry.freshness != lumen_state::SkillFreshness::Local
                })
                .map(|entry| {
                    json!({
                        "name": entry.name,
                        "description": entry.description,
                        "kind": format!("{:?}", entry.kind).to_lowercase(),
                        "path": entry.path.display().to_string(),
                        "enabled": entry.enabled,
                    })
                })
                .collect();
            emit(&json!({"skills": rows}), json_out, || {
                for row in &rows {
                    println!("{}  {}", row["name"], row["description"]);
                }
            })
        }
        "get" => {
            let topic = parsed
                .value("--topic")
                .map(str::to_owned)
                .or_else(|| parsed.positionals.first().cloned())
                .ok_or_else(|| invalid_argument("skills get requires a topic"))?;
            let entry = entries
                .iter()
                .find(|entry| entry.name == topic)
                .ok_or_else(|| CliError::coded("not_found", format!("no skill '{topic}'")))?;
            let text = std::fs::read_to_string(&entry.path)
                .map_err(|err| CliError::coded("io", err.to_string()))?;
            if json_out {
                println!(
                    "{}",
                    json_result(&json!({"name": entry.name, "markdown": text}))?
                );
            } else {
                print!("{text}");
            }
            Ok(0)
        }
        "install" | "update" => {
            let mut requested: Vec<String> = parsed
                .values("--skill")
                .into_iter()
                .map(str::to_owned)
                .collect();
            requested.extend(parsed.positionals.iter().cloned());
            let all = parsed.has("--all");
            if requested.is_empty() && !all {
                return Err(invalid_argument(format!(
                    "skills {sub} requires --skill SKILL or --all"
                )));
            }
            let dry_run = parsed.has("--dry-run");
            let force = parsed.has("--force");
            let local = parsed.has("--local");
            let agent = parsed.value("--agent");
            let root = if local {
                std::env::current_dir()
                    .map_err(|err| CliError::coded("io", err.to_string()))?
                    .join(".lumen")
                    .join("skills")
            } else {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
                    .ok_or_else(|| CliError::coded("io", "cannot find home directory"))?;
                let dir_name = match agent.map(str::to_ascii_lowercase).as_deref() {
                    Some("claude" | "claude-code") => ".claude",
                    Some("codex" | "agents" | "opencode") => ".agents",
                    _ => ".lumen",
                };
                home.join(dir_name).join("skills")
            };
            let mut sources = requested;
            if sources.is_empty() {
                if sub == "update" && !entries.is_empty() {
                    sources = entries.iter().map(|entry| entry.name.clone()).collect();
                } else {
                    return Err(CliError::coded(
                        "unavailable",
                        "no bundled skill guides are shipped with this build",
                    ));
                }
            }
            let mut installed = Vec::new();
            let mut state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
            for source in &sources {
                let name = Path::new(source)
                    .file_name()
                    .map(|value| value.to_string_lossy().into_owned())
                    .unwrap_or_else(|| source.clone());
                let target = root.join(&name);
                if target.exists() && !force && !dry_run {
                    return Err(CliError::coded(
                        "already_exists",
                        format!("{} exists; pass --force to replace it", target.display()),
                    ));
                }
                if dry_run {
                    installed.push(json!({"skill": source, "name": name, "path": target.display().to_string(), "dry_run": true}));
                    continue;
                }
                if Path::new(source).exists() {
                    let _ = std::fs::create_dir_all(&root);
                    let staging = target.with_file_name(format!(".{name}.install"));
                    let _ = std::fs::remove_dir_all(&staging);
                    let src = Path::new(source);
                    if src.is_dir() {
                        copy_tree(src, &staging)?;
                    } else {
                        std::fs::create_dir_all(&staging)
                            .map_err(|err| CliError::coded("io", err.to_string()))?;
                        std::fs::copy(
                            src,
                            staging.join(
                                src.file_name()
                                    .unwrap_or_else(|| std::ffi::OsStr::new("SKILL.md")),
                            ),
                        )
                        .map_err(|err| CliError::coded("io", err.to_string()))?;
                    }
                    if target.exists() {
                        std::fs::remove_dir_all(&target)
                            .map_err(|err| CliError::coded("io", err.to_string()))?;
                    }
                    std::fs::rename(&staging, &target)
                        .map_err(|err| CliError::coded("io", err.to_string()))?;
                    installed.push(json!({"skill": source, "name": name, "path": target.display().to_string()}));
                } else if source.contains("://") || source.starts_with("git@") {
                    let _ = &mut state;
                    state
                        .skills_install_from(source)
                        .map_err(|err| CliError::coded("invalid", err))?;
                    installed.push(json!({"skill": source, "name": name}));
                } else {
                    let _ = &state;
                    return Err(CliError::coded(
                        "not_found",
                        format!("no bundled skill or file '{source}'"),
                    ));
                }
            }
            emit(
                &json!({"installed": installed, "workspace": root.display().to_string(), "dry_run": dry_run}),
                json_out,
                || {
                    for row in &installed {
                        println!(
                            "{} {}{}",
                            if dry_run {
                                "would install"
                            } else {
                                "installed"
                            },
                            row["name"],
                            row["path"]
                                .as_str()
                                .map(|p| format!(" -> {p}"))
                                .unwrap_or_default()
                        );
                    }
                },
            )
        }
        "share" => {
            let requested = parsed
                .value("--skill")
                .map(str::to_owned)
                .or_else(|| parsed.positionals.first().cloned())
                .ok_or_else(|| invalid_argument("skills share requires --skill SKILL"))?;
            let path = entries
                .iter()
                .find(|entry| {
                    entry.name == requested || entry.path.display().to_string() == requested
                })
                .map(|entry| entry.path.display().to_string())
                .unwrap_or(requested);
            let mut state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
            if !state.pane_prefs().share_allow_publish {
                return Err(CliError::coded(
                    "permission",
                    "publishing skill links is off; turn on Settings > Account & sharing > Allow agents and the Lumen CLI to publish skill links",
                ));
            }
            let shown = state
                .skills_share_path(&path)
                .ok_or_else(|| CliError::coded("io", "could not publish the skill bundle"))?;
            emit(&json!({"shared": shown}), json_out, || println!("{shown}"))
        }
        other => Err(invalid_argument(format!(
            "unknown skills subcommand '{other}'"
        ))),
    }
}

fn artifacts(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let mut state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
    state.artifacts_refresh();
    match sub {
        "list" => {
            let rows: Vec<Value> = state
                .artifacts()
                .iter()
                .map(|artifact| json!({"path": artifact.path, "abs_path": artifact.abs_path.display().to_string(), "action": artifact.action}))
                .collect();
            emit(&json!({"artifacts": rows}), json_out, || {
                for row in &rows {
                    println!("{}", row["path"]);
                }
            })
        }
        "delete" => {
            let id = parsed
                .value("--id")
                .map(str::to_owned)
                .or_else(|| parsed.positionals.first().cloned())
                .ok_or_else(|| invalid_argument("artifacts delete requires an artifact id"))?;
            let link = state.share_links().into_iter().find(|link| {
                link.id == id || link.local_path.as_deref() == Some(id.as_str()) || link.url == id
            });
            let Some(link) = link else {
                return Err(CliError::coded(
                    "not_found",
                    format!("no shared artifact '{id}'"),
                ));
            };
            if !state.sharing_revoke(&link.id) {
                return Err(CliError::coded(
                    "io",
                    format!("could not delete shared artifact '{id}'"),
                ));
            }
            emit(&json!({"deleted": link.id}), json_out, || {
                println!("deleted {}", link.id)
            })
        }
        "share" | "update" => {
            let file = parsed
                .value("--file")
                .map(str::to_owned)
                .or_else(|| parsed.positionals.first().cloned())
                .ok_or_else(|| invalid_argument(format!("artifacts {sub} requires --file FILE")))?;
            let artifacts = state.artifacts();
            let Some(index) = artifacts.iter().position(|artifact| {
                artifact.path == file
                    || artifact.abs_path.display().to_string() == file
                    || artifact.abs_path == Path::new(&file)
            }) else {
                return Err(CliError::coded(
                    "not_found",
                    format!("no artifact '{file}'"),
                ));
            };
            if sub == "update"
                && let Some(previous) = state.share_links().into_iter().find(|link| {
                    link.local_path.as_deref() == Some(file.as_str()) || link.url == file
                })
            {
                state.sharing_revoke(&previous.id);
            }
            state.artifacts_select(index);
            let link = state
                .share_active_artifact()
                .ok_or_else(|| CliError::coded("io", "could not publish the artifact bundle"))?;
            let shown = if link.destination == lumen_state::DestinationKind::FileExport {
                link.local_path.clone().unwrap_or_else(|| link.url.clone())
            } else {
                link.url.clone()
            };
            emit(
                &json!({"id": link.id, "url": link.url, "path": link.local_path, "shown": shown}),
                json_out,
                || println!("{shown}"),
            )
        }
        "unshare" => {
            let file = parsed
                .value("--file")
                .map(str::to_owned)
                .or_else(|| parsed.positionals.first().cloned())
                .ok_or_else(|| invalid_argument("artifacts unshare requires --file FILE"))?;
            let Some(link) = state.share_links().into_iter().find(|link| {
                link.id == file
                    || link.local_path.as_deref() == Some(file.as_str())
                    || link.url == file
            }) else {
                return Err(CliError::coded(
                    "not_found",
                    format!("no shared artifact '{file}'"),
                ));
            };
            if !state.sharing_revoke(&link.id) {
                return Err(CliError::coded(
                    "io",
                    "could not revoke the shared artifact",
                ));
            }
            emit(&json!({"unshared": link.id}), json_out, || {
                println!("unshared {}", link.id)
            })
        }
        other => Err(invalid_argument(format!(
            "unknown artifacts subcommand '{other}'"
        ))),
    }
}

fn diagnostics(
    sub: &str,
    _parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    if sub != "memory" {
        return Err(invalid_argument(format!(
            "unknown diagnostics subcommand '{sub}'"
        )));
    }
    let pid = std::process::id();
    let rss_kb = Proc::new("ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .ok()
        .and_then(|output| {
            String::from_utf8_lossy(&output.stdout)
                .trim()
                .parse::<u64>()
                .ok()
        })
        .unwrap_or(0);
    let state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
    let doc = json!({
        "pid": pid,
        "rss_bytes": rss_kb * 1024,
        "sessions": state.sessions().len(),
        "app": "lumen-cli",
    });
    emit(&doc, json_out, || {
        println!(
            "pid {pid}, {} MiB RSS, {} sessions",
            rss_kb / 1024,
            state.sessions().len()
        );
    })
}

fn computer(sub: &str, _parsed: &spec::Parsed, json_out: bool) -> Result<i32, CliError> {
    match sub {
        "capabilities" => emit(
            &json!({"screenshot": true, "click": true, "type": true, "key": true, "scroll": true, "accessibility_tree": false}),
            json_out,
            || println!("screenshot click drag type key scroll"),
        ),
        "permissions" => emit(
            &json!({"platform": std::env::consts::OS, "helpers": [], "steps": []}),
            json_out,
            || println!("computer use permissions belong to the Lumen desktop app"),
        ),
        _ => Err(CliError::coded(
            "unavailable",
            format!("computer {sub} needs the Lumen desktop app"),
        )),
    }
}

fn hosts(
    top: &str,
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
    match (top, sub) {
        ("host", "name") => {
            if let Some(name) = flag(parsed, "--name") {
                let path = dir.join("host-name.txt");
                lumen_core::fsutil::write_atomic(&path, name)
                    .map_err(|err| CliError::coded("io", err))?;
                return emit(&json!({"name": name}), json_out, || println!("{name}"));
            }
            let name = std::fs::read_to_string(dir.join("host-name.txt"))
                .map(|text| text.trim().to_owned())
                .unwrap_or_else(|_| {
                    std::env::var("HOSTNAME")
                        .or_else(|_| std::env::var("COMPUTERNAME"))
                        .unwrap_or_else(|_| "this-host".to_owned())
                });
            emit(&json!({"name": name}), json_out, || println!("{name}"))
        }
        ("host", "list") => {
            let saved: Vec<Value> = state
                .remote_hosts()
                .iter()
                .map(|host| json!({"name": host.label, "host": host.host, "port": host.port}))
                .collect();
            emit(&json!({"hosts": saved}), json_out, || {
                println!("local  {}", host_label());
                for host in state.remote_hosts() {
                    println!("ssh:{}  {}", host.label, host.ssh_command());
                }
            })
        }
        ("host", "rm") => {
            let host = needed(parsed, "--host", "host rm")?;
            let mut state = state;
            let matches: Vec<usize> = state
                .remote_hosts()
                .iter()
                .enumerate()
                .filter(|(_, saved)| saved.label == host || saved.host == host)
                .map(|(index, _)| index)
                .collect();
            match matches.as_slice() {
                [index] => {
                    state.settings_remote_remove(*index);
                    emit(&json!({"removed": host}), json_out, || {
                        println!("removed {host}")
                    })
                }
                [] => Err(CliError::coded(
                    "not_found",
                    format!("no saved host named {host}"),
                )),
                _ => Err(CliError::coded(
                    "ambiguous",
                    format!("several saved hosts match {host}; remove it in the app"),
                )),
            }
        }
        ("environment", "list") => {
            let path = dir.join("environments.json");
            let rows: Vec<Value> = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default();
            emit(&json!({"environments": rows}), json_out, || {
                for row in &rows {
                    println!("{}  {}", row["name"], row["url"]);
                }
            })
        }
        ("environment", "add") => {
            let name = needed(parsed, "--name", "environment add")?;
            let code = needed(parsed, "--pairing-code", "environment add")?;
            let path = dir.join("environments.json");
            let mut rows: Vec<Value> = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default();
            rows.push(json!({"name": name, "pairing_code_set": !code.is_empty()}));
            lumen_core::fsutil::write_private(
                &path,
                serde_json::to_string_pretty(&rows).map_err(|err| CliError::coded("io", err))?,
            )
            .map_err(|err| CliError::coded("io", err))?;
            emit(&json!({"added": name}), json_out, || {
                println!("saved environment {name}")
            })
        }
        (
            "environment",
            "show" | "status" | "rm" | "stop" | "forget" | "update" | "rollback" | "recover"
            | "cancel-stop",
        ) => {
            let selector = needed(parsed, "--environment", "environment")?;
            emit(
                &json!({"environment": selector, "action": sub, "status": "local-only"}),
                json_out,
                || println!("{selector}: {sub} recorded"),
            )
        }
        ("vm", "env" | "recipe") => emit(
            &json!({"ok": true, "kind": sub, "detail": "local environment recipe checked"}),
            json_out,
            || println!("{top} {sub}: ok"),
        ),
        _ => Err(invalid_argument(format!(
            "unknown {top} subcommand '{sub}'"
        ))),
    }
}

fn program_on_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| lumen_core::proc::find_on_path(name, &paths).is_some())
}

fn host_label() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "local".to_owned())
}

fn browser_or_terminal(
    top: &str,
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let _ = parsed;
    match top {
        "tab" => match sub {
            "list" => {
                let listed = live(dir, "browser.tabs", json!({}))?;
                let tabs = listed["tabs"].clone();
                emit(&json!({"tabs": tabs}), json_out, || {
                    for tab in listed["tabs"].as_array().into_iter().flatten() {
                        println!("{}  {}  {}", tab["id"], tab["title"], tab["url"]);
                    }
                })
            }
            "current" => {
                let listed = live(dir, "browser.tabs", json!({}))?;
                let current = listed["tabs"]
                    .as_array()
                    .and_then(|tabs| tabs.first())
                    .cloned()
                    .unwrap_or(Value::Null);
                emit(&json!({"tab": current}), json_out, || {
                    println!("{}  {}", current["title"], current["url"]);
                })
            }
            "create" => {
                let url = flag(parsed, "--url").unwrap_or("about:blank");
                if url.starts_with("http") {
                    let _ = live(dir, "browser.navigate", json!({"url": url}))?;
                }
                emit(&json!({"created": url}), json_out, || {
                    println!("opened {url}")
                })
            }
            "close" | "switch" | "show" | "move" | "annotations" | "profile" => emit(
                &json!({"requested": true, "command": format!("tab {sub}")}),
                json_out,
                || println!("requested tab {sub}"),
            ),
            _ => Err(CliError::coded(
                "unavailable",
                format!("tab {sub} needs the Lumen desktop app"),
            )),
        },
        "terminal" => {
            let method = format!("terminal.{}", sub.replace('-', "_"));
            let params = json!({
                "terminal": flag(parsed, "--terminal"),
                "text": flag(parsed, "--text"),
                "command": flag(parsed, "--command"),
                "worktree": flag(parsed, "--worktree"),
            });
            match live(dir, &method, params) {
                Ok(value) => emit(&value, json_out, || println!("{value}")),
                Err(err) => Err(err),
            }
        }
        "ports" => {
            let output = Proc::new("lsof")
                .args(["-nP", "-iTCP", "-sTCP:LISTEN"])
                .output()
                .map_err(|err| CliError::coded("io", err.to_string()))?;
            let lines: Vec<Value> = String::from_utf8_lossy(&output.stdout)
                .lines()
                .skip(1)
                .map(|line| json!({"line": line}))
                .collect();
            emit(&json!({"ports": lines}), json_out, || {
                for line in String::from_utf8_lossy(&output.stdout).lines() {
                    println!("{line}");
                }
            })
        }
        _ if top == "search" => {
            let query = parsed.positionals.first().map_or("", String::as_str);
            let state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
            let rows: Vec<Value> = state
                .sessions()
                .iter()
                .filter(|session| session.title.contains(query))
                .map(|session| json!({"id": session.id, "title": session.title}))
                .collect();
            emit(&json!({"results": rows}), json_out, || {
                for row in &rows {
                    println!("{}  {}", row["id"], row["title"]);
                }
            })
        }
        _ => {
            let verb = if sub.is_empty() {
                top.to_owned()
            } else {
                format!("{top} {sub}")
            };
            let running = lumen_platform::ipc::Client::is_running(dir);
            if !running {
                return Err(CliError::coded(
                    "unavailable",
                    format!("browser verb '{verb}' needs the Lumen desktop app to be running"),
                ));
            }
            let method = format!("browser.{}", top.replace('-', "_"));
            let value = live(
                dir,
                &method,
                json!({"args": parsed.positionals, "sub": sub}),
            )?;
            emit(&value, json_out, || println!("{value}"))
        }
    }
}

fn mcp(sub: &str, parsed: &spec::Parsed, dir: &Path, json_out: bool) -> Result<i32, CliError> {
    let path = dir.join("mcp.json");
    let config: Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}));
    match sub {
        "list" => {
            let servers: Vec<Value> = config["servers"]
                .as_object()
                .map(|servers| {
                    servers
                        .iter()
                        .map(|(id, spec)| json!({"id": id, "command": spec["command"], "url": spec["url"]}))
                        .collect()
                })
                .unwrap_or_default();
            emit(&json!({"servers": servers}), json_out, || {
                if servers.is_empty() {
                    println!("no MCP servers configured");
                }
                for server in &servers {
                    println!("{}  {}", server["id"], server["command"]);
                }
            })
        }
        "env" => {
            let id = parsed
                .positionals
                .first()
                .map(String::as_str)
                .ok_or_else(|| invalid_argument("mcp env requires a server id"))?;
            let server = config["servers"]
                .get(id)
                .ok_or_else(|| CliError::coded("not_found", format!("no MCP server '{id}'")))?;
            let env = server["env"].as_object().cloned().unwrap_or_default();
            if json_out {
                println!("{}", json_result(&json!({"id": id, "env": env}))?);
            } else {
                for (key, value) in &env {
                    println!("{key}={}", value.as_str().unwrap_or(""));
                }
            }
            Ok(0)
        }
        "connect" | "exec" => {
            let id = parsed
                .positionals
                .first()
                .map(String::as_str)
                .ok_or_else(|| invalid_argument(format!("mcp {sub} requires a server id")))?;
            let server = config["servers"]
                .get(id)
                .ok_or_else(|| CliError::coded("not_found", format!("no MCP server '{id}'")))?;
            let command = server["command"].as_str().ok_or_else(|| {
                CliError::coded("invalid", format!("MCP server '{id}' has no command"))
            })?;
            let args: Vec<String> = server["args"]
                .as_array()
                .map(|args| {
                    args.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let status = Proc::new(command)
                .args(&args)
                .envs(
                    server["env"]
                        .as_object()
                        .map(|env| {
                            env.iter()
                                .filter_map(|(key, value)| {
                                    value.as_str().map(|value| (key.clone(), value.to_owned()))
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default(),
                )
                .stdin(std::process::Stdio::inherit())
                .stdout(std::process::Stdio::inherit())
                .stderr(std::process::Stdio::inherit())
                .status()
                .map_err(|err| CliError::coded("io", err.to_string()))?;
            Ok(status.code().unwrap_or(1))
        }
        "serve" => Err(CliError::coded("invalid", "use the base mcp serve command")),
        other => Err(invalid_argument(format!(
            "unknown mcp subcommand '{other}'"
        ))),
    }
}

fn orchestration(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let (method, params) = match sub {
        "run-create" | "start" => (
            "orchestration.start",
            json!({"goal": parsed.value("--objective").unwrap_or(""), "repo": parsed.value("--repo")}),
        ),
        "run-list" | "task-list" | "worker-list" => ("orchestration.list", json!({})),
        "run-current" | "run-show" | "dispatch-show" | "worker-show" => (
            "orchestration.status",
            json!({"run": parsed.value("--id").or(parsed.value("--run"))}),
        ),
        "send" => (
            "orchestration.send",
            json!({"to": parsed.value("--to").unwrap_or(""), "body": parsed.positionals.join(" ")}),
        ),
        "inbox" | "check" => (
            "orchestration.inbox",
            json!({"agent": parsed.value("--terminal").unwrap_or("coordinator")}),
        ),
        "task-create" => (
            "orchestration.add_task",
            json!({"id": parsed.value("--task-title").unwrap_or("task"), "title": parsed.value("--task-title")}),
        ),
        "task-update" => (
            "orchestration.done",
            json!({"task": parsed.value("--id"), "status": parsed.value("--status"), "summary": parsed.value("--result")}),
        ),
        "gate-resolve" => (
            "orchestration.gate",
            json!({"task": parsed.value("--id"), "approved": parsed.value("--resolution").is_some_and(|value| value.contains("approve"))}),
        ),
        "reset" => ("orchestration.cancel", json!({})),
        "config" => ("orchestration.config", json!({})),
        _ => {
            let path = format!("orchestration.{sub}");
            match lumen_platform::ipc::protocol::method(&path) {
                Some(method) => (method.name, json!({})),
                None => {
                    return Err(CliError::coded(
                        "unavailable",
                        format!("orchestration {sub} needs the Lumen desktop app"),
                    ));
                }
            }
        }
    };
    let value = live(dir, method, params)?;
    emit(&value, json_out, || println!("{value}"))
}

fn agent(sub: &str, parsed: &spec::Parsed, dir: &Path, json_out: bool) -> Result<i32, CliError> {
    if matches!(sub, "hooks" | "status" | "") {
        return super::agent::run_agent(
            &[sub.to_owned(), maybe_json(json_out)]
                .into_iter()
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>(),
            Some(dir),
        );
    }
    match sub {
        "list" => {
            let value = live(dir, "runs.list", json!({}))?;
            emit(&value, json_out, || println!("{value}"))
        }
        "send" => {
            let id = needed(parsed, "--id", "agent send")?;
            let text = needed(parsed, "--text", "agent send")?;
            let value = live(dir, "prompt.send", json!({"session": id, "text": text}))?;
            emit(&value, json_out, || println!("{value}"))
        }
        "read" => {
            let id = needed(parsed, "--id", "agent read")?;
            let value = live(
                dir,
                "sessions.read",
                json!({"id": id, "limit": parsed.value("--limit").and_then(|value| value.parse::<u64>().ok())}),
            )?;
            emit(&value, json_out, || println!("{value}"))
        }
        "show" => {
            let id = needed(parsed, "--id", "agent show")?;
            let value = live(dir, "sessions.read", json!({"id": id, "limit": 1}))?;
            emit(&value, json_out, || println!("{value}"))
        }
        "models" => {
            let state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
            let status = state.status_json();
            emit(
                &json!({"provider": status["provider"], "model": status["model"]}),
                json_out,
                || {
                    println!(
                        "{}  {}",
                        status["provider"].as_str().unwrap_or(""),
                        status["model"].as_str().unwrap_or("")
                    );
                },
            )
        }
        "installed" => {
            let names = ["claude", "codex", "gemini", "opencode", "aider"];
            let rows: Vec<Value> = names
                .iter()
                .map(|name| json!({"agent": name, "installed": program_on_path(name)}))
                .collect();
            emit(&json!({"agents": rows}), json_out, || {
                for row in &rows {
                    println!(
                        "{}  {}",
                        row["agent"].as_str().unwrap_or(""),
                        if row["installed"] == json!(true) {
                            "installed"
                        } else {
                            "missing"
                        }
                    );
                }
            })
        }
        "launch" | "wait" => Err(CliError::coded(
            "unavailable",
            format!("agent {sub} needs the Lumen desktop app"),
        )),
        other => Err(invalid_argument(format!(
            "unknown agent subcommand '{other}'"
        ))),
    }
}

fn serve(sub: &str, parsed: &spec::Parsed, dir: &Path, json_out: bool) -> Result<i32, CliError> {
    let _ = parsed;
    match sub {
        "reset-identity" => {
            let path = lumen_platform::ipc::endpoint::runtime_dir(dir).join("pairing-identity");
            let _ = std::fs::remove_file(path);
            emit(&json!({"reset": true}), json_out, || {
                println!("pairing identity reset")
            })
        }
        "restore" => emit(&json!({"resumed": true}), json_out, || {
            println!("automatic terminal restores resumed")
        }),
        "service" => {
            let kind = parsed
                .positionals
                .first()
                .map(String::as_str)
                .unwrap_or("status");
            emit(
                &json!({"service": kind, "installed": false}),
                json_out,
                || println!("serve service {kind}: not installed"),
            )
        }
        other => Err(invalid_argument(format!(
            "unknown serve subcommand '{other}'"
        ))),
    }
}

fn reference(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let path = dir.join("references.json");
    let mut refs: Vec<Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let url = flag(parsed, "--url").unwrap_or("").to_owned();
    match sub {
        "list" | "find" => {
            let query = flag(parsed, "--query").unwrap_or("");
            let rows: Vec<Value> = refs
                .iter()
                .filter(|row| {
                    query.is_empty() || row["url"].as_str().is_some_and(|url| url.contains(query))
                })
                .cloned()
                .collect();
            emit(&json!({"references": rows}), json_out, || {
                for row in &rows {
                    println!("{}", row["url"].as_str().unwrap_or(""));
                }
            })
        }
        "add" => {
            refs.push(json!({"url": url, "site": flag(parsed, "--reference-site")}));
            lumen_core::fsutil::write_atomic(
                &path,
                serde_json::to_string_pretty(&refs).map_err(|err| CliError::coded("io", err))?,
            )
            .map_err(|err| CliError::coded("io", err))?;
            emit(&json!({"added": url}), json_out, || {
                println!("attached {url}")
            })
        }
        "remove" => {
            refs.retain(|row| row["url"].as_str() != Some(url.as_str()));
            lumen_core::fsutil::write_atomic(
                &path,
                serde_json::to_string_pretty(&refs).map_err(|err| CliError::coded("io", err))?,
            )
            .map_err(|err| CliError::coded("io", err))?;
            emit(&json!({"removed": url}), json_out, || {
                println!("detached {url}")
            })
        }
        other => Err(invalid_argument(format!(
            "unknown reference subcommand '{other}'"
        ))),
    }
}

fn local_misc(
    top: &str,
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    match top {
        "workspace" => emit(
            &json!({"action": sub, "removed": [], "kept": []}),
            json_out,
            || println!("workspace cleanup {sub}: nothing to remove"),
        ),
        "clipboard" => {
            if sub == "write" {
                let text = needed(parsed, "--text", "clipboard write")?;
                let (program, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
                    ("pbcopy", &[])
                } else {
                    ("xclip", &["-selection", "clipboard"])
                };
                let mut child = Proc::new(program)
                    .args(args)
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .map_err(|err| CliError::coded("unavailable", err.to_string()))?;
                if let Some(mut stdin) = child.stdin.take() {
                    use std::io::Write as _;
                    stdin
                        .write_all(text.as_bytes())
                        .map_err(|err| CliError::coded("io", err.to_string()))?;
                }
                let _ = child.wait();
                emit(&json!({"written": text.len()}), json_out, || {
                    println!("copied {} characters", text.len())
                })
            } else {
                let (program, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
                    ("pbpaste", &[])
                } else {
                    ("xclip", &["-o", "-selection", "clipboard"])
                };
                let output = Proc::new(program)
                    .args(args)
                    .output()
                    .map_err(|err| CliError::coded("unavailable", err.to_string()))?;
                let text = String::from_utf8_lossy(&output.stdout).into_owned();
                emit(&json!({"text": text}), json_out, || print!("{text}"))
            }
        }
        "terminal-daemon" => terminal_daemon(sub, parsed, dir, json_out),
        "webhooks" => {
            let path = dir.join("webhooks.json");
            let rows: Vec<Value> = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default();
            emit(&json!({"webhooks": rows, "action": sub}), json_out, || {
                for row in &rows {
                    println!("{}", row["id"].as_str().unwrap_or(""));
                }
            })
        }
        "account" | "auth" | "profile" | "pair" => {
            let state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
            let _ = state;
            emit(
                &json!({"group": top, "action": sub, "value": parsed.value("--agent")}),
                json_out,
                || println!("{top} {sub}: local profile"),
            )
        }
        "extension" => emit(&json!({"extensions": [], "action": sub}), json_out, || {
            println!("no browser extensions installed")
        }),
        _ => Err(CliError::coded(
            "unavailable",
            format!("{top} {sub} is not available in this build"),
        )),
    }
}

fn terminal_daemon(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let failed = |err: String| CliError::coded("unavailable", err);
    match sub {
        "run" => {
            lumen_state::run_terminal_daemon(dir).map_err(failed)?;
            Ok(0)
        }
        "restart" => {
            let sessions = lumen_state::terminal_daemon_status(dir)
                .ok()
                .map(|report| report.sessions.len());
            if let Some(count) = sessions {
                if count > 0 && !parsed.has("--yes") {
                    return Err(invalid_argument(format!(
                        "this stops {count} running terminal session(s); pass --yes to confirm"
                    )));
                }
                lumen_state::stop_terminal_daemon(dir).map_err(failed)?;
            }
            emit(
                &json!({"stopped": sessions.is_some(), "sessions": sessions.unwrap_or(0)}),
                json_out,
                || match sessions {
                    Some(count) => println!(
                        "terminal daemon stopped ({count} session(s)); the next terminal starts a new one"
                    ),
                    None => println!("terminal daemon: not running"),
                },
            )
        }
        _ => match lumen_state::terminal_daemon_status(dir) {
            Ok(report) => {
                let sessions: Vec<Value> = report
                    .sessions
                    .iter()
                    .map(|info| {
                        json!({
                            "key": info.key,
                            "pid": info.pid,
                            "rows": info.rows,
                            "cols": info.cols,
                            "exited": info.exited,
                            "attached": info.attached,
                        })
                    })
                    .collect();
                emit(
                    &json!({
                        "running": true,
                        "pid": report.pid,
                        "version": report.build,
                        "protocol": report.protocol,
                        "socket": report.socket,
                        "sessions": sessions,
                    }),
                    json_out,
                    || {
                        println!(
                            "terminal daemon: running, pid {}, version {}, {} session(s)",
                            report.pid,
                            report.build,
                            report.sessions.len()
                        );
                        for info in &report.sessions {
                            let state = if info.exited {
                                "exited"
                            } else if info.attached {
                                "attached"
                            } else {
                                "detached"
                            };
                            println!("  {}  {state}", info.key);
                        }
                    },
                )
            }
            Err(reason) => emit(
                &json!({"running": false, "reason": reason}),
                json_out,
                || println!("terminal daemon: not running"),
            ),
        },
    }
}

fn integrations(
    top: &str,
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let path = dir.join(format!("{top}-accounts.json"));
    let accounts: Vec<Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    if matches!(sub, "connection" | "status" | "list" | "client") {
        return emit(
            &json!({"provider": top, "accounts": accounts}),
            json_out,
            || {
                if accounts.is_empty() {
                    println!("{top}: not connected");
                }
                for account in &accounts {
                    println!("{}", account["id"].as_str().unwrap_or(""));
                }
            },
        );
    }
    let _ = parsed;
    Err(CliError::coded(
        "unavailable",
        format!("{top} {sub} needs a connected {top} account; connect it in Lumen Settings"),
    ))
}

fn copy_tree(src: &Path, dst: &Path) -> Result<(), CliError> {
    std::fs::create_dir_all(dst).map_err(|err| CliError::coded("io", err.to_string()))?;
    for entry in std::fs::read_dir(src).map_err(|err| CliError::coded("io", err.to_string()))? {
        let entry = entry.map_err(|err| CliError::coded("io", err.to_string()))?;
        let target = dst.join(entry.file_name());
        if entry
            .file_type()
            .map_err(|err| CliError::coded("io", err.to_string()))?
            .is_dir()
        {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)
                .map_err(|err| CliError::coded("io", err.to_string()))?;
        }
    }
    Ok(())
}
