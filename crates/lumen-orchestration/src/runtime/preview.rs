//! One preview of everything a run produced.

use super::*;
use crate::model::Combined;
use snapshot::Merge;

/// Merge the results no other result builds on, without touching a branch or a worktree.
/// `None` without a repository or a result. It runs git: not on a window thread.
pub fn combined_preview(run: &Run) -> Result<Option<Combined>, OrchestrationError> {
    let Some(repo) = run.meta.repo.as_deref().map(Path::new) else {
        return Ok(None);
    };
    let kept = |task: &&Task| task.state == TaskState::Passed && task.result.is_some();
    let built_on = |id: &str| {
        run.tasks
            .iter()
            .filter(kept)
            .any(|task| task.deps.iter().any(|dep| dep == id))
    };
    let mut leaves = run
        .tasks
        .iter()
        .filter(kept)
        .filter(|task| !built_on(&task.id))
        .filter_map(|task| Some((&task.id, &task.result.as_ref()?.commit)));
    let Some((first, commit)) = leaves.next() else {
        return Ok(None);
    };
    let failed = |err: lumen_workspace::WorkspaceError| OrchestrationError::from(err.to_string());
    let mut combined = Combined {
        tasks: vec![first.clone()],
        commit: Some(commit.clone()),
        conflict: None,
        tested: true,
    };
    let mut all = commit.clone();
    for (id, next) in leaves {
        combined.tasks.push(id.clone());
        combined.tested = false;
        match snapshot::merge(repo, &all, next).map_err(failed)? {
            Merge::Tree(tree) => {
                let message = format!("lumen: results of run {}", run.meta.id);
                all = snapshot::merge_commit(repo, &tree, &all, next, &message).map_err(failed)?;
                combined.commit = Some(all.clone());
            }
            Merge::Conflict(files) => {
                combined.commit = None;
                combined.conflict = Some((id.clone(), files));
                break;
            }
        }
    }
    Ok(Some(combined))
}
