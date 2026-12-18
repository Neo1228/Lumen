//! `lumen worktree list|create|remove`: git worktree management with strict argument validation.

use crate::error::CliError;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::git::{ensure_repo_root, run_git};
use super::{invalid_argument, spec};

const MAX_WORKTREE_NAME: usize = 64;

pub(super) fn run_worktree(args: &[String]) -> Result<i32, CliError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Err(invalid_argument(
            "usage: lumen worktree <list|create|remove> [options]",
        ));
    };
    match subcommand {
        "list" => worktree_list(&args[1..]),
        "create" => worktree_create(&args[1..]),
        "remove" => worktree_remove(&args[1..]),
        other => Err(invalid_argument(format!(
            "unknown worktree subcommand '{other}'. Try: lumen help"
        ))),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WorktreeEntry {
    pub(super) path: String,
    pub(super) head: String,
    pub(super) branch: Option<String>,
    pub(super) bare: bool,
    pub(super) detached: bool,
    pub(super) locked: bool,
    pub(super) prunable: bool,
}

impl WorktreeEntry {
    pub(super) fn to_json(&self) -> Value {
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

pub(super) fn parse_worktree_porcelain(output: &str) -> Vec<WorktreeEntry> {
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

fn parse_repo_and_json(args: &[String], command: &str) -> Result<(String, bool), CliError> {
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
fn subcommand(name: &str) -> Result<&'static spec::Command, CliError> {
    Ok(spec::find(&["worktree".to_owned(), name.to_owned()])
        .map(|(command, _)| command)
        .ok_or_else(|| format!("internal: `worktree {name}` is missing from the command table"))?)
}

fn worktree_list(args: &[String]) -> Result<i32, CliError> {
    let (repo_arg, json_out) = parse_repo_and_json(args, "list")?;
    let repo = PathBuf::from(repo_arg);
    ensure_repo_root(&repo)?;
    let output = run_git(&repo, lumen_core::git::WORKTREE_LIST_PORCELAIN)?;
    let entries = parse_worktree_porcelain(&output);
    if json_out {
        let rows: Vec<Value> = entries.iter().map(WorktreeEntry::to_json).collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())?
        );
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

pub(super) fn validate_worktree_name(name: &str) -> Result<(), CliError> {
    if name.is_empty() || name.chars().count() > MAX_WORKTREE_NAME {
        return Err(invalid_argument(format!(
            "worktree name must be 1..{MAX_WORKTREE_NAME} characters"
        )));
    }
    if name == "." || name == ".." || name.contains("..") {
        return Err(invalid_argument(
            "worktree name must not contain path traversal",
        ));
    }
    if name.contains('/') || name.contains('\\') {
        return Err(invalid_argument(
            "worktree name must not contain path separators",
        ));
    }
    let valid = name.bytes().enumerate().all(|(index, byte)| match byte {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'-' => true,
        b'.' => index > 0,
        _ => false,
    });
    let starts_ok = name
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphanumeric());
    if !valid || !starts_ok {
        return Err(invalid_argument(format!(
            "worktree name '{name}' must be a safe slug (letters, digits, '.', '_', '-')"
        )));
    }
    Ok(())
}

fn validate_branch(branch: &str) -> Result<(), CliError> {
    lumen_workspace::worktree::validate_branch_name(branch).map_err(invalid_argument)
}

fn validate_base(base: &str) -> Result<(), CliError> {
    if base.trim().is_empty() {
        return Err(invalid_argument("--base must not be empty"));
    }
    if base.starts_with('-') {
        return Err(invalid_argument("--base must not start with '-'"));
    }
    if base.chars().any(char::is_control) {
        return Err(invalid_argument(
            "--base must not contain control characters",
        ));
    }
    Ok(())
}

fn worktree_create(args: &[String]) -> Result<i32, CliError> {
    let parsed = spec::parse(subcommand("create")?, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "unexpected argument '{extra}' for worktree create"
        )));
    }
    let repo = parsed.value("--repo").map(str::to_owned);
    let name = parsed.value("--name").map(str::to_owned);
    let branch = parsed.value("--branch").map(str::to_owned);
    let base = parsed.value("--base").map(str::to_owned);
    let json_out = parsed.has("--json");
    let repo_arg =
        repo.ok_or_else(|| invalid_argument("worktree create requires --repo <path>"))?;
    let name = name.ok_or_else(|| invalid_argument("worktree create requires --name <name>"))?;
    validate_worktree_name(&name)?;
    let branch = branch.unwrap_or_else(|| name.clone());
    validate_branch(&branch)?;
    ensure_repo_root(Path::new(&repo_arg))?;
    if let Some(base) = &base {
        validate_base(base)?;
    }
    let repo_canon = std::fs::canonicalize(&repo_arg)
        .map_err(|err| invalid_argument(format!("repo '{repo_arg}' is not accessible: {err}")))?;
    if !repo_canon.is_dir() {
        return Err(invalid_argument(format!(
            "repo is not a directory: {}",
            repo_canon.display()
        )));
    }
    // Same place as the app's `/worktree new`: next to the repository, never inside it (a
    // nested checkout would show up as untracked content of the main working tree).
    let dest = lumen_workspace::worktree::sibling_destination(&repo_canon, &name)
        .ok_or_else(|| invalid_argument("cannot place a worktree next to the filesystem root"))?;
    if dest.exists() {
        return Err(format!(
            "error: already_exists: worktree destination exists: {}",
            dest.display()
        )
        .into());
    }
    let dest_str = dest.to_string_lossy().into_owned();
    let base_ref = base
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "HEAD".to_owned());
    run_git(
        &repo_canon,
        &[
            "worktree",
            "add",
            "-b",
            branch.as_str(),
            dest_str.as_str(),
            base_ref.as_str(),
        ],
    )?;
    lumen_workspace::worktree::copy_includes(&repo_canon, &dest);
    let head = run_git(&dest, lumen_core::git::REV_PARSE_HEAD)
        .map(|value| value.trim().to_owned())
        .unwrap_or_default();
    let dest_canon = std::fs::canonicalize(&dest).unwrap_or(dest);
    let payload = json!({
        "path": dest_canon.to_string_lossy(),
        "branch": branch,
        "repo": repo_canon.to_string_lossy(),
        "head": head,
    });
    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "Created worktree {} on branch {} ({})",
            dest_canon.display(),
            branch,
            if head.is_empty() {
                "unknown HEAD"
            } else {
                head.as_str()
            }
        );
    }
    Ok(0)
}

