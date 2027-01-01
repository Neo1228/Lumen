//! `lumen worktree group create|list|status|resume|remove`: one task across several
//! repositories, over the same records the desktop app shows.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};

use lumen_workspace::task_group::{self, Choice, Made, MemberState, RemoveError, TaskGroup};
use lumen_workspace::worktree_scan;

use super::{invalid_argument, json_result, spec};
use crate::error::CliError;

pub(super) fn run(
    sub: &str,
    parsed: &spec::Parsed,
    data: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "unexpected argument '{extra}' for worktree group {sub}"
        )));
    }
    match sub {
        "create" => create(parsed, data, json_out),
        "list" => list(data, json_out),
        "status" => status(parsed, data, json_out),
        "resume" => resume(parsed, data, json_out),
        "remove" => remove(parsed, data, json_out),
        other => Err(invalid_argument(format!(
            "unknown worktree group subcommand '{other}'"
        ))),
    }
}

fn named(parsed: &spec::Parsed, data: &Path, sub: &str) -> Result<TaskGroup, CliError> {
    let name = parsed
        .value("--name")
        .ok_or_else(|| invalid_argument(format!("worktree group {sub} requires --name <name>")))?;
    task_group::load(data)
        .into_iter()
        .find(|group| group.name == name)
        .ok_or_else(|| CliError::coded("not_found", format!("no task named {name}")))
}

fn create(parsed: &spec::Parsed, data: &Path, json_out: bool) -> Result<i32, CliError> {
    let name = parsed
        .value("--name")
        .ok_or_else(|| invalid_argument("worktree group create requires --name <name>"))?;
    let base = parsed.value("--base").unwrap_or_default();
    let prefix = parsed.value("--branch-prefix").unwrap_or_default();
    let fetch = parsed.has("--fetch");
    let choices: Vec<Choice> = parsed
        .values("--repo")
        .into_iter()
        .map(|repo| Choice {
            // A remote spec stays as typed, so the refusal can say why.
            repo: if task_group::is_remote_spec(repo) {
                PathBuf::from(repo)
            } else {
                lumen_core::paths::canonicalize(repo).unwrap_or_else(|_| PathBuf::from(repo))
            },
            base: base.to_owned(),
            default_prefix: prefix.to_owned(),
            fetch,
            sparse: Vec::new(),
            branch: String::new(),
        })
        .collect();
    let placement = lumen_workspace::placement::load(data);
    let home = lumen_core::proc::home_dir();
    let group = task_group::plan(data, name, &choices, &placement, home.as_deref()).map_err(
        |problems| {
            let list: Vec<String> = problems.iter().map(ToString::to_string).collect();
            invalid_argument(list.join("; "))
        },
    )?;
    task_group::begin(data, &group).map_err(|err| CliError::from(format!("error: {err}")))?;
    fill(data, name, !parsed.has("--no-setup"), json_out)
}

fn resume(parsed: &spec::Parsed, data: &Path, json_out: bool) -> Result<i32, CliError> {
    let group = named(parsed, data, "resume")?;
    fill(data, &group.name, !parsed.has("--no-setup"), json_out)
}

/// Create the missing worktrees; a task still incomplete afterwards exits with a failure that
/// says how to retry or roll back.
fn fill(data: &Path, name: &str, setup: bool, json_out: bool) -> Result<i32, CliError> {
    let home = lumen_core::proc::home_dir();
    let report = task_group::run(
        data,
        name,
        home.as_deref(),
        &AtomicBool::new(false),
        &mut |member, spec| {
            let mut spec = spec.clone();
            let mut warnings = Vec::new();
            // As the desktop app: an unreachable remote still creates from the local base.
            if std::mem::take(&mut spec.fetch) && worktree_scan::has_remote(&member.repo) {
                match worktree_scan::fetch_base(&member.repo, &spec.base) {
                    Ok(fetched) => spec.base = fetched,
                    Err(err) => warnings.push(format!("using the local base: {err}")),
                }
            }
            let path = worktree_scan::create(&member.repo, &spec).map_err(|err| err.to_string())?;
            if setup {
                warnings.extend(super::worktree::run_setup_in(
                    data,
                    &member.repo,
                    &path,
                    &spec.branch,
                    None,
                    None,
                ));
            }
            warnings.extend(super::worktree::tell_plugins(
                data,
                &member.repo,
                &path,
                &spec.branch,
            ));
            Ok(Made { path, warnings })
        },
    )
    .map_err(|err| CliError::from(format!("error: {err}")))?;
    for (label, warning) in &report.warnings {
        eprintln!("lumen: {label}: {warning}");
    }
    print_group(&report.group, json_out)?;
    if report.group.complete() {
        return Ok(0);
    }
    Err(CliError::coded(
        "incomplete",
        format!(
            "some repositories failed; retry with `lumen worktree group resume --name {name}` or roll back with `lumen worktree group remove --name {name}`"
        ),
    ))
}

