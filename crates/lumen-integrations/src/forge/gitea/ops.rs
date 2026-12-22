//! Gitea and Forgejo lifecycle, review-thread, edit and CI-log calls (`/api/v1`).

use serde_json::{Value, json};

#[cfg(test)]
mod tests;

use super::GiteaClient;
use crate::forge::hosted::{LOG_LINES, ensure_ok, str_at, tail_lines};
use crate::forge::review::parse_diff_sections;
use crate::forge::{ForgeCaps, PrEdit, PrFile, PrThreads, Reaction, ReviewThread, ThreadComment};

const HOST: &str = "Gitea";
/// Pages (50 rows each) read for the changed files and the review list.
const MAX_PAGES: usize = 6;
const PAGE: usize = 50;

/// What the Gitea API offers (REST reference, `/repos/{owner}/{repo}/pulls`, `/actions`).
pub(super) fn caps() -> ForgeCaps {
    ForgeCaps {
        close: true,
        reopen: true,
        draft: true,
        update_branch: true,
        rerun_checks: true,
        threads: true,
        file_comment: false,
        edit: true,
        check_log: true,
    }
}

/// `title` without a work-in-progress prefix (`WIP:`, `[WIP]`).
pub(super) fn strip_wip(title: &str) -> String {
    let trimmed = title.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    for prefix in ["wip:", "[wip]"] {
        if lower.starts_with(prefix) {
            return trimmed[prefix.len()..].trim_start().to_owned();
        }
    }
    trimmed.to_owned()
}

/// Thread id: `<first comment id>:<line>:<path>`.
fn thread_id(first: u64, line: u32, path: &str) -> String {
    format!("{first}:{line}:{path}")
}

fn parse_thread_id(id: &str) -> Result<(u64, u32, String), String> {
    let mut parts = id.splitn(3, ':');
    let comment = parts.next().and_then(|p| p.parse().ok());
    let line = parts.next().and_then(|p| p.parse().ok());
    let path = parts.next().filter(|p| !p.is_empty());
    match (comment, line, path) {
        (Some(comment), Some(line), Some(path)) => Ok((comment, line, path.to_owned())),
        _ => Err(format!("'{id}' is not a Gitea review thread")),
    }
}

