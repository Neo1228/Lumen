//! Pull request review data from GitHub: changed files (`gh api .../files`, `gh pr diff`), review
//! threads and reactions (`gh api graphql`), auto-merge and thread actions.

use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use super::process::run_cli;
use super::{
    CLI_OUTPUT_CAP, CLI_TIMEOUT, MergeMethod, PrFile, PrThreads, Reaction, ReviewThread,
    ThreadComment,
};
use crate::error::IntegrationsError;

/// The whole diff of a large request is read in one go.
const DIFF_OUTPUT_CAP: usize = 8 * 1024 * 1024;
const DIFF_TIMEOUT: Duration = Duration::from_secs(40);

fn run_gh(cwd: &Path, args: &[&str]) -> Result<String, IntegrationsError> {
    run_cli("gh", args, Some(cwd), CLI_TIMEOUT, CLI_OUTPUT_CAP)
}

/// `jq` program that keeps the listing columns and drops the patches.
const FILES_JQ: &str = ".[] | {path: .filename, old: (.previous_filename // \"\"), status: .status, additions: .additions, deletions: .deletions}";

fn parse_file_lines(out: &str) -> Vec<PrFile> {
    out.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
        .filter_map(|entry| {
            let path = entry.get("path")?.as_str()?.to_owned();
            let count = |key: &str| {
                entry
                    .get(key)
                    .and_then(Value::as_u64)
                    .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
            };
            Some(PrFile {
                path,
                old_path: entry
                    .get("old")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                status: entry
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("modified")
                    .to_owned(),
                additions: count("additions"),
                deletions: count("deletions"),
                patch: String::new(),
            })
        })
        .collect()
}

/// Split the output of `git diff` / `gh pr diff` into `(new path, patch from the first hunk)`
/// sections, one per file.
pub fn parse_diff_sections(diff: &str) -> Vec<(String, String)> {
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut in_hunks = false;
    for line in diff.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let head = rest.trim_end();
            let path = head
                .rsplit_once(" b/")
                .map_or(head, |(_, new)| new)
                .trim_matches('"')
                .to_owned();
            sections.push((path, String::new()));
            in_hunks = false;
            continue;
        }
        let Some((_, body)) = sections.last_mut() else {
            continue;
        };
        if line.starts_with("@@") {
            in_hunks = true;
        }
        if in_hunks {
            body.push_str(line);
        }
    }
    sections
}

/// Changed files of pull request `number` with their patches.
pub fn github_pr_files(cwd: &Path, number: u64) -> Result<Vec<PrFile>, IntegrationsError> {
    let endpoint = format!("repos/{{owner}}/{{repo}}/pulls/{number}/files?per_page=100");
    let listing = run_gh(cwd, &["api", &endpoint, "--paginate", "--jq", FILES_JQ])?;
    let mut files = parse_file_lines(&listing);
    let number_text = number.to_string();
    // Patches are a nicety: a failed diff read still lists the files.
    if let Ok(diff) = run_cli(
        "gh",
        &["pr", "diff", &number_text, "--color=never"],
        Some(cwd),
        DIFF_TIMEOUT,
        DIFF_OUTPUT_CAP,
    ) {
        let sections = parse_diff_sections(&diff);
        for file in &mut files {
            if let Some((_, patch)) = sections.iter().find(|(path, _)| *path == file.path) {
                file.patch.clone_from(patch);
            }
        }
    }
    Ok(files)
}

const THREADS_QUERY: &str = r"query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){headRefOid comments(first:100){nodes{url reactionGroups{content reactors{totalCount}}}} reviewThreads(first:100){nodes{id isResolved isOutdated viewerCanResolve path line originalLine comments(first:50){nodes{id url body createdAt author{login} reactionGroups{content reactors{totalCount}}}}}}}}}";

