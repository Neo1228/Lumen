//! Gitea and Forgejo REST (`/api/v1`): auth status, branch to pull request lookup, combined commit
//! status and pull request creation. The token travels only to the configured host.

use serde_json::{Value, json};

mod ops;

use super::hosted::{
    AuthStatus, BranchReview, ChecksSummary, HostedReview, IssueDetail, NewReview, ReviewVerdict,
    enc, ensure_ok, str_at, unsupported,
};
use super::{
    CheckItem, CommentItem, CreatedItem, ForgeCaps, ForgeKind, IssueItem, MergeMethod, PrEdit,
    PrFile, PrStatus, PrThreads,
};
use crate::accounts::{Credential, Provider};
use crate::rest::Call;

/// Pages scanned when looking for a branch (50 pull requests each).
const MAX_SCAN_PAGES: usize = 3;
const PAGE: usize = 50;

/// Normalise a configured URL to the `/api/v1` base (`https://git.test`, `https://git.test/api/v1/`).
#[must_use]
pub fn normalize_base(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    match trimmed.strip_suffix("/api/v1") {
        Some(root) => format!("{root}/api/v1"),
        None => format!("{trimmed}/api/v1"),
    }
}

/// Client for one Gitea repository.
#[derive(Debug)]
pub struct GiteaClient {
    base: String,
    owner: String,
    repo: String,
    token: Option<String>,
}

impl GiteaClient {
    /// Client for `owner/repo` at `base_url` using `credential`.
    #[must_use]
    pub fn new(base_url: &str, owner: &str, repo: &str, credential: Option<&Credential>) -> Self {
        Self {
            base: normalize_base(base_url),
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            token: credential.map(|c| c.secret.clone()),
        }
    }

    /// Client for a remote whose host matches a configured account (or `LUMEN_GITEA_URL` and
    /// `LUMEN_GITEA_TOKEN`). `None` when the host is not a configured Gitea.
    #[must_use]
    pub(crate) fn for_remote(owner: &str, repo: &str, host: &str) -> Option<Self> {
        if let Some(cred) = crate::accounts::credential(Provider::Gitea, host)
            && !cred.account.base_url.is_empty()
            && cred.account.host() == host.to_ascii_lowercase()
        {
            return Some(Self::new(&cred.account.base_url, owner, repo, Some(&cred)));
        }
        let url = lumen_common::proc::login_env::var("LUMEN_GITEA_URL").ok()?;
        if crate::accounts::host_of(&url) != host.to_ascii_lowercase() {
            return None;
        }
        let token = lumen_common::proc::login_env::var("LUMEN_GITEA_TOKEN")
            .ok()
            .filter(|t| !t.trim().is_empty());
        let cred = token.map(|secret| Credential {
            account: crate::accounts::Account {
                id: "env".into(),
                provider: Provider::Gitea.id().into(),
                base_url: url.clone(),
                ..crate::accounts::Account::default()
            },
            secret,
        });
        Some(Self::new(&url, owner, repo, cred.as_ref()))
    }

    fn repo_url(&self) -> String {
        format!(
            "{}/repos/{}/{}",
            self.base,
            enc(&self.owner),
            enc(&self.repo)
        )
    }

    fn call(&self, method: &'static str, url: &str) -> Result<Call, String> {
        let token = self.token.as_deref().ok_or("Gitea is not connected")?;
        Ok(Call::new(method, url).header("Authorization", format!("token {token}")))
    }

    fn get(&self, url: &str) -> Result<crate::rest::Reply, String> {
        ensure_ok(
            "Gitea",
            self.call("GET", url)?.send().map_err(|e| e.to_string())?,
        )
    }
}

