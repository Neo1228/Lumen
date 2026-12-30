//! Checks on a selected patch and the writes that commit it.

use super::*;

pub(super) type Target<'a> = (
    PathBuf,
    Option<String>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    &'a PlannedFile,
);

/// Write every target; on a failure restore what was already changed.
pub(super) fn write_targets(
    targets: &[Target<'_>],
    moves: &[(PathBuf, PathBuf)],
) -> Result<Vec<bool>, String> {
    // Apply all writes; on any failure restore what this call already changed.
    let mut applied: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    let origin = |path: &Path| {
        moves
            .iter()
            .find(|(_, to)| to == path)
            .map(|(from, _)| from.as_path())
    };
    let executable: Vec<bool> = targets
        .iter()
        .map(|(path, ..)| is_executable(origin(path).unwrap_or(path)))
        .collect();
    for (path, _, before, after, _) in targets {
        let mut result = write_file_op(path, after.as_deref(), true);
        if result.is_ok() {
            applied.push((path.clone(), before.clone()));
            if after.is_some()
                && let Some(Ok(source)) = origin(path).map(fs::metadata)
            {
                result = fs::set_permissions(path, source.permissions());
            }
        }
        if let Err(err) = result {
            let mut rollback_failed = 0usize;
            for (done_path, old) in applied.iter().rev() {
                if write_file_op(done_path, old.as_deref(), true).is_err() {
                    rollback_failed += 1;
                }
            }
            let message = if rollback_failed == 0 {
                format!(
                    "apply_patch failed writing {}: {err}; earlier files were rolled back",
                    path.display()
                )
            } else {
                format!(
                    "apply_patch failed writing {}: {err}; rollback could not restore {rollback_failed} file(s)",
                    path.display()
                )
            };
            return Err(message);
        }
    }
    Ok(executable)
}

/// A rename is approved whole: half of it would copy a file or lose one.
pub(super) fn check_renames(
    plan: &PatchPlan,
    complete: &ApprovalPreview,
    ids: &[String],
) -> Result<(), String> {
    let renamed = |planned: &PlannedFile| {
        plan.moves
            .iter()
            .any(|(from, to)| planned.state.resolved == *from || planned.state.resolved == *to)
    };
    let hunks: Vec<&PreviewHunk> = plan
        .files
        .iter()
        .zip(&complete.files)
        .filter(|(planned, _)| renamed(planned))
        .flat_map(|(_, shown)| &shown.hunks)
        .collect();
    let chosen = hunks.iter().filter(|hunk| ids.contains(&hunk.id)).count();
    if chosen != 0 && chosen != hunks.len() {
        return Err("apply_patch: approve every hunk of a rename, or none of them".to_owned());
    }
    Ok(())
}
