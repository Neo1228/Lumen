//! Bitbucket Cloud lifecycle, review-thread, edit and pipeline-log calls (REST 2.0).

use serde_json::{Value, json};

#[cfg(test)]
mod tests;

use super::BitbucketClient;
use crate::forge::hosted::{LOG_LINES, enc, same_origin, str_at, tail_lines, unsupported};
use crate::forge::review::parse_diff_sections;
use crate::forge::{ForgeCaps, PrEdit, PrFile, PrThreads, Reaction, ReviewThread, ThreadComment};

const HOST: &str = "Bitbucket";
/// Pages (100 rows each) read for comments and pipelines.
const MAX_PAGES: usize = 4;

/// What Bitbucket Cloud's API offers: no reopen, branch update or pipeline restart.
pub(super) fn caps() -> ForgeCaps {
    ForgeCaps {
        close: true,
        reopen: false,
        draft: true,
        update_branch: false,
        rerun_checks: false,
        threads: true,
        file_comment: true,
        edit: true,
        check_log: true,
    }
}

fn who(value: &Value) -> String {
    [
        str_at(value, "/user/display_name"),
        str_at(value, "/user/nickname"),
    ]
    .into_iter()
    .find(|n| !n.is_empty())
    .unwrap_or_default()
}

fn thread_comment(value: &Value, id: u64) -> ThreadComment {
    let url = str_at(value, "/links/html/href");
    ThreadComment {
        id: id.to_string(),
        author: who(value),
        body: str_at(value, "/content/raw"),
        created_at: str_at(value, "/created_on"),
        url,
        reactions: Vec::<Reaction>::new(),
    }
}

/// The pipeline reference in a status link: a build number or `{uuid}`.
fn pipeline_ref(url: &str) -> Option<String> {
    let tail = url.split_once("results/")?.1;
    let tail = tail.split(['?', '#', '/']).next().unwrap_or_default();
    let tail = tail.replace("%7B", "{").replace("%7D", "}");
    (!tail.is_empty()).then_some(tail)
}

impl BitbucketClient {
    /// Every row of a paged collection (`values` plus a same-origin `next` link).
    fn all_values(&self, first: &str) -> Result<Vec<Value>, String> {
        let mut url = first.to_owned();
        let mut out = Vec::new();
        for _ in 0..MAX_PAGES {
            let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
            if let Some(rows) = body.get("values").and_then(Value::as_array) {
                out.extend(rows.iter().cloned());
            }
            match body.get("next").and_then(Value::as_str) {
                Some(next) if same_origin(&self.base, next) => url = next.to_owned(),
                _ => break,
            }
        }
        Ok(out)
    }

    pub(super) fn do_set_open(&self, number: u64, open: bool) -> Result<String, String> {
        if open {
            return Err(unsupported(
                HOST,
                "reopen a declined pull request (open a new one from the branch)",
            ));
        }
        self.send(
            "POST",
            &format!("{}/pullrequests/{number}/decline", self.repo_url()),
            Some(&json!({})),
        )?;
        Ok(format!("Declined #{number}"))
    }

    pub(super) fn do_set_draft(&self, number: u64, draft: bool) -> Result<String, String> {
        let (review, _) = crate::forge::HostedReview::pr_by_number(self, number)?;
        self.send(
            "PUT",
            &format!("{}/pullrequests/{number}", self.repo_url()),
            Some(&json!({"title": review.pr.title, "draft": draft})),
        )?;
        Ok(if draft {
            format!("#{number} is a draft")
        } else {
            format!("#{number} is ready for review")
        })
    }

