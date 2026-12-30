//! Removing a task's worktrees without destroying work that only exists in them.

use std::path::Path;

use super::git::{WRITE_TIMEOUT, git, member_owns_folder, registered, rev};
use super::store::store;
use super::{Member, TaskGroup, is_worktree, load, path_taken};
use crate::WorkspaceError;
use crate::worktree_scan;

/// Work in one worktree that removing it would destroy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsaved {
    pub label: String,
    /// Uncommitted and untracked files.
    pub changes: usize,
    /// Git-ignored files found nowhere else.
    pub ignored: Vec<String>,
    /// The files could not be listed, so there may be some.
    pub unknown: bool,
}

/// The members whose worktrees hold work that only exists there.
#[must_use]
pub fn unsaved_work(group: &TaskGroup) -> Vec<Unsaved> {
    group
        .members
        .iter()
        .filter(|member| is_worktree(&member.path) && member_owns_folder(member))
        .filter_map(|member| {
            let status = git(
                &member.path,
                &["status", "--porcelain", "-uall"],
                WRITE_TIMEOUT,
            );
            let ignored = worktree_scan::ignored_losses(&member.path);
            let unknown = status.is_err() || ignored.is_err();
            let changes = status.map_or(0, |out| out.lines().count());
            let ignored = ignored.unwrap_or_default();
            (changes > 0 || !ignored.is_empty() || unknown).then(|| Unsaved {
                label: member.label.clone(),
                changes,
                ignored,
                unknown,
            })
        })
        .collect()
}

/// Why nothing was removed.
#[derive(Debug)]
pub enum RemoveError {
    /// Removing would destroy work; ask the user, then call again with `force`.
    Unsaved(Vec<Unsaved>),
    Failed(WorkspaceError),
}

impl std::fmt::Display for RemoveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsaved(work) => {
                f.write_str("removing the task would delete work that only exists in it:")?;
                for item in work {
                    write!(f, " {} ({} changed", item.label, item.changes)?;
                    if !item.ignored.is_empty() {
                        write!(f, "; ignored: {}", item.ignored.join(", "))?;
                    }
                    if item.unknown {
                        f.write_str("; files could not be listed")?;
                    }
                    f.write_str(")")?;
                }
                Ok(())
            }
            Self::Failed(error) => error.fmt(f),
        }
    }
}

/// What [`remove`] did.
#[derive(Debug, Default)]
pub struct Removal {
    /// Projects whose worktrees are gone.
    pub removed: Vec<String>,
    /// `(project, branch)` kept because the branch holds commits that are not merged.
    pub kept_branches: Vec<(String, String)>,
    /// `(project, reason)` still in the task.
    pub failed: Vec<(String, String)>,
}

/// Remove every worktree of the task, then the task. Without `force` nothing is removed while any
/// worktree holds uncommitted or ignored work. A branch with commits of its own that are not
/// merged is kept. Folders git does not know as this task's worktrees are never deleted. This also
/// rolls back a partly created task.
///
/// # Errors
///
/// [`RemoveError::Unsaved`] before anything is touched; [`RemoveError::Failed`] when the task
/// list cannot be read or saved.
pub fn remove(data_dir: &Path, name: &str, force: bool) -> Result<Removal, RemoveError> {
    let mut group = load(data_dir)
        .into_iter()
        .find(|group| group.name == name)
        .ok_or_else(|| RemoveError::Failed(format!("no task named {name}").into()))?;
    if !force {
        let work = unsaved_work(&group);
        if !work.is_empty() {
            return Err(RemoveError::Unsaved(work));
        }
    }
    let mut removal = Removal::default();
    let mut left = Vec::new();
    for member in std::mem::take(&mut group.members) {
        match remove_member(data_dir, &member, force) {
            Ok(kept) => {
                removal.removed.push(member.label.clone());
                if kept {
                    removal
                        .kept_branches
                        .push((member.label.clone(), member.branch.clone()));
                }
            }
            Err(reason) => {
                removal.failed.push((member.label.clone(), reason));
                left.push(member);
            }
        }
    }
    group.members = left;
    store(data_dir, &group).map_err(RemoveError::Failed)?;
    Ok(removal)
}

/// Remove one worktree; `true` when its branch was kept.
fn remove_member(data_dir: &Path, member: &Member, force: bool) -> Result<bool, String> {
    // Never created: its folder and branch are not the task's.
    if member.start.is_empty() && !registered(member) {
        return Ok(false);
    }
    if !member.repo.is_dir() {
        return if path_taken(&member.path) {
            Err("the repository is missing".to_owned())
        } else {
            Ok(false)
        };
    }
    if path_taken(&member.path) {
        if !member_owns_folder(member) {
            return Err(format!(
                "{} is not a worktree of this repository; it was left alone",
                member.path.display()
            ));
        }
        if !force {
            crate::repo_config::run_archive(data_dir, &member.repo, &member.path)?;
        }
    }
    worktree_scan::remove_with_branch(&member.repo, &member.path, None, force, false)
        .map_err(|err| err.to_string())?;
    let reference = format!("refs/heads/{}", member.branch);
    let Some(tip) = rev(&member.repo, &reference) else {
        return Ok(false);
    };
    // A branch still where it started has nothing to lose; any other must be merged.
    let flag = if tip == member.start { "-D" } else { "-d" };
    let _ = git(
        &member.repo,
        &["branch", flag, &member.branch],
        WRITE_TIMEOUT,
    );
    Ok(rev(&member.repo, &reference).is_some())
}