fn parse_review(value: &Value, wanted_owner: &str) -> Option<BranchReview> {
    let number = value.get("number").and_then(Value::as_u64)?;
    let merged = value
        .get("merged")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let state = if merged {
        "MERGED"
    } else if str_at(value, "/state") == "open" {
        "OPEN"
    } else {
        "CLOSED"
    };
    let mergeable = match value.get("mergeable").and_then(Value::as_bool) {
        Some(true) => "MERGEABLE",
        Some(false) => "CONFLICTING",
        None => "UNKNOWN",
    };
    // A branch name is only this repository's when the head repository belongs to its owner.
    let head_owner = str_at(value, "/head/repo/owner/login");
    let head_ref = if head_owner.is_empty() || head_owner.eq_ignore_ascii_case(wanted_owner) {
        str_at(value, "/head/ref")
    } else {
        format!("{head_owner}:{}", str_at(value, "/head/ref"))
    };
    let title = str_at(value, "/title");
    let draft = value.get("draft").and_then(Value::as_bool).unwrap_or(false)
        || title.to_ascii_lowercase().starts_with("wip:");
    Some(BranchReview {
        pr: PrStatus {
            number,
            title,
            state: state.to_owned(),
            url: str_at(value, "/html_url"),
            head_ref,
            base_ref: str_at(value, "/base/ref"),
            mergeable: mergeable.to_owned(),
            checks: String::new(),
        },
        draft,
        author: str_at(value, "/user/login"),
        head_sha: str_at(value, "/head/sha"),
    })
}

fn parse_status(value: &Value) -> CheckItem {
    let (status, conclusion) = match str_at(value, "/status").as_str() {
        "success" => ("completed", "success"),
        "failure" => ("completed", "failure"),
        "error" => ("completed", "error"),
        "warning" => ("completed", "neutral"),
        _ => ("in_progress", "pending"),
    };
    CheckItem {
        name: str_at(value, "/context"),
        status: status.to_owned(),
        conclusion: conclusion.to_owned(),
        url: str_at(value, "/target_url"),
    }
}

fn parse_comment(value: &Value) -> Option<CommentItem> {
    let body = str_at(value, "/body");
    let author = str_at(value, "/user/login");
    Some(CommentItem {
        author,
        body,
        created_at: str_at(value, "/created_at"),
        url: {
            let url = str_at(value, "/html_url");
            if url.is_empty() {
                str_at(value, "/url")
            } else {
                url
            }
        },
        reactions: Vec::new(),
    })
}

