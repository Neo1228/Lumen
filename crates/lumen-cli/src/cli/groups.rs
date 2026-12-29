//! Native handlers for the extended command surface (repos, tabs, terminals, automations,
//! bots, skills, artifacts, computer use, diagnostics and the browser automation verbs).
//! Every group validates its arguments through the shared command table and returns the same
//! JSON envelope and exit codes as the base commands.

use std::path::{Path, PathBuf};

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

pub(super) fn needed<'a>(
    parsed: &'a spec::Parsed,
    name: &str,
    what: &str,
) -> Result<&'a str, CliError> {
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

/// Dispatch one extended command group. Every verb the table lists does its work here or fails.
pub(super) fn run_group(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let Some((command, used)) = spec::find(args) else {
        return Err(unknown(args));
    };
    let parsed = spec::parse(command, &args[used..])?;
    let json_out = parsed.has("--json");
    let out = Out(json_out);
    let dir = data_dir(dir);
    let top = command.path[0];
    let rest = &command.path[1..];
    let sub = rest.first().copied().unwrap_or("");
    let state = || lumen_state::State::headless_with_data_dir(dir.clone());
    match top {
        "repo" => repo(sub, &parsed, &dir, json_out),
        "file" => file_extra(sub, &parsed, &dir, json_out),
        "project" => project(sub, &parsed, &dir, json_out),
        "worktree" if sub == "group" => {
            super::task::run(rest.get(1).copied().unwrap_or(""), &parsed, &dir, json_out)
        }
        "worktree" => worktree(sub, args, &parsed, &dir, json_out),
        "automations" => automations(sub, &parsed, &dir, json_out),
        "bot" => bots(&dir, out),
        "skills" => skills(sub, &parsed, &dir, json_out),
        "artifacts" => artifacts(sub, &parsed, &dir, json_out),
        "diagnostics" => diagnostics(&dir, json_out),
        "computer" => super::tools::run_computer(sub, &parsed, &dir, out),
        "goto" | "snapshot" | "click" | "type" | "screenshot" | "eval" | "wait" | "network"
        | "tab" => super::tools::run_browser(command.path, &parsed, &dir, out),
        "back" | "forward" | "reload" => {
            let value = live(&dir, &format!("browser.{top}"), json!({}))?;
            out.emit(&value, || println!("{value}"))
        }
        "host" => hosts(sub, &parsed, state(), out),
        "terminal" => terminal(sub, &parsed, &dir, out),
        "ports" => ports(out),
        "search" => search(&parsed, &state(), out),
        "clipboard" => clipboard(sub, &parsed, out),
        "terminal-daemon" => terminal_daemon(sub, &parsed, &dir, json_out),
        "mcp" => mcp_list(&dir, out),
        "agent" => agent(sub, &parsed, &dir, json_out),
        "account" => super::accounts::run(sub, &parsed, state(), out),
        "pair" => super::devices::run(sub, &parsed, &dir, out),
        "workspace" => super::cleanup::run(rest.get(1).copied().unwrap_or(""), &parsed, out),
        "linear" | "jira" => super::tracker::run(top, rest, &parsed, out),
        "emulator" => super::emulator::run(sub, &parsed, &dir, json_out),
        other => Err(invalid_argument(format!(
            "unknown command '{other}'. Try: lumen help"
        ))),
    }
}

/// Where a verb's answer goes: `--json` envelope or text.
#[derive(Clone, Copy)]
pub(super) struct Out(bool);

impl Out {
    pub(super) fn emit(self, value: &Value, text: impl FnOnce()) -> Result<i32, CliError> {
        emit(value, self.0, text)
    }
}

