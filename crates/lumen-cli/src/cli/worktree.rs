//! `lumen worktree list|create|set|remove|sleep|archive|settings|trust`: git worktree management with
//! strict argument validation, plus the workspace settings, setup, link and sleep state the
//! desktop app uses.

use crate::error::CliError;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde_json::{Value, json};

use super::git::{ensure_repo_root, run_git};
use super::{invalid_argument, spec};

#[cfg(test)]
use self::create::validate_branch;
mod create;
mod list;
mod settings;
mod trust;
pub(crate) use self::create::{run_setup_in, validate_worktree_name};
use self::create::{validate_timeout, worktree_create};
pub(crate) use self::list::parse_worktree_porcelain;
use self::list::{subcommand, worktree_list};
use self::settings::{worktree_hidden, worktree_set, worktree_settings};
use self::trust::worktree_trust;

const MAX_WORKTREE_NAME: usize = 64;
const DEFAULT_SETUP_TIMEOUT_SECS: u32 = 300;
const MAX_SETUP_TIMEOUT_SECS: u32 = 3_600;
const SETUP_EVENT: &str = lumen_workspace::hooks::SETUP_EVENT;

pub(super) fn run_worktree(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Err(invalid_argument(
            "usage: lumen worktree <list|create|set|remove|sleep|archive|settings|trust> [options]",
        ));
    };
    match subcommand {
        "list" => worktree_list(&args[1..], data_dir),
        "create" => worktree_create(&args[1..], data_dir),
        "set" => worktree_set(&args[1..], data_dir),
        "remove" => worktree_remove(&args[1..], data_dir),
        "sleep" => worktree_hidden(&args[1..], data_dir, true),
        "archive" => worktree_hidden(&args[1..], data_dir, false),
        "settings" => worktree_settings(&args[1..]),
        "trust" => worktree_trust(&args[1..], data_dir),
        other => Err(invalid_argument(format!(
            "unknown worktree subcommand '{other}'. Try: lumen help"
        ))),
    }
}

fn resolved_data_dir(data_dir: Option<&Path>) -> PathBuf {
    data_dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf)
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

/// `lumen worktree remove --repo PATH (--name NAME | --path DIR) [--delete-branch] [--force] [--json]`.
fn worktree_remove(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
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
    let repo = PathBuf::from(&repo_arg);
    ensure_repo_root(&repo)?;
    let repo_canon = lumen_core::paths::canonicalize(&repo)
        .map_err(|err| invalid_argument(format!("repo '{repo_arg}' is not accessible: {err}")))?;
    let (position, entry) = find_target(&repo_canon, name.as_deref(), path.as_deref())?;
    // `git worktree list` always names the main working tree first.
    if position == 0 {
        return Err(invalid_argument(
            "refusing to remove the main working tree; pass a linked worktree",
        ));
    }
    if !force && Path::new(&entry.path).is_dir() {
        let lost = lumen_workspace::worktree_scan::ignored_losses(Path::new(&entry.path))
            .map_err(|err| CliError::coded("git_failed", err.to_string()))?;
        if !lost.is_empty() {
            return Err(invalid_argument(format!(
                "the worktree holds ignored files found nowhere else: {} (pass --force to delete them)",
                lost.join(", ")
            )));
        }
    }
    if !force {
        lumen_workspace::repo_config::run_archive(
            &resolved_data_dir(data_dir),
            &repo_canon,
            Path::new(&entry.path),
        )
        .map_err(invalid_argument)?;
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
    let data = resolved_data_dir(data_dir);
    let _ = lumen_state::set_hidden_kind(&data, Path::new(&entry.path), None);
    let payload = json!({
        "removed": entry.path,
        "branch": entry.branch,
        "branch_deleted": branch_deleted,
        "repo": repo_canon.to_string_lossy(),
    });
    if json_out {
        println!("{}", super::json_result(&payload)?);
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

fn find_target(
    repo: &Path,
    name: Option<&str>,
    path: Option<&str>,
) -> Result<(usize, WorktreeEntry), CliError> {
    if name.is_some() == path.is_some() {
        return Err(invalid_argument(
            "pass exactly one of --name <name> or --path <dir>",
        ));
    }
    if let Some(name) = name {
        validate_worktree_name(name)?;
    }
    let listing = run_git(repo, lumen_core::git::WORKTREE_LIST_PORCELAIN)?;
    let entries = parse_worktree_porcelain(&listing);
    let wanted = match (name, path) {
        (Some(name), _) => Wanted::Name(name.to_owned(), repo.to_path_buf()),
        (None, Some(path)) => Wanted::Path(
            lumen_core::paths::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path)),
        ),
        (None, None) => return Err(invalid_argument("pass --name or --path")),
    };
    let (position, entry) = entries
        .iter()
        .enumerate()
        .find(|(_, entry)| wanted.matches(&entry.path))
        .ok_or_else(|| {
            CliError::coded(
                "not_found",
                format!("no linked worktree matches {}", wanted.describe()),
            )
        })?;
    Ok((position, entry.clone()))
}

/// Which worktree `remove`/`sleep`/`archive` was asked for.
enum Wanted {
    /// `--name`: the app's sibling location, or the `.worktrees/<name>` and `.local/wt/<name>`
    /// directories older versions of `worktree create` used.
    Name(String, PathBuf),
    /// `--path`: a canonical directory.
    Path(PathBuf),
}

impl Wanted {
    fn matches(&self, listed: &str) -> bool {
        let listed =
            lumen_core::paths::canonicalize(listed).unwrap_or_else(|_| PathBuf::from(listed));
        match self {
            Self::Path(path) => &listed == path,
            Self::Name(name, repo) => {
                let sibling = lumen_workspace::worktree::sibling_destination(repo, name)
                    .and_then(|path| lumen_core::paths::canonicalize(path).ok());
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
    use super::*;

    mod validate_branch {
        use super::super::validate_branch;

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

    #[test]
    fn repeatable_prompt_flags_keep_their_order() {
        let command = spec::find(&["worktree".to_owned(), "create".to_owned()])
            .map(|(command, _)| command)
            .expect("create command");
        let parsed = spec::parse(
            command,
            &[
                "--repo".to_owned(),
                "/repo".to_owned(),
                "--name".to_owned(),
                "feat".to_owned(),
                "--prompt".to_owned(),
                "one".to_owned(),
                "--prompt=two".to_owned(),
                "--fetch".to_owned(),
            ],
        )
        .expect("valid flags");
        assert_eq!(parsed.values("--prompt"), ["one", "two"]);
        assert!(parsed.has("--fetch"));
        assert_eq!(parsed.value("--name"), Some("feat"));
    }

    #[test]
    fn setup_timeout_validation_bounds_seconds() {
        assert_eq!(validate_timeout("300"), Ok(300));
        assert!(validate_timeout("0").is_err());
        assert!(validate_timeout("4000").is_err());
        assert!(validate_timeout("soon").is_err());
    }
}