fn state_text(state: &MemberState) -> String {
    match state {
        MemberState::Pending => "pending".to_owned(),
        MemberState::Ready => "ready".to_owned(),
        MemberState::Failed(reason) => format!("failed: {reason}"),
    }
}

fn group_value(group: &TaskGroup) -> Value {
    json!({
        "name": group.name,
        "complete": group.complete(),
        "members": group.members.iter().map(|member| json!({
            "project": member.label,
            "repo": member.repo.to_string_lossy(),
            "path": member.path.to_string_lossy(),
            "branch": member.branch,
            "base": member.base,
            "state": state_text(&member.state),
        })).collect::<Vec<_>>(),
    })
}

fn print_group(group: &TaskGroup, json_out: bool) -> Result<(), CliError> {
    if json_out {
        println!("{}", json_result(&group_value(group))?);
    } else {
        println!("Task {}", group.name);
        for member in &group.members {
            println!(
                "{}\t{}\t{}\t{}",
                member.label,
                member.branch,
                member.path.display(),
                state_text(&member.state)
            );
        }
    }
    Ok(())
}

fn list(data: &Path, json_out: bool) -> Result<i32, CliError> {
    let groups = task_group::load(data);
    if json_out {
        let rows: Vec<Value> = groups.iter().map(group_value).collect();
        println!("{}", json_result(&json!(rows))?);
    } else {
        for group in &groups {
            let projects: Vec<&str> = group
                .members
                .iter()
                .map(|member| member.label.as_str())
                .collect();
            println!(
                "{}\t{}\t{}",
                group.name,
                if group.complete() {
                    "ready"
                } else {
                    "incomplete"
                },
                projects.join(", ")
            );
        }
    }
    Ok(0)
}

fn status(parsed: &spec::Parsed, data: &Path, json_out: bool) -> Result<i32, CliError> {
    let group = named(parsed, data, "status")?;
    let mut value = group_value(&group);
    let statuses: Vec<_> = group.members.iter().map(task_group::inspect).collect();
    if json_out {
        if let Some(members) = value.get_mut("members").and_then(Value::as_array_mut) {
            for (row, status) in members.iter_mut().zip(&statuses) {
                row["exists"] = json!(status.exists);
                row["commits"] = json!(status.commits);
                row["changes"] = json!(
                    status
                        .files
                        .iter()
                        .map(|file| json!({"status": file.code, "path": file.path}))
                        .collect::<Vec<_>>()
                );
            }
        }
        println!("{}", json_result(&value)?);
        return Ok(0);
    }
    println!("Task {}", group.name);
    for (member, status) in group.members.iter().zip(&statuses) {
        let summary = if !member.ready() {
            state_text(&member.state)
        } else if !status.exists {
            "missing".to_owned()
        } else {
            format!("{} changed, {} commits", status.files.len(), status.commits)
        };
        println!("{}\t{}\t{summary}", member.label, member.branch);
        for file in &status.files {
            println!("  {}\t{}", file.code, file.path);
        }
    }
    Ok(0)
}

fn remove(parsed: &spec::Parsed, data: &Path, json_out: bool) -> Result<i32, CliError> {
    let group = named(parsed, data, "remove")?;
    let removal = match task_group::remove(data, &group.name, parsed.has("--force")) {
        Ok(removal) => removal,
        Err(error @ RemoveError::Unsaved(_)) => {
            return Err(invalid_argument(format!(
                "{error} (nothing was removed; pass --force to delete it)"
            )));
        }
        Err(error) => return Err(CliError::from(format!("error: {error}"))),
    };
    if json_out {
        let payload = json!({
            "removed": removal.removed,
            "keptBranches": removal.kept_branches.iter()
                .map(|(project, branch)| json!({"project": project, "branch": branch}))
                .collect::<Vec<_>>(),
            "failed": removal.failed.iter()
                .map(|(project, reason)| json!({"project": project, "reason": reason}))
                .collect::<Vec<_>>(),
        });
        println!("{}", json_result(&payload)?);
    } else {
        for project in &removal.removed {
            println!("Removed {project}");
        }
        for (project, branch) in &removal.kept_branches {
            println!("Kept unmerged branch {branch} in {project}");
        }
        for (project, reason) in &removal.failed {
            eprintln!("lumen: {project}: {reason}");
        }
    }
    Ok(i32::from(!removal.failed.is_empty()))
}
