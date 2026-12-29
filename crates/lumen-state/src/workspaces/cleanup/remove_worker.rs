//! Removing the chosen worktrees off the UI thread.

use super::*;

/// Worker half: remove each confirmed worktree and report one line per worktree.
pub(crate) fn remove_worker(
    data_dir: &std::path::Path,
    jobs: &[Candidate],
    progress: &Mutex<String>,
) -> Vec<CleanupResult> {
    let mut results = Vec::new();
    for (index, candidate) in jobs.iter().enumerate() {
        let name = candidate
            .path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        if let Ok(mut slot) = progress.lock() {
            *slot = lumen_i18n::tr_with(
                "korean.msg.removing_of",
                &[
                    ("name", &name),
                    ("a1", &(index + 1)),
                    ("count", &jobs.len()),
                ],
            );
        }
        // The scan may be minutes old: read the worktree again and refuse to delete work that
        // appeared since the review (new uncommitted files, new unpushed commits).
        let fresh = worktree_scan::evidence(&candidate.path, &candidate.base);
        let new_dirty = fresh.dirty.saturating_sub(candidate.evidence.dirty);
        let new_ahead = fresh
            .ahead
            .unwrap_or(0)
            .saturating_sub(candidate.evidence.ahead.unwrap_or(0));
        if new_dirty > 0 || new_ahead > 0 {
            results.push(CleanupResult {
                outcome: CleanupOutcome::Skipped,
                text: lumen_i18n::tr_with(
                    "korean.msg.skipped_it_changed_after_the_review_unco",
                    &[
                        ("name", &name),
                        ("new_dirty", &new_dirty),
                        ("new_ahead", &new_ahead),
                    ],
                ),
                name,
            });
            continue;
        }
        // Nor files git ignores that the review did not list.
        let unreviewed = (fresh.ignored_unknown && !candidate.evidence.ignored_unknown)
            || fresh
                .ignored
                .iter()
                .any(|file| !candidate.evidence.ignored.contains(file));
        if unreviewed {
            results.push(CleanupResult {
                outcome: CleanupOutcome::Skipped,
                text: lumen_i18n::tr_with("git.ignored.skipped", &[("name", &name)]),
                name,
            });
            continue;
        }
        // A worktree with uncommitted changes needs `--force`: the confirmation said so.
        let force = candidate.evidence.dirty > 0;
        let outcome =
            lumen_workspace::repo_config::run_archive(data_dir, &candidate.root, &candidate.path)
                .and_then(|()| {
                    worktree_scan::remove(
                        &candidate.root,
                        &candidate.path,
                        candidate.branch.as_deref(),
                        force,
                    )
                    .map_err(|err| err.to_string())
                });
        results.push(match outcome {
            Ok(()) => CleanupResult {
                outcome: CleanupOutcome::Removed,
                text: lumen_i18n::tr_with("state_fix.cleanup.removed", &[("name", &name)]),
                name,
            },
            Err(reason) => CleanupResult {
                outcome: CleanupOutcome::Failed,
                text: lumen_i18n::tr_with(
                    "state_fix.cleanup.failed",
                    &[
                        ("name", &name),
                        ("reason", &lumen_i18n::error_text::localize(&reason)),
                    ],
                ),
                name,
            },
        });
    }
    results
}