/// `lumen worktree remove --repo PATH (--name NAME | --path DIR) [--delete-branch] [--force] [--json]`.
fn worktree_remove(args: &[String]) -> Result<i32, CliError> {
    let parsed = spec::parse(subcommand("remove")?, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "unexpected argument '{extra}' for worktree remove"
        )));
    }
    let repo = parsed.value("--repo").map(str::to_owned);
    let name = parsed.value("--name").map(str::to_owned);
    let path = parsed.value("--path").map(str::to_owned);
    let (delete_branch, force, json_out) = (
        parsed.has("--delete-branch"),
        parsed.has("--force"),
        parsed.has("--json"),
    );
    let repo_arg =
        repo.ok_or_else(|| invalid_argument("worktree remove requires --repo <path>"))?;
    if name.is_some() == path.is_some() {
        return Err(invalid_argument(
            "worktree remove requires exactly one of --name <name> or --path <dir>",
        ));
    }
    if let Some(name) = &name {
        validate_worktree_name(name)?;
    }
    let repo = PathBuf::from(&repo_arg);
    ensure_repo_root(&repo)?;
    let repo_canon = std::fs::canonicalize(&repo)
        .map_err(|err| invalid_argument(format!("repo '{repo_arg}' is not accessible: {err}")))?;
    let listing = run_git(&repo_canon, lumen_core::git::WORKTREE_LIST_PORCELAIN)?;
    let entries = parse_worktree_porcelain(&listing);
    let wanted = match (&name, &path) {
        (Some(name), _) => Wanted::Name(name.as_str(), &repo_canon),
        (None, Some(path)) => {
            Wanted::Path(std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path)))
        }
        (None, None) => return Err(invalid_argument("worktree remove needs --name or --path")),
    };
    let (position, entry) = entries
        .iter()
        .enumerate()
        .find(|(_, entry)| wanted.matches(&entry.path))
        .ok_or_else(|| {
            format!(
                "error: not_found: no linked worktree matches {}",
                wanted.describe()
            )
        })?;
    // `git worktree list` always names the main working tree first.
    if position == 0 {
        return Err(invalid_argument(
            "refusing to remove the main working tree; pass a linked worktree",
        ));
    }
    let mut git_args = vec!["worktree", "remove"];
    if force {
        git_args.push("--force");
    }
    git_args.push(entry.path.as_str());
    run_git(&repo_canon, &git_args)?;
    let mut branch_deleted = false;
    if delete_branch && let Some(branch) = entry.branch.as_deref() {
        run_git(
            &repo_canon,
            &["branch", if force { "-D" } else { "-d" }, "--", branch],
        )?;
        branch_deleted = true;
    }
    let payload = json!({
        "removed": entry.path,
        "branch": entry.branch,
        "branch_deleted": branch_deleted,
        "repo": repo_canon.to_string_lossy(),
    });
    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "Removed worktree {}{}",
            entry.path,
            match (&entry.branch, branch_deleted) {
                (Some(branch), true) => format!(" and branch {branch}"),
                (Some(branch), false) => format!(" (branch {branch} kept)"),
                (None, _) => String::new(),
            }
        );
    }
    Ok(0)
}

/// Which worktree `remove` was asked for.
enum Wanted<'a> {
    /// `--name`: the app's sibling location, or the `.worktrees/<name>` and `.local/wt/<name>`
    /// directories older versions of `worktree create` used.
    Name(&'a str, &'a Path),
    /// `--path`: a canonical directory.
    Path(PathBuf),
}

impl Wanted<'_> {
    fn matches(&self, listed: &str) -> bool {
        let listed = std::fs::canonicalize(listed).unwrap_or_else(|_| PathBuf::from(listed));
        match self {
            Self::Path(path) => &listed == path,
            Self::Name(name, repo) => {
                let sibling = lumen_workspace::worktree::sibling_destination(repo, name)
                    .and_then(|path| std::fs::canonicalize(path).ok());
                sibling.as_ref() == Some(&listed)
                    || [".worktrees", ".local/wt"]
                        .iter()
                        .any(|legacy| listed == repo.join(legacy).join(name))
            }
        }
    }

    fn describe(&self) -> String {
        match self {
            Self::Path(path) => path.display().to_string(),
            Self::Name(name, _) => format!("name '{name}'"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::validate_branch;

    #[test]
    fn branch_validation_is_the_shared_branch_name_type() {
        assert_eq!(validate_branch("feature/login"), Ok(()));
        for bad in [
            "",
            "-x",
            "a b",
            "a..b",
            "/a",
            "a/",
            ".hidden",
            "topic.lock",
            "a:b",
        ] {
            let err = validate_branch(bad)
                .err()
                .map(|err| err.to_string())
                .unwrap_or_default();
            assert!(
                err.starts_with("error: invalid_argument: branch name"),
                "{bad:?}: {err}"
            );
        }
    }
}