pub(super) fn reactions_of(groups: Option<&Value>) -> Vec<Reaction> {
    groups
        .and_then(Value::as_array)
        .map(|groups| {
            groups
                .iter()
                .filter_map(|group| {
                    let content = group.get("content")?.as_str()?.to_owned();
                    let count = group.pointer("/reactors/totalCount")?.as_u64()?;
                    (count > 0).then(|| Reaction {
                        content,
                        count: u32::try_from(count).unwrap_or(u32::MAX),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn text_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

/// Parse the output of the review threads query.
pub fn parse_pr_threads(json: &str) -> Result<PrThreads, String> {
    let root: Value =
        serde_json::from_str(json).map_err(|err| format!("invalid gh api graphql JSON: {err}"))?;
    if let Some(errors) = root.get("errors").and_then(Value::as_array)
        && let Some(first) = errors.first()
    {
        return Err(text_of(first, "message"));
    }
    let Some(pr) = root.pointer("/data/repository/pullRequest") else {
        return Err("unexpected gh api graphql JSON".to_owned());
    };
    let nodes = |pointer: &str| -> Vec<Value> {
        pr.pointer(pointer)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let comment_reactions = nodes("/comments/nodes")
        .iter()
        .filter_map(|node| {
            let url = text_of(node, "url");
            let reactions = reactions_of(node.get("reactionGroups"));
            (!url.is_empty() && !reactions.is_empty()).then_some((url, reactions))
        })
        .collect();
    let threads = nodes("/reviewThreads/nodes")
        .iter()
        .map(|node| {
            let line = node
                .get("line")
                .and_then(Value::as_u64)
                .or_else(|| node.get("originalLine").and_then(Value::as_u64))
                .and_then(|n| u32::try_from(n).ok());
            let comments = node
                .pointer("/comments/nodes")
                .and_then(Value::as_array)
                .map(|comments| {
                    comments
                        .iter()
                        .map(|comment| ThreadComment {
                            id: text_of(comment, "id"),
                            author: comment
                                .pointer("/author/login")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                            body: text_of(comment, "body"),
                            created_at: text_of(comment, "createdAt"),
                            url: text_of(comment, "url"),
                            reactions: reactions_of(comment.get("reactionGroups")),
                        })
                        .collect()
                })
                .unwrap_or_default();
            ReviewThread {
                id: text_of(node, "id"),
                path: text_of(node, "path"),
                line,
                resolved: node
                    .get("isResolved")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                outdated: node
                    .get("isOutdated")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                can_resolve: node
                    .get("viewerCanResolve")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                comments,
            }
        })
        .collect();
    Ok(PrThreads {
        threads,
        comment_reactions,
        head_oid: text_of(pr, "headRefOid"),
    })
}

/// Review threads and comment reactions of pull request `number`.
pub fn github_pr_threads(cwd: &Path, number: u64) -> Result<PrThreads, IntegrationsError> {
    let query = format!("query={THREADS_QUERY}");
    let number_field = format!("number={number}");
    let stdout = run_gh(
        cwd,
        &[
            "api",
            "graphql",
            "-f",
            &query,
            "-F",
            "owner={owner}",
            "-F",
            "name={repo}",
            "-F",
            &number_field,
        ],
    )?;
    parse_pr_threads(&stdout).map_err(IntegrationsError::from)
}

/// Arm or disarm auto-merge on pull request `number`.
pub fn github_pr_auto_merge(
    cwd: &Path,
    number: u64,
    enable: bool,
    method: MergeMethod,
) -> Result<String, IntegrationsError> {
    let number_text = number.to_string();
    if enable {
        let flag = format!("--{}", method.flag());
        run_gh(cwd, &["pr", "merge", &number_text, "--auto", &flag])?;
        Ok(format!(
            "Auto-merge enabled on #{number} ({})",
            method.flag()
        ))
    } else {
        run_gh(cwd, &["pr", "merge", &number_text, "--disable-auto"])?;
        Ok(format!("Auto-merge disabled on #{number}"))
    }
}

/// Resolve or reopen a review thread.
pub fn github_resolve_thread(
    cwd: &Path,
    thread_id: &str,
    resolved: bool,
) -> Result<(), IntegrationsError> {
    let mutation = if resolved {
        "mutation($id:ID!){resolveReviewThread(input:{threadId:$id}){thread{id isResolved}}}"
    } else {
        "mutation($id:ID!){unresolveReviewThread(input:{threadId:$id}){thread{id isResolved}}}"
    };
    let query = format!("query={mutation}");
    let id = format!("id={thread_id}");
    run_gh(cwd, &["api", "graphql", "-f", &query, "-F", &id])?;
    Ok(())
}

/// Reply in a review thread.
pub fn github_thread_reply(
    cwd: &Path,
    thread_id: &str,
    body: &str,
) -> Result<(), IntegrationsError> {
    if body.trim().is_empty() {
        return Err("reply body is required".to_owned().into());
    }
    let mutation = "mutation($id:ID!,$body:String!){addPullRequestReviewThreadReply(input:{pullRequestReviewThreadId:$id,body:$body}){comment{id}}}";
    let query = format!("query={mutation}");
    let id = format!("id={thread_id}");
    let body_field = format!("body={body}");
    run_gh(
        cwd,
        &["api", "graphql", "-f", &query, "-F", &id, "-f", &body_field],
    )?;
    Ok(())
}

/// Comment on a whole file of pull request `number`.
pub fn github_file_comment(
    cwd: &Path,
    number: u64,
    head_oid: &str,
    path: &str,
    body: &str,
) -> Result<(), IntegrationsError> {
    if body.trim().is_empty() {
        return Err("comment body is required".to_owned().into());
    }
    if head_oid.trim().is_empty() {
        return Err("the pull request head is not loaded yet".to_owned().into());
    }
    let endpoint = format!("repos/{{owner}}/{{repo}}/pulls/{number}/comments");
    let body_field = format!("body={body}");
    let commit_field = format!("commit_id={head_oid}");
    let path_field = format!("path={path}");
    run_gh(
        cwd,
        &[
            "api",
            &endpoint,
            "-f",
            &body_field,
            "-f",
            &commit_field,
            "-f",
            &path_field,
            "-f",
            "subject_type=file",
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn file_lines_read_counts_and_renames() {
        let files = parse_file_lines(
            "{\"path\":\"a.rs\",\"old\":\"\",\"status\":\"modified\",\"additions\":3,\"deletions\":1}\n\
             not json\n\
             {\"path\":\"b.rs\",\"old\":\"c.rs\",\"status\":\"renamed\",\"additions\":0,\"deletions\":0}\n",
        );
        assert_eq!(files.len(), 2);
        assert_eq!((files[0].additions, files[0].deletions), (3, 1));
        assert_eq!(files[1].old_path, "c.rs");
        assert_eq!(files[1].status, "renamed");
    }

    #[test]
    fn diff_sections_split_per_file_and_keep_hunks_only() {
        let diff = "diff --git a/x.rs b/x.rs\nindex 1..2 100644\n--- a/x.rs\n+++ b/x.rs\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/y b/y\nnew file mode 100644\n--- /dev/null\n+++ b/y\n@@ -0,0 +1 @@\n+z\n";
        let sections = parse_diff_sections(diff);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].0, "x.rs");
        assert_eq!(sections[0].1, "@@ -1 +1 @@\n-a\n+b\n");
        assert_eq!(sections[1].0, "y");
        assert!(sections[1].1.starts_with("@@ -0,0 +1 @@"));
    }

    #[test]
    fn threads_parse_resolution_replies_and_reactions() {
        let payload = json!({"data": {"repository": {"pullRequest": {
            "headRefOid": "abc123",
            "comments": {"nodes": [
                {"url": "https://x/c1", "reactionGroups": [
                    {"content": "THUMBS_UP", "reactors": {"totalCount": 2}},
                    {"content": "HEART", "reactors": {"totalCount": 0}}]},
                {"url": "https://x/c2", "reactionGroups": []}]},
            "reviewThreads": {"nodes": [
                {"id": "T1", "isResolved": false, "isOutdated": false, "viewerCanResolve": true,
                 "path": "src/a.rs", "line": 12, "originalLine": 10,
                 "comments": {"nodes": [
                    {"id": "C1", "url": "u1", "body": "Why?", "createdAt": "2026-12-19T10:00:00Z",
                     "author": {"login": "ana"}, "reactionGroups": [
                        {"content": "EYES", "reactors": {"totalCount": 1}}]},
                    {"id": "C2", "url": "u2", "body": "Because.", "createdAt": "2026-12-19T11:00:00Z",
                     "author": {"login": "bo"}, "reactionGroups": []}]}},
                {"id": "T2", "isResolved": true, "isOutdated": true, "viewerCanResolve": false,
                 "path": "b.rs", "line": null, "originalLine": 4, "comments": {"nodes": []}}]}
        }}}})
        .to_string();
        let parsed = parse_pr_threads(&payload).expect("parses");
        assert_eq!(parsed.head_oid, "abc123");
        assert_eq!(parsed.comment_reactions.len(), 1);
        assert_eq!(parsed.comment_reactions[0].1[0].count, 2);
        assert_eq!(parsed.threads.len(), 2);
        let first = &parsed.threads[0];
        assert!(!first.resolved && first.can_resolve);
        assert_eq!(first.line, Some(12));
        assert_eq!(first.comments.len(), 2);
        assert_eq!(first.comments[0].reactions[0].content, "EYES");
        let second = &parsed.threads[1];
        assert!(second.resolved && second.outdated);
        assert_eq!(second.line, Some(4), "falls back to the original line");
    }

    #[test]
    fn graphql_errors_surface_their_message() {
        let err =
            parse_pr_threads(r#"{"errors":[{"message":"Could not resolve"}]}"#).expect_err("error");
        assert_eq!(err, "Could not resolve");
        assert!(parse_pr_threads("nope").is_err());
    }
}
