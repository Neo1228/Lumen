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
fn check_renames(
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

/// A selection must name shown hunks, and a rename whole.
pub(super) fn check_selection(
    plan: &PatchPlan,
    selection: Option<&[String]>,
    complete: Option<&ApprovalPreview>,
) -> Result<(), String> {
    let Some(ids) = selection else {
        return Ok(());
    };
    let Some(complete) = complete else {
        return Err(
            "apply_patch preview was truncated; approve or deny the whole patch".to_owned(),
        );
    };
    let known: Vec<&str> = complete
        .files
        .iter()
        .flat_map(|file| file.hunks.iter().map(|hunk| hunk.id.as_str()))
        .collect();
    if let Some(unknown) = ids.iter().find(|id| !known.contains(&id.as_str())) {
        return Err(format!(
            "apply_patch approval references unknown hunk `{unknown}`; re-run the edit"
        ));
    }
    check_renames(plan, complete, ids)
}

/// The files that change, with their bytes before and after.
pub(super) fn selected_targets<'a>(
    plan: &'a PatchPlan,
    selection: Option<&[String]>,
    complete: Option<&ApprovalPreview>,
) -> Result<Vec<Target<'a>>, String> {
    // Compute the final bytes for each file (all files or selected preview hunks).
    let mut targets: Vec<Target<'a>> = Vec::new();
    for (index, planned) in plan.files.iter().enumerate() {
        let display = &planned.state.requested;
        if let Some(ids) = selection {
            let shown = complete.and_then(|complete| complete.files.get(index));
            // The preview was built for the content approved; reject a concurrent edit.
            if let Some(preview) = shown
                && let Some(base) = preview.base_hash.as_deref()
            {
                let current_hash =
                    planned.state.original.as_deref().map(|text| {
                        content_hash(&text_encoding::encode(text, planned.state.encoding))
                    });
                if current_hash.as_deref() != Some(base) {
                    return Err(format!(
                        "apply_patch {display}: file changed after the approval preview; re-run the edit"
                    ));
                }
            }
            // Verify selected ids belong to this file or another file in the plan.
            match apply_selected_preview(planned, shown, ids) {
                Ok(Some(next)) => {
                    if next == planned.state.original {
                        continue;
                    }
                    let after_bytes = next
                        .as_ref()
                        .map(|text| text_encoding::encode_over(text, planned.state.encoding));
                    let before_bytes = planned.state.before_bytes.clone();
                    if after_bytes == before_bytes {
                        continue;
                    }
                    targets.push((
                        planned.state.resolved.clone(),
                        next,
                        before_bytes,
                        after_bytes,
                        planned,
                    ));
                }
                Ok(None) => continue,
                Err(err) => {
                    return Err(err.to_string());
                }
            }
        } else {
            let after_bytes = planned
                .after
                .as_ref()
                .map(|text| text_encoding::encode_over(text, planned.state.encoding));
            let before_bytes = planned.state.before_bytes.clone();
            if after_bytes == before_bytes {
                continue;
            }
            targets.push((
                planned.state.resolved.clone(),
                planned.after.clone(),
                before_bytes,
                after_bytes,
                planned,
            ));
        }
    }
    Ok(targets)
}