    pub(super) fn do_pr_files(&self, number: u64) -> Result<Vec<PrFile>, String> {
        let stat = self.all_values(&format!(
            "{}/pullrequests/{number}/diffstat?pagelen=100",
            self.repo_url()
        ))?;
        let count = |row: &Value, key: &str| {
            row.get(key)
                .and_then(Value::as_u64)
                .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
        };
        let mut files: Vec<PrFile> = stat
            .iter()
            .map(|row| {
                let new_path = str_at(row, "/new/path");
                let old_path = str_at(row, "/old/path");
                let path = if new_path.is_empty() {
                    old_path.clone()
                } else {
                    new_path
                };
                PrFile {
                    old_path: if old_path == path {
                        String::new()
                    } else {
                        old_path
                    },
                    path,
                    status: match str_at(row, "/status").as_str() {
                        "" => "modified".to_owned(),
                        other => other.to_owned(),
                    },
                    additions: count(row, "lines_added"),
                    deletions: count(row, "lines_removed"),
                    patch: String::new(),
                }
            })
            .collect();
        // Patches are a nicety: a failed diff read still lists the files.
        if let Ok(reply) = self.get(&format!("{}/pullrequests/{number}/diff", self.repo_url())) {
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
        let (review, _) = crate::forge::HostedReview::pr_by_number(self, number)?;
        let rows = self.all_values(&format!(
            "{}/pullrequests/{number}/comments?pagelen=100",
            self.repo_url()
        ))?;
        let live = |row: &&Value| {
            !row.get("deleted").and_then(Value::as_bool).unwrap_or(false)
                && row.get("id").and_then(Value::as_u64).is_some()
        };
        let mut threads: Vec<(u64, ReviewThread)> = Vec::new();
        for row in rows.iter().filter(live) {
            let Some(id) = row.get("id").and_then(Value::as_u64) else {
                continue;
            };
            if row.pointer("/parent/id").is_some() || row.get("inline").is_none_or(Value::is_null) {
                continue;
            }
            let line = row
                .pointer("/inline/to")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0);
            threads.push((
                id,
                ReviewThread {
                    id: id.to_string(),
                    path: str_at(row, "/inline/path"),
                    line,
                    resolved: row.get("resolution").is_some_and(|r| !r.is_null()),
                    outdated: row
                        .pointer("/inline/outdated")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    can_resolve: true,
                    comments: vec![thread_comment(row, id)],
                },
            ));
        }
        for row in rows.iter().filter(live) {
            let (Some(id), Some(parent)) = (
                row.get("id").and_then(Value::as_u64),
                row.pointer("/parent/id").and_then(Value::as_u64),
            ) else {
                continue;
            };
            // A reply may sit under another reply: walk up to the thread's root comment.
            let mut root = parent;
            for _ in 0..16 {
                let up = rows
                    .iter()
                    .find(|r| r.get("id").and_then(Value::as_u64) == Some(root))
                    .and_then(|r| r.pointer("/parent/id").and_then(Value::as_u64));
                match up {
                    Some(next) => root = next,
                    None => break,
                }
            }
            if let Some((_, thread)) = threads.iter_mut().find(|(rid, _)| *rid == root) {
                thread.comments.push(thread_comment(row, id));
            }
        }
        Ok(PrThreads {
            threads: threads.into_iter().map(|(_, t)| t).collect(),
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
        let id: u64 = thread
            .parse()
            .map_err(|_| format!("'{thread}' is not a Bitbucket comment"))?;
        let url = format!(
            "{}/pullrequests/{number}/comments/{id}/resolve",
            self.repo_url()
        );
        self.send(if resolved { "POST" } else { "DELETE" }, &url, None)
            .map(|_| ())
    }

    pub(super) fn do_thread_reply(
        &self,
        number: u64,
        thread: &str,
        body: &str,
    ) -> Result<(), String> {
        let id: u64 = thread
            .parse()
            .map_err(|_| format!("'{thread}' is not a Bitbucket comment"))?;
        let payload = json!({"content": {"raw": body}, "parent": {"id": id}});
        self.send(
            "POST",
            &format!("{}/pullrequests/{number}/comments", self.repo_url()),
            Some(&payload),
        )
        .map(|_| ())
    }

    pub(super) fn do_file_comment(
        &self,
        number: u64,
        path: &str,
        body: &str,
    ) -> Result<(), String> {
        let payload = json!({"content": {"raw": body}, "inline": {"path": path}});
        self.send(
            "POST",
            &format!("{}/pullrequests/{number}/comments", self.repo_url()),
            Some(&payload),
        )
        .map(|_| ())
    }

    pub(super) fn do_edit(&self, number: u64, edit: &PrEdit) -> Result<String, String> {
        if edit.is_empty() {
            return Ok(format!("Nothing to change on #{number}"));
        }
        if !edit.add_labels.is_empty()
            || !edit.remove_labels.is_empty()
            || !edit.add_assignees.is_empty()
            || !edit.remove_assignees.is_empty()
            || !edit.add_reviewers.is_empty()
            || !edit.remove_reviewers.is_empty()
        {
            return Err(unsupported(
                HOST,
                "change labels, assignees or reviewers by name (only the title and description)",
            ));
        }
        let (review, description) = crate::forge::HostedReview::pr_by_number(self, number)?;
        let payload = json!({
            "title": edit.title.clone().unwrap_or(review.pr.title),
            "description": edit.body.clone().unwrap_or(description),
        });
        self.send(
            "PUT",
            &format!("{}/pullrequests/{number}", self.repo_url()),
            Some(&payload),
        )?;
        Ok(format!("Updated #{number}"))
    }

    /// Log of the failed (else last) step of the pipeline a commit status links to.
    pub(super) fn do_check_log(&self, url: &str) -> Result<String, String> {
        let reference = pipeline_ref(url).ok_or("this check is not a Bitbucket pipeline")?;
        let pipeline = if reference.starts_with('{') {
            reference
        } else {
            let number: u64 = reference
                .parse()
                .map_err(|_| "this check is not a Bitbucket pipeline".to_owned())?;
            let list = self.get(&format!(
                "{}/pipelines/?sort=-created_on&pagelen=100",
                self.repo_url()
            ))?;
            let body = list.json().map_err(|e| e.to_string())?;
            body.get("values")
                .and_then(Value::as_array)
                .and_then(|rows| {
                    rows.iter()
                        .find(|r| r.get("build_number").and_then(Value::as_u64) == Some(number))
                })
                .map(|row| str_at(row, "/uuid"))
                .filter(|uuid| !uuid.is_empty())
                .ok_or_else(|| {
                    format!("Bitbucket has no pipeline #{number} among the recent ones")
                })?
        };
        let steps = self.all_values(&format!(
            "{}/pipelines/{}/steps/?pagelen=100",
            self.repo_url(),
            enc(&pipeline)
        ))?;
        let step = steps
            .iter()
            .rev()
            .find(|s| str_at(s, "/state/result/name") == "FAILED")
            .or_else(|| steps.last())
            .map(|s| str_at(s, "/uuid"))
            .filter(|uuid| !uuid.is_empty())
            .ok_or("this pipeline has no step yet")?;
        let reply = self.get(&format!(
            "{}/pipelines/{}/steps/{}/log",
            self.repo_url(),
            enc(&pipeline),
            enc(&step)
        ))?;
        Ok(tail_lines(&reply.body, LOG_LINES))
    }
}
