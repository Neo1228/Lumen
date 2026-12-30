//! One task across several repositories: a named group of worktrees that share a task name.
//!
//! The group is saved to `task_groups.json` in the data directory before the first worktree is
//! created and again after each one, so a failure or a crash leaves a record that can be resumed
//! or removed. The desktop app and `lumen worktree group` share this module; each passes its own
//! way of creating one worktree (with setup hooks and scripts) to [`run`].

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::placement::Placement;
use crate::worktree_scan::CreateSpec;

mod create;
mod git;
mod plan;
mod publish;
mod remove;
mod status;
mod store;
#[cfg(test)]
mod tests;

pub use create::{Made, Report, begin, run};
pub use plan::{Choice, Problem, ProblemKind, branch_prefix, is_remote_spec, plan};
pub use publish::{commit_all, push};
pub use remove::{Removal, RemoveError, Unsaved, remove, unsaved_work};
pub use status::{FileState, Status, inspect};
pub use store::{forget, load};

/// Most repositories one task spans.
pub const MAX_MEMBERS: usize = 8;

/// How far one repository of a task got.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "reason", rename_all = "lowercase")]
pub enum MemberState {
    /// Recorded, not created yet (creation was interrupted or not reached).
    #[default]
    Pending,
    /// The worktree exists.
    Ready,
    /// Creating it failed; the reason is git's or the validation's own.
    Failed(String),
}

/// One repository of a task.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Member {
    /// Project name shown to the user and to the agent; unique in the group.
    pub label: String,
    /// Main checkout of the repository.
    pub repo: PathBuf,
    /// The task's worktree of it.
    pub path: PathBuf,
    pub branch: String,
    /// Branch or ref the branch starts from; also the target of its pull request.
    pub base: String,
    pub state: MemberState,
    /// Commit the worktree had when it was created; empty until then. A branch still at this
    /// commit holds no work of its own.
    pub start: String,
    /// The worktree location setting the path was derived from, for resuming.
    pub placement_dir: String,
    pub per_project: bool,
    pub fetch: bool,
    pub sparse: Vec<String>,
}

impl Member {
    #[must_use]
    pub fn ready(&self) -> bool {
        self.state == MemberState::Ready
    }

    /// The creation request this member was planned from.
    fn spec(&self, group: &str, home: Option<&Path>) -> CreateSpec {
        CreateSpec {
            name: group.to_owned(),
            branch: self.branch.clone(),
            base: self.base.clone(),
            fetch: self.fetch,
            sparse: self.sparse.clone(),
            include_globs: crate::repo_config::load(&self.repo).include_globs,
            placement: Placement {
                dir: self.placement_dir.clone(),
                per_project: self.per_project,
            },
            home: home.map(Path::to_path_buf),
        }
    }
}

/// One task: the same name in several repositories.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskGroup {
    /// Unique task name; also the worktree folder suffix and the branch stem.
    pub name: String,
    /// Unix seconds.
    pub created: u64,
    pub members: Vec<Member>,
}

impl TaskGroup {
    /// Every repository has its worktree.
    #[must_use]
    pub fn complete(&self) -> bool {
        self.members.iter().all(Member::ready)
    }

    /// The ready member whose worktree holds `folder`.
    #[must_use]
    pub fn member_holding(&self, folder: &Path) -> Option<usize> {
        self.members
            .iter()
            .position(|member| member.ready() && folder.starts_with(&member.path))
    }
}

/// The other worktrees of the task `folder` works in: what an agent there may reach besides
/// `folder`. Only worktrees that still exist as worktrees count.
#[must_use]
pub fn sibling_members<'a>(groups: &'a [TaskGroup], folder: &Path) -> Vec<&'a Member> {
    let canonical =
        lumen_common::paths::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let Some((group, own)) = groups
        .iter()
        .find_map(|group| group.member_holding(&canonical).map(|index| (group, index)))
    else {
        return Vec::new();
    };
    group
        .members
        .iter()
        .enumerate()
        .filter(|(index, member)| *index != own && member.ready() && is_worktree(&member.path))
        .map(|(_, member)| member)
        .collect()
}

/// A linked worktree has a `.git` file; a folder that replaced a removed one usually has none.
fn is_worktree(path: &Path) -> bool {
    path.join(".git").is_file()
}

fn path_taken(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}