fn names(value: &Value, pointer: &str) -> Vec<String> {
    value
        .pointer(pointer)
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    entry.as_str().map(str::to_owned).or_else(|| {
                        entry
                            .get("login")
                            .or_else(|| entry.get("name"))
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                })
                .filter(|name| !name.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn parse_issue(value: &Value) -> Option<IssueItem> {
    if value.get("pull_request").is_some_and(|pr| !pr.is_null()) {
        return None;
    }
    let number = value.get("number").and_then(Value::as_u64)?;
    let author = str_at(value, "/user/login");
    let mut assignees = names(value, "/assignees");
    if assignees.is_empty() {
        let assignee = str_at(value, "/assignee/login");
        if !assignee.is_empty() {
            assignees.push(assignee);
        }
    }
    let assignee = assignees.join(", ");
    Some(IssueItem {
        id: format!("#{number}"),
        title: str_at(value, "/title"),
        state: if str_at(value, "/state") == "closed" {
            "CLOSED".to_owned()
        } else {
            "OPEN".to_owned()
        },
        url: str_at(value, "/html_url"),
        labels: names(value, "/labels"),
        assignee,
        source: "gitea".to_owned(),
        author,
        assignees,
        updated_at: str_at(value, "/updated_at"),
    })
}

impl HostedReview for GiteaClient {
    fn kind(&self) -> ForgeKind {
        ForgeKind::Gitea
    }

    fn configured(&self) -> bool {
        self.token.is_some()
    }

    fn auth_status(&self) -> Result<AuthStatus, String> {
        let reply = self
            .call("GET", &format!("{}/user", self.base))?
            .send()
            .map_err(|e| e.to_string())?;
        if reply.status == 401 {
            return Ok(AuthStatus::default());
        }
        let reply = ensure_ok("Gitea", reply)?;
        let body = reply.json().map_err(|e| e.to_string())?;
        // Gitea reports no scope header; the token's scopes are only visible to its owner in the UI.
        Ok(AuthStatus {
            connected: true,
            user: str_at(&body, "/login"),
            scopes: Vec::new(),
            rate_limit: reply.rate_limit(),
            api_version: String::new(),
        })
    }

    fn list(&self, state: &str, limit: usize) -> Result<Vec<BranchReview>, String> {
        let word = match state {
            "closed" | "merged" => "closed",
            "all" => "all",
            _ => "open",
        };
        let url = format!(
            "{}/pulls?state={word}&limit={limit}&page=1",
            self.repo_url()
        );
        let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
        let mut out: Vec<BranchReview> = body
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| parse_review(v, &self.owner))
                    .collect()
            })
            .unwrap_or_default();
        if state == "merged" {
            out.retain(|r| r.pr.state == "MERGED");
        } else if state == "closed" {
            out.retain(|r| r.pr.state == "CLOSED");
        }
        Ok(out)
    }

    fn pr_for_branch(&self, branch: &str) -> Result<Option<BranchReview>, String> {
        for page in 1..=MAX_SCAN_PAGES {
            let url = format!(
                "{}/pulls?state=open&limit={PAGE}&page={page}",
                self.repo_url()
            );
            let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
            let items = body.as_array().cloned().unwrap_or_default();
            if let Some(found) = items
                .iter()
                .filter_map(|v| parse_review(v, &self.owner))
                .find(|r| r.pr.head_ref == branch)
            {
                return Ok(Some(found));
            }
            if items.len() < PAGE {
                break;
            }
        }
        Ok(None)
    }

    fn pr_by_number(&self, number: u64) -> Result<(BranchReview, String), String> {
        let body = self
            .get(&format!("{}/pulls/{number}", self.repo_url()))?
            .json()
            .map_err(|e| e.to_string())?;
        let review =
            parse_review(&body, &self.owner).ok_or("Gitea returned an unreadable pull request")?;
        Ok((review, str_at(&body, "/body")))
    }

    fn checks(&self, number: u64) -> Result<ChecksSummary, String> {
        let (review, _) = self.pr_by_number(number)?;
        if review.head_sha.is_empty() {
            return Ok(ChecksSummary::default());
        }
        let url = format!(
            "{}/commits/{}/status",
            self.repo_url(),
            enc(&review.head_sha)
        );
        let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
        let items: Vec<CheckItem> = body
            .get("statuses")
            .and_then(Value::as_array)
            .map(|v| v.iter().map(parse_status).collect())
            .unwrap_or_default();
        // The host pages this list; statuses it left out must not read as passed.
        let incomplete = body
            .get("total_count")
            .and_then(Value::as_u64)
            .is_some_and(|total| total > items.len() as u64);
        Ok(ChecksSummary { items, incomplete })
    }

    fn create(&self, new: &NewReview) -> Result<CreatedItem, String> {
        let base = match new.base.as_deref().filter(|b| !b.is_empty()) {
            Some(base) => base.to_owned(),
            None => {
                let repo = self
                    .get(&self.repo_url())?
                    .json()
                    .map_err(|e| e.to_string())?;
                let branch = str_at(&repo, "/default_branch");
                if branch.is_empty() {
                    return Err("Gitea did not report a default branch; pass a base branch".into());
                }
                branch
            }
        };
        let title = if new.draft && !new.title.to_ascii_lowercase().starts_with("wip:") {
            format!("WIP: {}", new.title)
        } else {
            new.title.clone()
        };
        let mut payload = json!({"title": title, "body": new.body, "head": new.head, "base": base});
        if !new.reviewers.is_empty() {
            payload["reviewers"] = json!(new.reviewers);
        }
        let reply = ensure_ok(
            "Gitea",
            self.call("POST", &format!("{}/pulls", self.repo_url()))?
                .json(&payload)
                .send()
                .map_err(|e| e.to_string())?,
        )?;
        let created = reply.json().map_err(|e| e.to_string())?;
        let review = parse_review(&created, &self.owner)
            .ok_or("Gitea returned an unreadable pull request")?;
        Ok(CreatedItem {
            id: format!("#{}", review.pr.number),
            title: review.pr.title,
            url: review.pr.url,
        })
    }

    fn pr_comments(&self, number: u64) -> Result<Vec<CommentItem>, String> {
        let body = self
            .get(&format!(
                "{}/issues/{number}/comments?limit=50",
                self.repo_url()
            ))?
            .json()
            .map_err(|e| e.to_string())?;
        Ok(body
            .as_array()
            .map(|items| items.iter().filter_map(parse_comment).collect())
            .unwrap_or_default())
    }

    fn comment(&self, number: u64, body: &str) -> Result<(), String> {
        let payload = json!({"body": body});
        ensure_ok(
            "Gitea",
            self.call(
                "POST",
                &format!("{}/issues/{number}/comments", self.repo_url()),
            )?
            .json(&payload)
            .send()
            .map_err(|e| e.to_string())?,
        )
        .map(|_| ())
    }

    fn merge(&self, number: u64, method: MergeMethod) -> Result<String, String> {
        let do_word = match method {
            MergeMethod::Merge => "merge",
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "rebase",
        };
        let payload = json!({"Do": do_word});
        ensure_ok(
            "Gitea",
            self.call("POST", &format!("{}/pulls/{number}/merge", self.repo_url()))?
                .json(&payload)
                .send()
                .map_err(|e| e.to_string())?,
        )?;
        Ok(format!("Merged #{number} ({do_word})"))
    }

    fn review(&self, number: u64, verdict: ReviewVerdict, body: &str) -> Result<(), String> {
        let event = match verdict {
            ReviewVerdict::Approve => "APPROVED",
            ReviewVerdict::RequestChanges => "REQUEST_CHANGES",
            ReviewVerdict::Comment => "COMMENT",
        };
        let payload = json!({"event": event, "body": body});
        ensure_ok(
            "Gitea",
            self.call(
                "POST",
                &format!("{}/pulls/{number}/reviews", self.repo_url()),
            )?
            .json(&payload)
            .send()
            .map_err(|e| e.to_string())?,
        )
        .map(|_| ())
    }

    fn issues(
        &self,
        state: &str,
        limit: usize,
        query: Option<&str>,
    ) -> Result<Vec<IssueItem>, String> {
        let word = match state {
            "closed" => "closed",
            "all" => "all",
            _ => "open",
        };
        let mut url = format!(
            "{}/issues?state={word}&type=issues&limit={limit}&page=1",
            self.repo_url()
        );
        if let Some(query) = query.map(str::trim).filter(|q| !q.is_empty()) {
            url.push_str(&format!("&q={}", enc(query)));
        }
        let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
        Ok(body
            .as_array()
            .map(|items| items.iter().filter_map(parse_issue).collect())
            .unwrap_or_default())
    }

    fn issue(&self, number: u64) -> Result<IssueDetail, String> {
        let base = format!("{}/issues/{number}", self.repo_url());
        let value = self.get(&base)?.json().map_err(|e| e.to_string())?;
        let item = parse_issue(&value).ok_or("Gitea returned an unreadable issue")?;
        let comments = self
            .get(&format!("{base}/comments?limit=50"))?
            .json()
            .map_err(|e| e.to_string())?;
        let comments = comments
            .as_array()
            .map(|items| items.iter().filter_map(parse_comment).collect())
            .unwrap_or_default();
        Ok(IssueDetail {
            item,
            body: str_at(&value, "/body"),
            comments,
        })
    }

    fn issue_comment(&self, number: u64, body: &str) -> Result<(), String> {
        self.comment(number, body)
    }

    fn capabilities(&self) -> ForgeCaps {
        ops::caps()
    }

    fn set_open(&self, number: u64, open: bool) -> Result<String, String> {
        self.do_set_open(number, open)
    }

    fn set_draft(&self, number: u64, draft: bool) -> Result<String, String> {
        self.do_set_draft(number, draft)
    }

    fn update_branch(&self, number: u64) -> Result<String, String> {
        self.do_update_branch(number)
    }

    fn rerun_checks(&self, number: u64) -> Result<String, String> {
        self.do_rerun_checks(number)
    }

    fn pr_files(&self, number: u64) -> Result<Vec<PrFile>, String> {
        self.do_pr_files(number)
    }

    fn pr_threads(&self, number: u64) -> Result<PrThreads, String> {
        self.do_pr_threads(number)
    }

    fn resolve_thread(&self, number: u64, thread: &str, resolved: bool) -> Result<(), String> {
        self.do_resolve_thread(number, thread, resolved)
    }

    fn thread_reply(&self, number: u64, thread: &str, body: &str) -> Result<(), String> {
        self.do_thread_reply(number, thread, body)
    }

    fn file_comment(
        &self,
        _number: u64,
        _head_oid: &str,
        _path: &str,
        _body: &str,
    ) -> Result<(), String> {
        Err(unsupported("Gitea", "comment on a whole file"))
    }

    fn edit(&self, number: u64, edit: &PrEdit) -> Result<String, String> {
        self.do_edit(number, edit)
    }

    fn check_log(&self, url: &str) -> Result<String, String> {
        self.do_check_log(url)
    }

    fn issue_create(
        &self,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<CreatedItem, String> {
        let mut label_ids: Vec<u64> = Vec::new();
        if !labels.is_empty() {
            let known = self
                .get(&format!("{}/labels?limit=50", self.repo_url()))?
                .json()
                .map_err(|e| e.to_string())?;
            if let Some(entries) = known.as_array() {
                for wanted in labels {
                    if let Some(id) = entries
                        .iter()
                        .find(|entry| str_at(entry, "/name").eq_ignore_ascii_case(wanted))
                        .and_then(|entry| entry.get("id").and_then(Value::as_u64))
                    {
                        label_ids.push(id);
                    }
                }
            }
        }
        let payload = json!({"title": title, "body": body, "labels": label_ids});
        let reply = ensure_ok(
            "Gitea",
            self.call("POST", &format!("{}/issues", self.repo_url()))?
                .json(&payload)
                .send()
                .map_err(|e| e.to_string())?,
        )?;
        let created = reply.json().map_err(|e| e.to_string())?;
        let item = parse_issue(&created).ok_or("Gitea returned an unreadable issue")?;
        Ok(CreatedItem {
            id: item.id,
            title: item.title,
            url: item.url,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::Account;
    use crate::testserver::{Fake, Resp, Route};

    fn client(fake: &Fake) -> GiteaClient {
        let cred = Credential {
            account: Account::default(),
            secret: "gt-token".into(),
        };
        GiteaClient::new(&fake.base, "acme", "app", Some(&cred))
    }

    #[test]
    fn auth_uses_the_token_scheme_and_reads_the_login() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/api/v1/user",
            vec![Resp::json(200, r#"{"login":"ada"}"#)],
        )]);
        let status = client(&fake).auth_status().unwrap();
        assert_eq!((status.connected, status.user.as_str()), (true, "ada"));
        assert_eq!(
            fake.seen()[0].header("authorization"),
            Some("token gt-token")
        );
    }

    #[test]
    fn statuses_left_on_a_later_page_do_not_read_as_passed() {
        let fake = Fake::start(vec![
            Route::new(
                "GET",
                "/api/v1/repos/acme/app/pulls/3",
                vec![Resp::json(200, r#"{"number":3,"head":{"sha":"abc"}}"#)],
            ),
            Route::new(
                "GET",
                "/api/v1/repos/acme/app/commits/abc/status",
                vec![Resp::json(
                    200,
                    r#"{"total_count":2,"statuses":[{"context":"ci","status":"success"}]}"#,
                )],
            ),
        ]);
        let checks = client(&fake).checks(3).unwrap();
        assert!(checks.incomplete);
        assert_eq!(checks.text(), "1 passed, 1 pending");
    }
}
