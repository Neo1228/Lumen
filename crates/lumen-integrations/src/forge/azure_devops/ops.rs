//! Azure DevOps lifecycle, review-thread, edit and build-log calls (Git and Build REST).

use serde_json::{Value, json};

#[cfg(test)]
mod tests;

use super::AzureDevOpsClient;
use crate::forge::hosted::{LOG_LINES, enc, str_at, tail_lines, unsupported};
use crate::forge::{ForgeCaps, PrEdit, PrFile, PrThreads, Reaction, ReviewThread, ThreadComment};

const HOST: &str = "Azure DevOps";

/// What Azure DevOps offers: no branch update and no build restart through these calls.
pub(super) fn caps() -> ForgeCaps {
    ForgeCaps {
        close: true,
        reopen: true,
        draft: true,
        update_branch: false,
        rerun_checks: false,
        threads: true,
        file_comment: true,
        edit: true,
        check_log: true,
    }
}

/// Thread statuses that count as resolved.
fn resolved_status(status: &str) -> bool {
    matches!(
        status.to_ascii_lowercase().as_str(),
        "fixed" | "closed" | "wontfix" | "bydesign"
    )
}

fn id_of(thread: &str) -> Result<u64, String> {
    thread
        .parse()
        .map_err(|_| format!("'{thread}' is not an Azure DevOps thread"))
}

impl AzureDevOpsClient {
    fn patch_pr(&self, number: u64, payload: &Value) -> Result<(), String> {
        self.request(
            "PATCH",
            &format!("{}/pullrequests/{number}", self.repo_api()),
            Some(payload),
        )
        .map(|_| ())?;
        Ok(())
    }

    pub(super) fn do_set_open(&self, number: u64, open: bool) -> Result<String, String> {
        let status = if open { "active" } else { "abandoned" };
        self.patch_pr(number, &json!({"status": status}))?;
        Ok(if open {
            format!("Reactivated #{number}")
        } else {
            format!("Abandoned #{number}")
        })
    }

    pub(super) fn do_set_draft(&self, number: u64, draft: bool) -> Result<String, String> {
        self.patch_pr(number, &json!({"isDraft": draft}))?;
        Ok(if draft {
            format!("#{number} is a draft")
        } else {
            format!("#{number} is ready for review")
        })
    }

