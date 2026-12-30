//! Creating the worktrees of a saved task, one after another.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::git::{WRITE_TIMEOUT, git, registered, registered_at, rev};
use super::store::{store, update};
use super::{Member, MemberState, TaskGroup, is_worktree, load, path_taken};
use crate::WorkspaceError;
use crate::worktree_scan::{self, CreateSpec};

/// A worktree [`run`]'s callback created.
#[derive(Debug, Default)]
pub struct Made {
    pub path: PathBuf,
    /// Setup problems that leave the worktree usable.
    pub warnings: Vec<String>,
}

/// The task after a [`run`].
#[derive(Debug, Default)]
pub struct Report {
    pub group: TaskGroup,
    /// `(project, message)`.
    pub warnings: Vec<(String, String)>,
}

/// Record a planned task before any worktree exists.
///
/// # Errors
///
/// Returns why it could not be saved, or that the name was taken meanwhile.
pub fn begin(data_dir: &Path, group: &TaskGroup) -> Result<(), WorkspaceError> {
    let added = update(data_dir, |groups| {
        let taken = groups
            .iter()
            .any(|known| known.name.eq_ignore_ascii_case(&group.name));
        if !taken {
            groups.push(group.clone());
        }
        !taken
    })?;
    if added {
        Ok(())
    } else {
        Err("a task with this name already exists".into())
    }
}

/// Create every missing worktree of the saved task `name`, one after another, saving after each.
/// A failed repository does not stop the others; calling this again retries what is missing.
/// `make` creates one worktree and runs its setup.
///
/// # Errors
///
/// Returns why the task could not be read or saved. A failed worktree is not an error: it is
/// recorded in the member's state.
pub fn run(
    data_dir: &Path,
    name: &str,
    home: Option<&Path>,
    cancel: &AtomicBool,
    make: &mut dyn FnMut(&Member, &CreateSpec) -> Result<Made, String>,
) -> Result<Report, WorkspaceError> {
    let mut group = load(data_dir)
        .into_iter()
        .find(|group| group.name == name)
        .ok_or_else(|| format!("no task named {name}"))?;
    let mut warnings = Vec::new();
    for index in 0..group.members.len() {
        let member = group.members[index].clone();
        if member.ready() && is_worktree(&member.path) {
            continue;
        }
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let outcome = if registered(&member) {
            // Created, then interrupted before the record was saved.
            warnings.push((
                member.label.clone(),
                "the worktree already existed; its setup was not run again".to_owned(),
            ));
            Ok(Made {
                path: member.path.clone(),
                warnings: Vec::new(),
            })
        } else {
            make_clean(&member, &member.spec(name, home), make)
        };
        let member = &mut group.members[index];
        match outcome {
            Ok(made) => {
                warnings.extend(
                    made.warnings
                        .into_iter()
                        .map(|warning| (member.label.clone(), warning)),
                );
                member.path = made.path;
                if member.start.is_empty() {
                    member.start = rev(&member.path, "HEAD").unwrap_or_default();
                }
                member.state = MemberState::Ready;
            }
            Err(reason) => member.state = MemberState::Failed(reason),
        }
        store(data_dir, &group)?;
    }
    Ok(Report { group, warnings })
}

/// Run `make`; a failure removes whatever it half created (a folder and branch that did not
/// exist before).
fn make_clean(
    member: &Member,
    spec: &CreateSpec,
    make: &mut dyn FnMut(&Member, &CreateSpec) -> Result<Made, String>,
) -> Result<Made, String> {
    let reference = format!("refs/heads/{}", member.branch);
    if path_taken(&member.path) {
        return Err(format!("{} already exists", member.path.display()));
    }
    // A worktree whose folder was deleted by hand is still registered; drop that one entry.
    if registered_at(member) {
        let path = member.path.to_string_lossy().into_owned();
        let _ = git(
            &member.repo,
            &["worktree", "remove", "--force", &path],
            WRITE_TIMEOUT,
        );
    }
    let branch_existed = rev(&member.repo, &reference).is_some();
    if branch_existed && member.start.is_empty() {
        return Err(format!("branch {} already exists", member.branch));
    }
    let outcome = make(member, spec);
    if outcome.is_err() {
        if path_taken(&member.path) {
            let _ =
                worktree_scan::remove_with_branch(&member.repo, &member.path, None, true, false);
        }
        if !branch_existed {
            let _ = git(
                &member.repo,
                &["branch", "-D", &member.branch],
                WRITE_TIMEOUT,
            );
        }
    }
    outcome
}
