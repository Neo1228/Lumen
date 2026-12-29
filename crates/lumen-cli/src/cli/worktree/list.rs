//! `worktree list` and porcelain parsing.

use super::*;

pub(crate) fn parse_worktree_porcelain(output: &str) -> Vec<WorktreeEntry> {
    let mut entries = Vec::new();
    let mut current: Option<WorktreeEntry> = None;
    let flush = |entry: &mut Option<WorktreeEntry>, entries: &mut Vec<WorktreeEntry>| {
        if let Some(done) = entry.take()
            && !done.path.is_empty()
        {
            entries.push(done);
        }
    };
    for raw_line in output.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            flush(&mut current, &mut entries);
            continue;
        }
        if let Some(path) = line.strip_prefix("worktree ") {
            flush(&mut current, &mut entries);
            current = Some(WorktreeEntry {
                path: path.to_owned(),
                head: String::new(),
                branch: None,
                bare: false,
                detached: false,
                locked: false,
                prunable: false,
            });
            continue;
        }
        let Some(entry) = current.as_mut() else {
            continue;
        };
        if let Some(head) = line.strip_prefix("HEAD ") {
            entry.head = head.trim().to_owned();
        } else if let Some(branch) = line.strip_prefix("branch ") {
            let branch = branch.trim();
            entry.branch = Some(
                branch
                    .strip_prefix("refs/heads/")
                    .unwrap_or(branch)
                    .to_owned(),
            );
        } else if line == "bare" {
            entry.bare = true;
        } else if line == "detached" {
            entry.detached = true;
        } else if line == "locked" || line.starts_with("locked ") {
            entry.locked = true;
        } else if line == "prunable" || line.starts_with("prunable ") {
            entry.prunable = true;
        }
    }
    flush(&mut current, &mut entries);
    entries
}

pub(crate) fn parse_repo_and_json(
    args: &[String],
    command: &str,
) -> Result<(String, bool), CliError> {
    let parsed = spec::parse(subcommand(command)?, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "unexpected argument '{extra}' for worktree {command}"
        )));
    }
    let Some(repo) = parsed
        .value("--repo")
        .filter(|value| !value.trim().is_empty())
    else {
        return Err(invalid_argument(format!(
            "worktree {command} requires --repo <path>"
        )));
    };
    Ok((repo.to_owned(), parsed.has("--json")))
}

/// The table entry of `lumen worktree <name>`.
pub(crate) fn subcommand(name: &str) -> Result<&'static spec::Command, CliError> {
    Ok(spec::find(&["worktree".to_owned(), name.to_owned()])
        .map(|(command, _)| command)
        .ok_or_else(|| format!("internal: `worktree {name}` is missing from the command table"))?)
}

pub(crate) fn worktree_list(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let (repo_arg, json_out) = parse_repo_and_json(args, "list")?;
    let repo = PathBuf::from(repo_arg);
    ensure_repo_root(&repo)?;
    let output = run_git(&repo, lumen_core::git::WORKTREE_LIST_PORCELAIN)?;
    let entries = parse_worktree_porcelain(&output);
    let data = resolved_data_dir(data_dir);
    if json_out {
        let rows: Vec<Value> = entries
            .iter()
            .map(|entry| {
                let mut value = entry.to_json();
                if let Some(object) = value.as_object_mut() {
                    let hidden = lumen_state::hidden_kind_for(&data, Path::new(&entry.path));
                    object.insert(
                        "sleeping".into(),
                        json!(hidden == Some(lumen_state::HiddenKind::Sleeping)),
                    );
                    object.insert(
                        "archived".into(),
                        json!(hidden == Some(lumen_state::HiddenKind::Archived)),
                    );
                    if let Some(kind) = hidden {
                        object.insert("state".into(), json!(kind.label()));
                    }
                }
                value
            })
            .collect();
        println!("{}", super::super::json_result(&json!(rows))?);
    } else {
        for entry in &entries {
            let branch = match (&entry.branch, entry.detached) {
                (Some(branch), _) => branch.as_str(),
                (None, true) => "(detached)",
                (None, false) => "(unknown)",
            };
            let mut flags = Vec::new();
            if entry.bare {
                flags.push("bare");
            }
            if entry.locked {
                flags.push("locked");
            }
            if entry.prunable {
                flags.push("prunable");
            }
            if let Some(kind) = lumen_state::hidden_kind_for(&data, Path::new(&entry.path)) {
                flags.push(match kind {
                    lumen_state::HiddenKind::Sleeping => "sleeping",
                    lumen_state::HiddenKind::Archived => "archived",
                });
            }
            let suffix = if flags.is_empty() {
                String::new()
            } else {
                format!("\t[{}]", flags.join(","))
            };
            println!("{}\t{}\t{}{suffix}", entry.path, branch, entry.head);
        }
    }
    Ok(0)
}

impl WorktreeEntry {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "head": self.head,
            "branch": self.branch,
            "bare": self.bare,
            "detached": self.detached,
            "locked": self.locked,
            "prunable": self.prunable,
        })
    }
}