    /// Changed files of the latest iteration. The API lists changes, not patches; the adapter
    /// fills the patches from the local clone when it has the commits.
    pub(super) fn do_pr_files(&self, number: u64) -> Result<Vec<PrFile>, String> {
        let iterations = self.get_json(&format!(
            "{}/pullrequests/{number}/iterations",
            self.repo_api()
        ))?;
        let last = iterations
            .get("value")
            .and_then(Value::as_array)
            .and_then(|rows| {
                rows.iter()
                    .filter_map(|r| r.get("id").and_then(Value::as_u64))
                    .max()
            })
            .ok_or("Azure DevOps listed no iteration for this pull request")?;
        let changes = self.get_json(&format!(
            "{}/pullrequests/{number}/iterations/{last}/changes?%24top=500",
            self.repo_api()
        ))?;
        Ok(changes
            .get("changeEntries")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        let path = str_at(row, "/item/path");
                        if path.is_empty() {
                            return None;
                        }
                        let kind = str_at(row, "/changeType").to_ascii_lowercase();
                        let status = if kind.contains("rename") {
                            "renamed"
                        } else if kind.contains("delete") {
                            "removed"
                        } else if kind.contains("add") {
                            "added"
                        } else {
                            "modified"
                        };
                        Some(PrFile {
                            path: path.trim_start_matches('/').to_owned(),
                            old_path: str_at(row, "/originalPath")
                                .trim_start_matches('/')
                                .to_owned(),
                            status: status.to_owned(),
                            additions: 0,
                            deletions: 0,
                            patch: String::new(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    pub(super) fn do_pr_threads(&self, number: u64) -> Result<PrThreads, String> {
        let (review, _) = crate::forge::HostedReview::pr_by_number(self, number)?;
        let body = self.get_json(&format!(
            "{}/pullrequests/{number}/threads",
            self.repo_api()
        ))?;
        let mut threads: Vec<ReviewThread> = Vec::new();
        for thread in body
            .get("value")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            let path = str_at(thread, "/threadContext/filePath");
            let Some(id) = thread.get("id").and_then(Value::as_u64) else {
                continue;
            };
            if path.is_empty() || thread.get("isDeleted").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let comments: Vec<ThreadComment> = thread
                .get("comments")
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .filter(|c| {
                            c.get("isDeleted").and_then(Value::as_bool) != Some(true)
                                && !str_at(c, "/commentType").eq_ignore_ascii_case("system")
                        })
                        .map(|c| ThreadComment {
                            id: format!(
                                "{id}:{}",
                                c.get("id").and_then(Value::as_u64).unwrap_or(0)
                            ),
                            author: str_at(c, "/author/displayName"),
                            body: str_at(c, "/content"),
                            created_at: str_at(c, "/publishedDate"),
                            url: str_at(c, "/_links/self/href"),
                            reactions: Vec::<Reaction>::new(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            if comments.is_empty() {
                continue;
            }
            let line = thread
                .pointer("/threadContext/rightFileStart/line")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0);
            let left_only = line.is_none()
                && thread
                    .pointer("/threadContext/leftFileStart/line")
                    .is_some_and(|l| !l.is_null());
            threads.push(ReviewThread {
                id: id.to_string(),
                path: path.trim_start_matches('/').to_owned(),
                line,
                resolved: resolved_status(&str_at(thread, "/status")),
                outdated: left_only,
                can_resolve: true,
                comments,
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
        let id = id_of(thread)?;
        let status = if resolved { "fixed" } else { "active" };
        self.request(
            "PATCH",
            &format!("{}/pullrequests/{number}/threads/{id}", self.repo_api()),
            Some(&json!({"status": status})),
        )
        .map(|_| ())?;
        Ok(())
    }

    pub(super) fn do_thread_reply(
        &self,
        number: u64,
        thread: &str,
        body: &str,
    ) -> Result<(), String> {
        let id = id_of(thread)?;
        let payload = json!({"content": body, "parentCommentId": 1, "commentType": 1});
        self.request(
            "POST",
            &format!(
                "{}/pullrequests/{number}/threads/{id}/comments",
                self.repo_api()
            ),
            Some(&payload),
        )
        .map(|_| ())?;
        Ok(())
    }

    pub(super) fn do_file_comment(
        &self,
        number: u64,
        path: &str,
        body: &str,
    ) -> Result<(), String> {
        let payload = json!({
            "comments": [{"parentCommentId": 0, "content": body, "commentType": 1}],
            "status": 1,
            "threadContext": {"filePath": format!("/{}", path.trim_start_matches('/'))},
        });
        self.request(
            "POST",
            &format!("{}/pullrequests/{number}/threads", self.repo_api()),
            Some(&payload),
        )
        .map(|_| ())?;
        Ok(())
    }

    pub(super) fn do_edit(&self, number: u64, edit: &PrEdit) -> Result<String, String> {
        if edit.is_empty() {
            return Ok(format!("Nothing to change on !{number}"));
        }
        if !edit.add_assignees.is_empty()
            || !edit.remove_assignees.is_empty()
            || !edit.add_reviewers.is_empty()
            || !edit.remove_reviewers.is_empty()
        {
            return Err(unsupported(
                HOST,
                "change assignees or reviewers by name (reviewers need identity ids)",
            ));
        }
        let mut patch = serde_json::Map::new();
        if let Some(title) = &edit.title {
            patch.insert("title".into(), json!(title));
        }
        if let Some(body) = &edit.body {
            patch.insert("description".into(), json!(body));
        }
        if !patch.is_empty() {
            self.patch_pr(number, &Value::Object(patch))?;
        }
        let labels = format!("{}/pullrequests/{number}/labels", self.repo_api());
        for name in &edit.add_labels {
            self.request("POST", &labels, Some(&json!({"name": name})))?;
        }
        for name in &edit.remove_labels {
            self.request("DELETE", &format!("{labels}/{}", enc(name)), None)?;
        }
        Ok(format!("Updated !{number}"))
    }

    /// Log of the last failed (else last) task of the build a status links to.
    pub(super) fn do_check_log(&self, url: &str) -> Result<String, String> {
        let build = url
            .split_once("buildId=")
            .map(|(_, tail)| {
                tail.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
            })
            .filter(|id| !id.is_empty())
            .ok_or("this check is not an Azure Pipelines build")?;
        let timeline = self.get_json(&format!(
            "{}/build/builds/{build}/timeline",
            self.project_api()
        ))?;
        let records: Vec<&Value> = timeline
            .get("records")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter(|r| r.pointer("/log/id").and_then(Value::as_u64).is_some())
                    .collect()
            })
            .unwrap_or_default();
        let record = records
            .iter()
            .rev()
            .find(|r| str_at(r, "/result").eq_ignore_ascii_case("failed"))
            .or_else(|| records.last())
            .ok_or("this build has no log yet")?;
        let log = record
            .pointer("/log/id")
            .and_then(Value::as_u64)
            .ok_or("this build has no log yet")?;
        let reply = self.request(
            "GET",
            &format!("{}/build/builds/{build}/logs/{log}", self.project_api()),
            None,
        )?;
        Ok(tail_lines(&reply.body, LOG_LINES))
    }
}