/// Numeric id after `marker` in `url`.
fn index_after(url: &str, marker: &str) -> Option<u64> {
    let tail = url.split_once(marker)?.1;
    let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

impl GiteaClient {
    fn send(
        &self,
        method: &'static str,
        url: &str,
        body: Option<&Value>,
    ) -> Result<crate::rest::Reply, String> {
        let mut call = self.call(method, url)?;
        if let Some(body) = body {
            call = call.json(body);
        }
        ensure_ok(HOST, call.send().map_err(|e| e.to_string())?)
    }

    pub(super) fn do_set_open(&self, number: u64, open: bool) -> Result<String, String> {
        let state = if open { "open" } else { "closed" };
        self.send(
            "PATCH",
            &format!("{}/pulls/{number}", self.repo_url()),
            Some(&json!({"state": state})),
        )?;
        Ok(if open {
            format!("Reopened #{number}")
        } else {
            format!("Closed #{number}")
        })
    }

    /// Gitea marks a draft by a `WIP:` title prefix; the API has no separate flag.
    pub(super) fn do_set_draft(&self, number: u64, draft: bool) -> Result<String, String> {
        let (review, _) = self.pr_by_number_inner(number)?;
        let bare = strip_wip(&review.pr.title);
        let title = if draft { format!("WIP: {bare}") } else { bare };
        self.send(
            "PATCH",
            &format!("{}/pulls/{number}", self.repo_url()),
            Some(&json!({"title": title})),
        )?;
        Ok(if draft {
            format!("#{number} is a draft")
        } else {
            format!("#{number} is ready for review")
        })
    }

    pub(super) fn do_update_branch(&self, number: u64) -> Result<String, String> {
        self.send(
            "POST",
            &format!("{}/pulls/{number}/update?style=merge", self.repo_url()),
            None,
        )?;
        Ok(format!("Merged the base branch into #{number}"))
    }

    pub(super) fn do_pr_files(&self, number: u64) -> Result<Vec<PrFile>, String> {
        let mut files: Vec<PrFile> = Vec::new();
        for page in 1..=MAX_PAGES {
            let url = format!(
                "{}/pulls/{number}/files?limit={PAGE}&page={page}",
                self.repo_url()
            );
            let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
            let rows = body.as_array().cloned().unwrap_or_default();
            let count = |row: &Value, key: &str| {
                row.get(key)
                    .and_then(Value::as_u64)
                    .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
            };
            files.extend(rows.iter().map(|row| PrFile {
                path: str_at(row, "/filename"),
                old_path: str_at(row, "/previous_filename"),
                status: match str_at(row, "/status").as_str() {
                    "deleted" => "removed".to_owned(),
                    "" | "changed" => "modified".to_owned(),
                    other => other.to_owned(),
                },
                additions: count(row, "additions"),
                deletions: count(row, "deletions"),
                patch: String::new(),
            }));
            if rows.len() < PAGE {
                break;
            }
        }
        // Patches are a nicety: a failed diff read still lists the files.
        if let Ok(reply) = self.get(&format!("{}/pulls/{number}.diff", self.repo_url())) {
            let sections = parse_diff_sections(&reply.body);
            for file in &mut files {
                if let Some((_, patch)) = sections.iter().find(|(path, _)| *path == file.path) {
                    file.patch.clone_from(patch);
                }
            }
        }
        Ok(files)
    }

    pub(super) fn do_pr_threads(&self, number: u64) -> Result<PrThreads, String> {
        let (review, _) = self.pr_by_number_inner(number)?;
        let mut comments: Vec<Value> = Vec::new();
        for page in 1..=MAX_PAGES {
            let url = format!(
                "{}/pulls/{number}/reviews?limit={PAGE}&page={page}",
                self.repo_url()
            );
            let reviews = self.get(&url)?.json().map_err(|e| e.to_string())?;
            let rows = reviews.as_array().cloned().unwrap_or_default();
            for row in &rows {
                let has_comments = row
                    .get("comments_count")
                    .and_then(Value::as_u64)
                    .is_none_or(|n| n > 0);
                let Some(id) = row
                    .get("id")
                    .and_then(Value::as_u64)
                    .filter(|_| has_comments)
                else {
                    continue;
                };
                let url = format!("{}/pulls/{number}/reviews/{id}/comments", self.repo_url());
                let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
                comments.extend(body.as_array().cloned().unwrap_or_default());
            }
            if rows.len() < PAGE {
                break;
            }
        }
        comments.sort_by_key(|c| c.get("id").and_then(Value::as_u64).unwrap_or(0));
        let mut threads: Vec<ReviewThread> = Vec::new();
        for comment in &comments {
            let Some(id) = comment.get("id").and_then(Value::as_u64) else {
                continue;
            };
            let path = str_at(comment, "/path");
            if path.is_empty() {
                continue;
            }
            let position = comment
                .get("position")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0);
            let original = comment
                .get("original_position")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let item = ThreadComment {
                id: id.to_string(),
                author: str_at(comment, "/user/login"),
                body: str_at(comment, "/body"),
                created_at: str_at(comment, "/created_at"),
                url: str_at(comment, "/html_url"),
                reactions: Vec::<Reaction>::new(),
            };
            if let Some(thread) = threads
                .iter_mut()
                .find(|t| t.path == path && t.line.unwrap_or(0) == position)
            {
                thread.comments.push(item);
                continue;
            }
            threads.push(ReviewThread {
                id: thread_id(id, position, &path),
                path,
                line: (position > 0).then_some(position),
                resolved: comment.get("resolver").is_some_and(|r| !r.is_null()),
                outdated: position == 0 && original > 0,
                can_resolve: true,
                comments: vec![item],
            });
        }
        Ok(PrThreads {
            threads,
            comment_reactions: Vec::new(),
            head_oid: review.head_sha,
        })
    }

    pub(super) fn do_resolve_thread(
        &self,
        number: u64,
        thread: &str,
        resolved: bool,
    ) -> Result<(), String> {
        let _ = number;
        let (comment, ..) = parse_thread_id(thread)?;
        let verb = if resolved { "resolve" } else { "unresolve" };
        self.send(
            "POST",
            &format!("{}/pulls/comments/{comment}/{verb}", self.repo_url()),
            None,
        )
        .map(|_| ())
    }

    /// A reply is a new review comment at the thread's file and line; Gitea groups it there.
    pub(super) fn do_thread_reply(
        &self,
        number: u64,
        thread: &str,
        body: &str,
    ) -> Result<(), String> {
        let (_, line, path) = parse_thread_id(thread)?;
        if line == 0 {
            return Err("this thread is outdated; reply to it on the Gitea page".to_owned());
        }
        let payload = json!({
            "event": "COMMENT",
            "body": "",
            "comments": [{"path": path, "body": body, "new_position": line, "old_position": 0}],
        });
        self.send(
            "POST",
            &format!("{}/pulls/{number}/reviews", self.repo_url()),
            Some(&payload),
        )
        .map(|_| ())
    }

    pub(super) fn do_edit(&self, number: u64, edit: &PrEdit) -> Result<String, String> {
        if edit.is_empty() {
            return Ok(format!("Nothing to change on #{number}"));
        }
        let (_, current) = self.pr_json(number)?;
        let names = |pointer: &str| -> Vec<String> {
            current
                .pointer(pointer)
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .map(|row| {
                            let login = str_at(row, "/login");
                            if login.is_empty() {
                                str_at(row, "/name")
                            } else {
                                login
                            }
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let apply = |have: Vec<String>, add: &[String], remove: &[String]| -> Vec<String> {
            let mut out: Vec<String> = have
                .into_iter()
                .filter(|n| !remove.iter().any(|r| r.eq_ignore_ascii_case(n)))
                .collect();
            for name in add {
                if !out.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                    out.push(name.clone());
                }
            }
            out
        };
        let mut patch = serde_json::Map::new();
        if let Some(title) = &edit.title {
            patch.insert("title".into(), json!(title));
        }
        if let Some(body) = &edit.body {
            patch.insert("body".into(), json!(body));
        }
        if !edit.add_assignees.is_empty() || !edit.remove_assignees.is_empty() {
            let wanted = apply(
                names("/assignees"),
                &edit.add_assignees,
                &edit.remove_assignees,
            );
            patch.insert("assignees".into(), json!(wanted));
        }
        if !patch.is_empty() {
            self.send(
                "PATCH",
                &format!("{}/pulls/{number}", self.repo_url()),
                Some(&Value::Object(patch)),
            )?;
        }
        if !edit.add_labels.is_empty() || !edit.remove_labels.is_empty() {
            let wanted = apply(names("/labels"), &edit.add_labels, &edit.remove_labels);
            self.send(
                "PUT",
                &format!("{}/issues/{number}/labels", self.repo_url()),
                Some(&json!({"labels": wanted})),
            )?;
        }
        let reviewers = format!("{}/pulls/{number}/requested_reviewers", self.repo_url());
        if !edit.add_reviewers.is_empty() {
            self.send(
                "POST",
                &reviewers,
                Some(&json!({"reviewers": edit.add_reviewers})),
            )?;
        }
        if !edit.remove_reviewers.is_empty() {
            self.send(
                "DELETE",
                &reviewers,
                Some(&json!({"reviewers": edit.remove_reviewers})),
            )?;
        }
        Ok(format!("Updated #{number}"))
    }

    /// The Actions run whose web index is `index` (status links use the index, the API ids).
    fn run_id_for_index(&self, index: u64) -> Result<u64, String> {
        let url = format!("{}/actions/runs?limit=50", self.repo_url());
        let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
        body.get("workflow_runs")
            .and_then(Value::as_array)
            .and_then(|runs| {
                runs.iter()
                    .find(|run| run.get("run_number").and_then(Value::as_u64) == Some(index))
            })
            .and_then(|run| run.get("id").and_then(Value::as_u64))
            .ok_or_else(|| format!("Gitea has no Actions run #{index} among the recent runs"))
    }

    pub(super) fn do_check_log(&self, url: &str) -> Result<String, String> {
        let run_index =
            index_after(url, "/actions/runs/").ok_or("this check is not a Gitea Actions job")?;
        let job_index = index_after(url, "/jobs/").unwrap_or(0);
        let run = self.run_id_for_index(run_index)?;
        let jobs = self
            .get(&format!("{}/actions/runs/{run}/jobs", self.repo_url()))?
            .json()
            .map_err(|e| e.to_string())?;
        let job = jobs
            .get("jobs")
            .and_then(Value::as_array)
            .and_then(|rows| rows.get(usize::try_from(job_index).unwrap_or(0)))
            .and_then(|row| row.get("id").and_then(Value::as_u64))
            .ok_or("Gitea listed no job for this check")?;
        let reply = self.get(&format!("{}/actions/jobs/{job}/logs", self.repo_url()))?;
        Ok(tail_lines(&reply.body, LOG_LINES))
    }

    /// Re-run the failed jobs of every Actions run behind a failed check of `number`.
    pub(super) fn do_rerun_checks(&self, number: u64) -> Result<String, String> {
        let checks = crate::forge::HostedReview::checks(self, number)?;
        let mut runs: Vec<u64> = Vec::new();
        for check in checks.items.iter().filter(|c| c.is_rerunnable()) {
            if let Some(index) = index_after(&check.url, "/actions/runs/") {
                let id = self.run_id_for_index(index)?;
                if !runs.contains(&id) {
                    runs.push(id);
                }
            }
        }
        if runs.is_empty() {
            return Err("no failed Gitea Actions run to re-run".to_owned());
        }
        for id in &runs {
            self.send(
                "POST",
                &format!("{}/actions/runs/{id}/rerun-failed-jobs", self.repo_url()),
                None,
            )?;
        }
        Ok(format!("Re-running {} Actions run(s)", runs.len()))
    }

    fn pr_json(&self, number: u64) -> Result<(String, Value), String> {
        let url = format!("{}/pulls/{number}", self.repo_url());
        let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
        Ok((url, body))
    }

    fn pr_by_number_inner(
        &self,
        number: u64,
    ) -> Result<(crate::forge::BranchReview, String), String> {
        crate::forge::HostedReview::pr_by_number(self, number)
    }
}