fn file_extra(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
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
            let output = lumen_common::proc::command("git")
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
            if !output.status.success() {
                return Err(CliError::coded(
                    "git_failed",
                    String::from_utf8_lossy(&output.stderr).trim().to_owned(),
                ));
            }
            let files: Vec<String> = String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::to_owned)
                .collect();
            for path in &files {
                live(dir, "open.file", json!({ "path": path }))?;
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
        "show" | "set-base-ref" | "search-refs" => {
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
                    let output = lumen_common::proc::command("git")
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
                other => Err(invalid_argument(format!(
                    "unknown repo subcommand '{other}'"
                ))),
            }
        }
        _ => Err(invalid_argument(format!(
            "unknown repo subcommand '{sub}'. Try: lumen repo list"
        ))),
    }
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
        "setup-existing-folder" => {
            let selector = needed(parsed, "--project", "project setup")?;
            let index = store
                .projects
                .iter()
                .position(|project| project.id == selector || project.name == selector)
                .ok_or_else(|| {
                    CliError::coded("not_found", format!("no project matches '{selector}'"))
                })?;
            let path = flag(parsed, "--path").unwrap_or("").to_owned();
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
        "rm" | "create" | "set" | "remove" | "sleep" | "archive" | "settings" | "trust" => {
            let mut forwarded = args.get(1..).unwrap_or(&[]).to_vec();
            if sub == "rm" {
                forwarded[0] = "remove".to_owned();
            }
            super::worktree::run_worktree(&forwarded, Some(dir))
        }
        "current" => {
            let output = lumen_common::proc::command("git")
                .args(["rev-parse", "--show-toplevel"])
                .output()
                .map_err(|err| CliError::coded("git_failed", err.to_string()))?;
            if !output.status.success() {
                return Err(CliError::coded("git_failed", "not inside a git worktree"));
            }
            let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            emit(&json!({"worktree": path}), json_out, || println!("{path}"))
        }
        "list" | "ps" | "show" | "activate" => {
            if sub == "show" || sub == "activate" {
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
        other => Err(invalid_argument(format!(
            "unknown automations subcommand '{other}'"
        ))),
    }
}

fn skills(sub: &str, parsed: &spec::Parsed, dir: &Path, json_out: bool) -> Result<i32, CliError> {
    let mut state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
    let entries = skill_entries(&mut state);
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
                        "needsReview": entry.review.held,
                        "warnings": entry.review.warnings,
                        "tokens": entry.review.tokens,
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
                let home = lumen_core::proc::home_dir()
                    .ok_or_else(|| CliError::coded("io", "cannot find home directory"))?;
                let dir_name = match agent.map(str::to_ascii_lowercase).as_deref() {
                    Some("claude" | "claude-code") => ".claude",
                    Some("codex" | "agents" | "opencode") => ".agents",
                    _ => ".lumen",
                };
                home.join(dir_name).join("skills")
            };
            let sources = requested;
            if sources.is_empty() {
                // Installed names are not sources: nothing to update them from.
                return Err(CliError::coded(
                    "unavailable",
                    "no bundled skill guides are shipped with this build",
                ));
            }
            let mut installed = Vec::new();
            let mut state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
            for source in &sources {
                let fetched = source.contains("://") || source.starts_with("git@");
                if !fetched && !Path::new(source).exists() {
                    return Err(CliError::coded(
                        "not_found",
                        format!("no bundled skill or file '{source}'"),
                    ));
                }
                let (name, target) = skill_target(&root, source)?;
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
                } else {
                    state
                        .skills_install_from(source)
                        .map_err(|err| CliError::coded("invalid", err))?;
                    installed.push(json!({"skill": source, "name": name}));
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
        "remove" => {
            let requested = parsed
                .value("--skill")
                .map(str::to_owned)
                .or_else(|| parsed.positionals.first().cloned())
                .ok_or_else(|| invalid_argument("skills remove requires --skill SKILL"))?;
            let matches: Vec<String> = entries
                .iter()
                .filter(|entry| {
                    entry.name == requested || entry.path.display().to_string() == requested
                })
                .map(|entry| entry.path.to_string_lossy().into_owned())
                .collect();
            let path = match matches.as_slice() {
                [only] => only,
                [] => {
                    return Err(CliError::coded(
                        "not_found",
                        format!("no skill '{requested}'"),
                    ));
                }
                _ => {
                    return Err(invalid_argument(format!(
                        "several skills are named '{requested}'; pass one path: {}",
                        matches.join(", ")
                    )));
                }
            };
            let removed = state
                .skills_remove_path(path)
                .map_err(|err| CliError::coded("invalid", err))?;
            let removed = removed.display().to_string();
            emit(&json!({"removed": removed}), json_out, || {
                println!("moved to the Trash: {removed}");
            })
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
                    "publishing skill links is off; turn on Settings > Sharing > Allow agents and the Lumen CLI to publish skill links",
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

fn diagnostics(dir: &Path, json_out: bool) -> Result<i32, CliError> {
    let pid = std::process::id();
    let rss_kb = lumen_common::proc::command("ps")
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

fn program_on_path(name: &str) -> bool {
    lumen_common::proc::login_env::var_os("PATH")
        .is_some_and(|paths| lumen_core::proc::find_on_path(name, &paths).is_some())
}

fn mcp_list(dir: &Path, out: Out) -> Result<i32, CliError> {
    let config: Value = match std::fs::read_to_string(dir.join("mcp.json")) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|err| CliError::coded("invalid", format!("mcp.json: {err}")))?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(err) => return Err(CliError::coded("io", format!("mcp.json: {err}"))),
    };
    let servers: Vec<Value> = config["mcpServers"]
        .as_object()
        .map(|servers| {
            servers
                .iter()
                .map(|(id, spec)| json!({"id": id, "command": spec["command"], "url": spec["url"]}))
                .collect()
        })
        .unwrap_or_default();
    out.emit(&json!({"servers": servers}), || {
        if servers.is_empty() {
            println!("no MCP servers configured");
        }
        for server in &servers {
            println!(
                "{} {}",
                server["id"].as_str().unwrap_or(""),
                server["command"]
                    .as_str()
                    .or_else(|| server["url"].as_str())
                    .unwrap_or("")
            );
        }
    })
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
        other => Err(invalid_argument(format!(
            "unknown agent subcommand '{other}'"
        ))),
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

/// Folder name and destination for installing `source` under `root`.
///
/// `.` and `..` have no file name of their own, so the source is resolved first: otherwise
/// `--force` would delete the skills folder or its parent.
/// Every skill on disk. A fresh headless state has not scanned yet.
fn skill_entries(state: &mut lumen_state::State) -> Vec<lumen_state::SkillEntry> {
    state.skills_refresh();
    state.skills_all()
}

fn skill_target(root: &Path, source: &str) -> Result<(String, PathBuf), CliError> {
    let resolved = Path::new(source).canonicalize().ok();
    let path = resolved.as_deref().unwrap_or(Path::new(source));
    let name = path
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .filter(|name| name != "." && name != "..")
        .ok_or_else(|| invalid_argument(format!("'{source}' does not name a skill folder")))?;
    // Copying a folder that holds the destination would copy into itself.
    if let Some(resolved) = &resolved
        && root
            .ancestors()
            .find_map(|dir| dir.canonicalize().ok())
            .is_some_and(|dir| dir.starts_with(resolved))
    {
        return Err(invalid_argument(format!(
            "'{source}' contains the folder skills are installed into"
        )));
    }
    let target = root.join(&name);
    Ok((name, target))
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

fn bots(dir: &Path, out: Out) -> Result<i32, CliError> {
    let state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
    let rows: Vec<Value> = state
        .bots_list()
        .iter()
        .map(|bot| json!({"id": bot.id, "name": bot.name}))
        .collect();
    out.emit(&json!({"bots": rows}), || {
        if rows.is_empty() {
            println!("no bots");
        }
        for row in &rows {
            println!(
                "{} {}",
                row["id"].as_str().unwrap_or(""),
                row["name"].as_str().unwrap_or("")
            );
        }
    })
}

fn hosts(
    sub: &str,
    parsed: &spec::Parsed,
    mut state: lumen_state::State,
    out: Out,
) -> Result<i32, CliError> {
    match sub {
        "list" => {
            let saved: Vec<Value> = state
                .remote_hosts()
                .iter()
                .map(|host| json!({"name": host.label, "host": host.host, "port": host.port}))
                .collect();
            out.emit(&json!({"hosts": saved}), || {
                if state.remote_hosts().is_empty() {
                    println!("no saved SSH hosts");
                }
                for host in state.remote_hosts() {
                    println!("ssh:{} {}", host.label, host.ssh_command());
                }
            })
        }
        "rm" => {
            let host = needed(parsed, "--host", "host rm")?;
            let matches: Vec<usize> = state
                .remote_hosts()
                .iter()
                .enumerate()
                .filter(|(_, saved)| saved.label == host || saved.host == host)
                .map(|(index, _)| index)
                .collect();
            match matches.as_slice() {
                [index] => {
                    let before = state.remote_hosts().len();
                    state.settings_remote_remove(*index);
                    if state.remote_hosts().len() == before {
                        return Err(CliError::coded("io", format!("could not remove {host}")));
                    }
                    out.emit(&json!({"removed": host}), || println!("removed {host}"))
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
        other => Err(invalid_argument(format!(
            "unknown host subcommand '{other}'"
        ))),
    }
}

fn terminal(sub: &str, parsed: &spec::Parsed, dir: &Path, out: Out) -> Result<i32, CliError> {
    let number = |name: &str| -> Result<Option<u64>, CliError> {
        flag(parsed, name)
            .map(|text| {
                text.parse()
                    .map_err(|_| invalid_argument(format!("{name} expects a number")))
            })
            .transpose()
    };
    let (method, params) = match sub {
        "list" | "create" | "close" => (sub, json!({})),
        "read" => (
            "read",
            json!({"cursor": number("--cursor")?, "limit": number("--limit")?}),
        ),
        "send" => (
            "send",
            json!({"text": needed(parsed, "--text", "terminal send")?, "enter": parsed.has("--enter")}),
        ),
        "switch" => (
            "selectTab",
            json!({"index": number("--index")?.ok_or_else(|| invalid_argument("terminal switch requires --index"))?}),
        ),
        "rename" => (
            "rename",
            json!({"title": needed(parsed, "--title", "terminal rename")?}),
        ),
        other => {
            return Err(invalid_argument(format!(
                "unknown terminal subcommand '{other}'"
            )));
        }
    };
    // Absent options stay absent, so the app applies its own defaults.
    let params: serde_json::Map<String, Value> = params
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let value = live(dir, &format!("terminal.{method}"), Value::Object(params))?;
    out.emit(&value, || println!("{value}"))
}

fn ports(out: Out) -> Result<i32, CliError> {
    let cwd = std::env::current_dir().map_err(|err| CliError::coded("io", err.to_string()))?;
    let rows: Vec<Value> = lumen_workspace::ports::scan(std::slice::from_ref(&cwd))
        .iter()
        .map(|found| {
            json!({
                "port": found.listener.port, "pid": found.listener.pid,
                "process": found.listener.process, "address": found.listener.address,
            })
        })
        .collect();
    out.emit(&json!({"ports": rows}), || {
        if rows.is_empty() {
            println!("no listening ports belong to this folder");
        }
        for row in &rows {
            println!(
                "{} {} (pid {})",
                row["port"],
                row["process"].as_str().unwrap_or(""),
                row["pid"]
            );
        }
    })
}

fn search(parsed: &spec::Parsed, state: &lumen_state::State, out: Out) -> Result<i32, CliError> {
    let query = parsed
        .positionals
        .first()
        .ok_or_else(|| invalid_argument("search requires a query"))?
        .to_lowercase();
    let rows: Vec<Value> = state
        .sessions()
        .iter()
        .filter(|session| session.title.to_lowercase().contains(&query))
        .map(|session| json!({"id": session.id, "title": session.title}))
        .collect();
    out.emit(&json!({"results": rows}), || {
        for row in &rows {
            println!(
                "{} {}",
                row["id"].as_str().unwrap_or(""),
                row["title"].as_str().unwrap_or("")
            );
        }
    })
}

fn clipboard(sub: &str, parsed: &spec::Parsed, out: Out) -> Result<i32, CliError> {
    let unavailable = |err: std::io::Error| CliError::coded("unavailable", err.to_string());
    let macos = cfg!(target_os = "macos");
    if sub == "write" {
        let text = needed(parsed, "--text", "clipboard write")?;
        let (program, args): (&str, &[&str]) = if macos {
            ("pbcopy", &[])
        } else {
            ("xclip", &["-selection", "clipboard"])
        };
        let mut child = lumen_common::proc::command(program)
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(unavailable)?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write as _;
            stdin.write_all(text.as_bytes()).map_err(unavailable)?;
        }
        if !child.wait().map_err(unavailable)?.success() {
            return Err(CliError::coded("unavailable", format!("{program} failed")));
        }
        return out.emit(&json!({"written": text.len()}), || {
            println!("copied {} characters", text.chars().count());
        });
    }
    let (program, args): (&str, &[&str]) = if macos {
        ("pbpaste", &[])
    } else {
        ("xclip", &["-o", "-selection", "clipboard"])
    };
    let output = lumen_common::proc::command(program)
        .args(args)
        .output()
        .map_err(unavailable)?;
    if !output.status.success() {
        return Err(CliError::coded("unavailable", format!("{program} failed")));
    }
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    out.emit(&json!({"text": text}), || print!("{text}"))
}

#[cfg(test)]
mod skill_target_tests {
    use super::{skill_entries, skill_target};
    use lumen_common::testutil::TestDir;

    #[test]
    fn dot_sources_never_target_the_skills_folder_or_its_parent() {
        let dir = TestDir::with_prefix("lumen-cli", "skill-target");
        let root = dir.join("home").join("skills");
        let skill = dir.join("mine");
        std::fs::create_dir_all(skill.join("sub")).expect("skill");
        std::fs::create_dir_all(&root).expect("root");
        for source in [skill.join("sub").join(".."), skill.join(".")] {
            let (name, target) = skill_target(&root, &source.to_string_lossy()).expect("target");
            assert_eq!(name, "mine");
            assert_eq!(target, root.join("mine"));
        }
        for source in [".", ".."] {
            let (_, target) = skill_target(&root, source).expect("target");
            assert_eq!(target.parent(), Some(root.as_path()), "{source}");
        }
        let home = dir.join("home");
        assert!(skill_target(&root, &home.to_string_lossy()).is_err());
        assert!(skill_target(&root, "https://host.invalid/x/..").is_err());
    }

    #[test]
    fn a_fresh_headless_state_lists_the_skills_on_disk() {
        let dir = TestDir::with_prefix("lumen-cli", "skill-list");
        let workspace = dir.join("workspace");
        let skill = workspace.join(".lumen").join("skills").join("listed-here");
        std::fs::create_dir_all(&skill).expect("skill");
        std::fs::write(
            skill.join("SKILL.md"),
            "---\nname: listed-here\ndescription: d\n---\n",
        )
        .expect("write");
        let mut state = lumen_state::State::headless_with_data_dir(dir.join("data"));
        state.set_workspace(&workspace);
        assert!(
            skill_entries(&mut state)
                .iter()
                .any(|entry| entry.name == "listed-here")
        );
    }
}
