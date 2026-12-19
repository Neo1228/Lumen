//! Merge request review data from GitLab: changed files, discussions, auto-merge ("merge when the
//! pipeline succeeds") and discussion actions, all through `glab api`.

use std::path::Path;

use serde_json::Value;

use super::gitlab::{resolve_mr_iid, run_glab};
use super::json::array;
use super::{MergeMethod, PrFile, PrThreads, ReviewThread, ThreadComment};
use crate::error::IntegrationsError;

fn text_of(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

/// Added and removed line counts of a hunk-only patch (GitLab sends no file header).
fn count_lines(patch: &str) -> (u32, u32) {
    let (mut added, mut removed) = (0u32, 0u32);
    for line in patch.lines() {
        if line.starts_with('+') {
            added += 1;
        } else if line.starts_with('-') {
            removed += 1;
        }
    }
    (added, removed)
}

/// Parse the merge request `diffs` array.
pub(super) fn parse_gitlab_files(json: &str) -> Vec<PrFile> {
    array(json)
        .into_iter()
        .filter_map(|entry| {
            let path = text_of(&entry, "/new_path");
            if path.is_empty() {
                return None;
            }
            let old = text_of(&entry, "/old_path");
            let flag = |key: &str| entry.get(key).and_then(Value::as_bool).unwrap_or(false);
            let status = if flag("new_file") {
                "added"
            } else if flag("deleted_file") {
                "removed"
            } else if flag("renamed_file") || old != path {
                "renamed"
            } else {
                "modified"
            };
            let patch = text_of(&entry, "/diff");
            let (additions, deletions) = count_lines(&patch);
            Some(PrFile {
                old_path: if old == path { String::new() } else { old },
                path,
                status: status.to_owned(),
                additions,
                deletions,
                patch,
            })
        })
        .collect()
}

/// Changed files of merge request `number` with their patches.
pub fn gitlab_pr_files(cwd: &Path, number: u64) -> Result<Vec<PrFile>, IntegrationsError> {
    let endpoint = format!("projects/:id/merge_requests/{number}/diffs?per_page=100");
    let stdout = run_glab(cwd, &["api", &endpoint, "--paginate"])?;
    Ok(parse_gitlab_files(&stdout))
}

/// Parse the merge request `discussions` array into review threads.
pub(super) fn parse_gitlab_threads(json: &str) -> Vec<ReviewThread> {
    array(json)
        .into_iter()
        .filter_map(|discussion| {
            let notes: Vec<&Value> = discussion
                .get("notes")?
                .as_array()?
                .iter()
                .filter(|note| !note.get("system").and_then(Value::as_bool).unwrap_or(false))
                .collect();
            let first = notes.first()?;
            // Plain conversation comments are not threads of the diff.
            let resolvable = first
                .get("resolvable")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let path = {
                let new = text_of(first, "/position/new_path");
                if new.is_empty() {
                    text_of(first, "/position/old_path")
                } else {
                    new
                }
            };
            if !resolvable && path.is_empty() {
                return None;
            }
            let line = first
                .pointer("/position/new_line")
                .and_then(Value::as_u64)
                .or_else(|| first.pointer("/position/old_line").and_then(Value::as_u64))
                .and_then(|n| u32::try_from(n).ok());
            let resolved = notes
                .iter()
                .filter(|note| note.get("resolvable").and_then(Value::as_bool) == Some(true))
                .all(|note| note.get("resolved").and_then(Value::as_bool) == Some(true));
            Some(ReviewThread {
                id: text_of(&discussion, "/id"),
                path,
                line,
                resolved: resolvable && resolved,
                outdated: false,
                can_resolve: resolvable,
                comments: notes
                    .iter()
                    .map(|note| ThreadComment {
                        id: text_of(note, "/id"),
                        author: {
                            let name = text_of(note, "/author/name");
                            if name.is_empty() {
                                text_of(note, "/author/username")
                            } else {
                                name
                            }
                        },
                        body: text_of(note, "/body"),
                        created_at: text_of(note, "/created_at"),
                        url: String::new(),
                        reactions: Vec::new(),
                    })
                    .collect(),
            })
        })
        .collect()
}

/// Discussions of merge request `number` as review threads.
pub fn gitlab_pr_threads(cwd: &Path, number: u64) -> Result<PrThreads, IntegrationsError> {
    let endpoint = format!("projects/:id/merge_requests/{number}/discussions?per_page=100");
    let stdout = run_glab(cwd, &["api", &endpoint, "--paginate"])?;
    Ok(PrThreads {
        threads: parse_gitlab_threads(&stdout),
        ..PrThreads::default()
    })
}

/// Arm or disarm "merge when the pipeline succeeds" on merge request `number`.
pub fn gitlab_pr_auto_merge(
    cwd: &Path,
    number: u64,
    enable: bool,
    method: MergeMethod,
) -> Result<String, IntegrationsError> {
    let iid = number.to_string();
    if enable {
        let mut args = vec![
            "mr",
            "merge",
            iid.as_str(),
            "--yes",
            "--when-pipeline-succeeds",
        ];
        if method == MergeMethod::Squash {
            args.push("--squash");
        }
        run_glab(cwd, &args)?;
        Ok(format!("Auto-merge enabled on !{number}"))
    } else {
        let endpoint =
            format!("projects/:id/merge_requests/{number}/cancel_merge_when_pipeline_succeeds");
        run_glab(cwd, &["api", "-X", "POST", &endpoint])?;
        Ok(format!("Auto-merge disabled on !{number}"))
    }
}

/// Resolve or reopen a discussion.
pub fn gitlab_resolve_thread(
    cwd: &Path,
    number: u64,
    thread_id: &str,
    resolved: bool,
) -> Result<(), IntegrationsError> {
    check_id(thread_id)?;
    let endpoint = format!("projects/:id/merge_requests/{number}/discussions/{thread_id}");
    let flag = format!("resolved={resolved}");
    run_glab(cwd, &["api", "-X", "PUT", &endpoint, "-f", &flag])?;
    Ok(())
}

/// Reply in a discussion.
pub fn gitlab_thread_reply(
    cwd: &Path,
    number: u64,
    thread_id: &str,
    body: &str,
) -> Result<(), IntegrationsError> {
    check_id(thread_id)?;
    if body.trim().is_empty() {
        return Err("reply body is required".to_owned().into());
    }
    let endpoint = format!("projects/:id/merge_requests/{number}/discussions/{thread_id}/notes");
    let field = format!("body={body}");
    run_glab(cwd, &["api", "-X", "POST", &endpoint, "-f", &field])?;
    Ok(())
}

/// Comment on a file: GitLab anchors discussions to lines, so the file is named in a plain
/// comment on the merge request.
pub fn gitlab_file_comment(
    cwd: &Path,
    number: u64,
    _head_oid: &str,
    path: &str,
    body: &str,
) -> Result<(), IntegrationsError> {
    if body.trim().is_empty() {
        return Err("comment body is required".to_owned().into());
    }
    let iid = resolve_mr_iid(cwd, &number.to_string())?;
    let text = format!("`{path}`\n\n{body}");
    run_glab(cwd, &["mr", "note", &iid, "-m", &text])?;
    Ok(())
}

fn check_id(id: &str) -> Result<(), IntegrationsError> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("invalid discussion id".to_owned().into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn files_get_status_and_counts_from_the_patch() {
        let files = parse_gitlab_files(
            &json!([
                {"old_path": "a.rs", "new_path": "a.rs", "new_file": false, "renamed_file": false,
                 "deleted_file": false, "diff": "@@ -1,2 +1,2 @@\n a\n-b\n+c\n+d\n"},
                {"old_path": "x", "new_path": "y", "renamed_file": true, "diff": ""},
                {"old_path": "n", "new_path": "n", "new_file": true, "diff": "@@ -0,0 +1 @@\n+z\n"}
            ])
            .to_string(),
        );
        assert_eq!(files.len(), 3);
        assert_eq!((files[0].additions, files[0].deletions), (2, 1));
        assert_eq!(files[0].status, "modified");
        assert_eq!(files[1].status, "renamed");
        assert_eq!(files[1].old_path, "x");
        assert_eq!(files[2].status, "added");
    }

    #[test]
    fn discussions_become_threads_and_plain_comments_are_skipped() {
        let threads = parse_gitlab_threads(
            &json!([
                {"id": "abc1", "notes": [
                    {"id": 1, "system": false, "resolvable": true, "resolved": false,
                     "author": {"username": "ana"}, "body": "Rename this",
                     "created_at": "2026-12-19T10:00:00Z",
                     "position": {"new_path": "a.rs", "new_line": 7}},
                    {"id": 2, "system": false, "resolvable": true, "resolved": false,
                     "author": {"username": "bo"}, "body": "Done", "created_at": "t"}]},
                {"id": "abc2", "notes": [
                    {"id": 3, "system": false, "resolvable": false, "author": {"username": "cy"},
                     "body": "General", "created_at": "t"}]},
                {"id": "abc3", "notes": [
                    {"id": 4, "system": true, "resolvable": false, "body": "merged"}]},
                {"id": "abc4", "notes": [
                    {"id": 5, "system": false, "resolvable": true, "resolved": true,
                     "author": {"username": "ana"}, "body": "ok", "created_at": "t",
                     "position": {"old_path": "b.rs", "old_line": 3}}]}
            ])
            .to_string(),
        );
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0].path, "a.rs");
        assert_eq!(threads[0].line, Some(7));
        assert!(!threads[0].resolved && threads[0].can_resolve);
        assert_eq!(threads[0].comments.len(), 2);
        assert!(threads[1].resolved);
        assert_eq!(threads[1].path, "b.rs");
    }

    #[test]
    fn discussion_ids_are_checked() {
        assert!(check_id("0a1b").is_ok());
        assert!(check_id("../x").is_err());
        assert!(check_id("").is_err());
    }
}
