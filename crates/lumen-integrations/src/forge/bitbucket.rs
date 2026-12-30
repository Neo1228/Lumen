//! Bitbucket Cloud REST 2.0: auth status, branch to pull request lookup, commit statuses and pull
//! request creation. Auth is a Bearer access token, or HTTP Basic with an email/username plus an API
//! token or app password.

use serde_json::{Value, json};

mod ops;

use super::hosted::{
    AuthStatus, BranchReview, ChecksSummary, HostedReview, IssueDetail, NewReview, ReviewVerdict,
    basic_header, enc, ensure_ok, same_origin, str_at,
};
use super::{
    CheckItem, CommentItem, CreatedItem, ForgeCaps, ForgeKind, IssueItem, MergeMethod, PrEdit,
    PrFile, PrStatus, PrThreads,
};
use crate::accounts::{Credential, Provider};
use crate::rest::Call;

/// Production API base.
const DEFAULT_BASE: &str = "https://api.bitbucket.org/2.0";
/// Most status pages read for one commit.
const MAX_STATUS_PAGES: usize = 4;

/// Client for one Bitbucket repository.
#[derive(Debug)]
pub struct BitbucketClient {
    base: String,
    workspace: String,
    repo: String,
    auth: Option<String>,
}

impl BitbucketClient {
    /// Client for `workspace/repo` at `base` (empty: production) using `credential`.
    #[must_use]
    pub fn new(base: &str, workspace: &str, repo: &str, credential: Option<&Credential>) -> Self {
        let base = if base.trim().is_empty() {
            DEFAULT_BASE.to_owned()
        } else {
            base.trim().trim_end_matches('/').to_owned()
        };
        let auth = credential.map(|c| {
            if c.account.user.is_empty() {
                format!("Bearer {}", c.secret)
            } else {
                basic_header(&c.account.user, &c.secret)
            }
        });
        Self {
            base,
            workspace: workspace.to_owned(),
            repo: repo.to_owned(),
            auth,
        }
    }

    /// Client for a remote, using the installed credential source then the environment.
    #[must_use]
    pub(crate) fn for_remote(owner: &str, repo: &str, host: &str) -> Self {
        let cred = crate::accounts::credential(Provider::Bitbucket, host).or_else(env_credential);
        let base = cred
            .as_ref()
            .map(|c| c.account.base_url.clone())
            .filter(|b| !b.is_empty())
            .or_else(|| lumen_common::proc::login_env::var("LUMEN_BITBUCKET_API_BASE_URL").ok())
            .unwrap_or_default();
        Self::new(&base, owner, repo, cred.as_ref())
    }

    fn repo_url(&self) -> String {
        format!(
            "{}/repositories/{}/{}",
            self.base,
            enc(&self.workspace),
            enc(&self.repo)
        )
    }

    fn get(&self, url: &str) -> Result<crate::rest::Reply, String> {
        let auth = self.auth.as_deref().ok_or("Bitbucket is not connected")?;
        ensure_ok(
            "Bitbucket",
            Call::new("GET", url)
                .header("Authorization", auth)
                .send()
                .map_err(|e| e.to_string())?,
        )
    }

    fn send(
        &self,
        method: &'static str,
        url: &str,
        body: Option<&Value>,
    ) -> Result<crate::rest::Reply, String> {
        let auth = self.auth.as_deref().ok_or("Bitbucket is not connected")?;
        let mut call = Call::new(method, url).header("Authorization", auth);
        if let Some(body) = body {
            call = call.json(body);
        }
        ensure_ok("Bitbucket", call.send().map_err(|e| e.to_string())?)
    }

    fn send_json(&self, method: &'static str, url: &str, body: &Value) -> Result<Value, String> {
        self.send(method, url, Some(body))?
            .json()
            .map_err(|e| e.to_string())
    }
}

fn env_credential() -> Option<Credential> {
    let get = |key: &str| {
        lumen_common::proc::login_env::var(key)
            .ok()
            .filter(|v| !v.trim().is_empty())
    };
    let mut account = crate::accounts::Account {
        id: "env".into(),
        provider: Provider::Bitbucket.id().into(),
        label: "Environment".into(),
        ..crate::accounts::Account::default()
    };
    if let Some(token) = get("BITBUCKET_ACCESS_TOKEN") {
        return Some(Credential {
            account,
            secret: token,
        });
    }
    account.user = get("BITBUCKET_EMAIL")?;
    Some(Credential {
        account,
        secret: get("BITBUCKET_API_TOKEN")?,
    })
}

fn state_word(raw: &str) -> &'static str {
    match raw {
        "OPEN" => "OPEN",
        "MERGED" => "MERGED",
        _ => "CLOSED",
    }
}

fn parse_review(value: &Value) -> Option<BranchReview> {
    let number = value.get("id").and_then(Value::as_u64)?;
    Some(BranchReview {
        pr: PrStatus {
            number,
            title: str_at(value, "/title"),
            state: state_word(&str_at(value, "/state")).to_owned(),
            url: str_at(value, "/links/html/href"),
            head_ref: str_at(value, "/source/branch/name"),
            base_ref: str_at(value, "/destination/branch/name"),
            mergeable: String::new(),
            checks: String::new(),
        },
        draft: value.get("draft").and_then(Value::as_bool).unwrap_or(false),
        author: str_at(value, "/author/display_name"),
        head_sha: str_at(value, "/source/commit/hash"),
    })
}

fn parse_status(value: &Value) -> CheckItem {
    let (status, conclusion) = match str_at(value, "/state").as_str() {
        "SUCCESSFUL" => ("completed", "success"),
        "FAILED" => ("completed", "failure"),
        "STOPPED" => ("completed", "cancelled"),
        _ => ("in_progress", "pending"),
    };
    let name = [str_at(value, "/name"), str_at(value, "/key")]
        .into_iter()
        .find(|n| !n.is_empty())
        .unwrap_or_default();
    CheckItem {
        name,
        status: status.to_owned(),
        conclusion: conclusion.to_owned(),
        url: str_at(value, "/url"),
    }
}

fn parse_comment(value: &Value) -> Option<CommentItem> {
    if value
        .get("deleted")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return None;
    }
    Some(CommentItem {
        author: [
            str_at(value, "/user/display_name"),
            str_at(value, "/user/nickname"),
        ]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or_default(),
        body: str_at(value, "/content/raw"),
        created_at: str_at(value, "/created_on"),
        url: {
            let url = str_at(value, "/links/html/href");
            if url.is_empty() {
                str_at(value, "/links/self/href")
            } else {
                url
            }
        },
        reactions: Vec::new(),
    })
}

fn parse_issue(value: &Value) -> Option<IssueItem> {
    let id = value.get("id").and_then(Value::as_u64)?;
    let raw_state = str_at(value, "/state");
    let state = match raw_state.as_str() {
        "new" | "open" | "on hold" => "OPEN",
        _ => "CLOSED",
    };
    let author = [
        str_at(value, "/reporter/display_name"),
        str_at(value, "/reporter/nickname"),
    ]
    .into_iter()
    .find(|name| !name.is_empty())
    .unwrap_or_default();
    let assignee = [
        str_at(value, "/assignee/display_name"),
        str_at(value, "/assignee/nickname"),
    ]
    .into_iter()
    .find(|name| !name.is_empty())
    .unwrap_or_default();
    Some(IssueItem {
        id: format!("#{id}"),
        title: str_at(value, "/title"),
        state: state.to_owned(),
        url: str_at(value, "/links/html/href"),
        labels: Vec::new(),
        assignee: assignee.clone(),
        source: "bitbucket".to_owned(),
        author,
        assignees: if assignee.is_empty() {
            Vec::new()
        } else {
            vec![assignee]
        },
        updated_at: str_at(value, "/updated_on"),
    })
}

impl HostedReview for BitbucketClient {
    fn kind(&self) -> ForgeKind {
        ForgeKind::Bitbucket
    }

    fn configured(&self) -> bool {
        self.auth.is_some()
    }

    fn auth_status(&self) -> Result<AuthStatus, String> {
        let auth = self.auth.as_deref().ok_or("Bitbucket is not connected")?;
        let reply = Call::new("GET", format!("{}/user", self.base))
            .header("Authorization", auth)
            .send()
            .map_err(|e| e.to_string())?;
        if reply.status == 401 {
            return Ok(AuthStatus::default());
        }
        let reply = ensure_ok("Bitbucket", reply)?;
        let body = reply.json().map_err(|e| e.to_string())?;
        let user = [str_at(&body, "/display_name"), str_at(&body, "/nickname")]
            .into_iter()
            .find(|n| !n.is_empty())
            .unwrap_or_default();
        let scopes = reply
            .header("x-oauth-scopes")
            .map(|raw| {
                raw.split(',')
                    .map(|scope| scope.trim().to_owned())
                    .filter(|scope| !scope.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        Ok(AuthStatus {
            connected: true,
            user,
            scopes,
            rate_limit: reply.rate_limit(),
            api_version: String::new(),
        })
    }

    fn list(&self, state: &str, limit: usize) -> Result<Vec<BranchReview>, String> {
        let states: &[&str] = match state {
            "closed" => &["DECLINED", "SUPERSEDED"],
            "merged" => &["MERGED"],
            "all" => &["OPEN", "MERGED", "DECLINED", "SUPERSEDED"],
            _ => &["OPEN"],
        };
        let states: String = states.iter().map(|s| format!("&state={s}")).collect();
        let url = format!(
            "{}/pullrequests?pagelen={limit}&sort=-updated_on{states}",
            self.repo_url()
        );
        let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
        Ok(body
            .get("values")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(parse_review).collect())
            .unwrap_or_default())
    }

    fn pr_for_branch(&self, branch: &str) -> Result<Option<BranchReview>, String> {
        let query = format!(
            "source.branch.name=\"{}\" AND state=\"OPEN\"",
            branch.replace('"', "\\\"")
        );
        let url = format!(
            "{}/pullrequests?pagelen=5&q={}",
            self.repo_url(),
            enc(&query)
        );
        let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
        Ok(body
            .get("values")
            .and_then(Value::as_array)
            .and_then(|values| values.iter().find_map(parse_review)))
    }

    fn pr_by_number(&self, number: u64) -> Result<(BranchReview, String), String> {
        let body = self
            .get(&format!("{}/pullrequests/{number}", self.repo_url()))?
            .json()
            .map_err(|e| e.to_string())?;
        let review = parse_review(&body).ok_or("Bitbucket returned an unreadable pull request")?;
        Ok((review, str_at(&body, "/description")))
    }

    fn checks(&self, number: u64) -> Result<ChecksSummary, String> {
        let (review, _) = self.pr_by_number(number)?;
        if review.head_sha.is_empty() {
            return Ok(ChecksSummary::default());
        }
        let mut url = format!(
            "{}/commit/{}/statuses?pagelen=50",
            self.repo_url(),
            enc(&review.head_sha)
        );
        let mut summary = ChecksSummary::default();
        for page in 0..MAX_STATUS_PAGES {
            let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
            if let Some(values) = body.get("values").and_then(Value::as_array) {
                summary.items.extend(values.iter().map(parse_status));
            }
            match body.get("next").and_then(Value::as_str) {
                Some(next) if same_origin(&self.base, next) => {
                    if page + 1 == MAX_STATUS_PAGES {
                        summary.incomplete = true;
                    }
                    url = next.to_owned();
                }
                Some(_) => {
                    summary.incomplete = true;
                    break;
                }
                None => break,
            }
        }
        Ok(summary)
    }

    fn create(&self, new: &NewReview) -> Result<CreatedItem, String> {
        let base = match new.base.as_deref().filter(|b| !b.is_empty()) {
            Some(base) => base.to_owned(),
            None => {
                let repo = self
                    .get(&self.repo_url())?
                    .json()
                    .map_err(|e| e.to_string())?;
                let main = str_at(&repo, "/mainbranch/name");
                if main.is_empty() {
                    return Err(
                        "Bitbucket did not report a default branch; pass a base branch".into(),
                    );
                }
                main
            }
        };
        let mut body = json!({
            "title": new.title,
            "description": new.body,
            "source": {"branch": {"name": new.head}},
            "destination": {"branch": {"name": base}},
        });
        if new.draft {
            body["draft"] = json!(true);
        }
        let created =
            self.send_json("POST", &format!("{}/pullrequests", self.repo_url()), &body)?;
        let review =
            parse_review(&created).ok_or("Bitbucket returned an unreadable pull request")?;
        Ok(CreatedItem {
            id: format!("#{}", review.pr.number),
            title: review.pr.title,
            url: review.pr.url,
        })
    }

    fn pr_comments(&self, number: u64) -> Result<Vec<CommentItem>, String> {
        let body = self
            .get(&format!(
                "{}/pullrequests/{number}/comments?pagelen=50",
                self.repo_url()
            ))?
            .json()
            .map_err(|e| e.to_string())?;
        Ok(body
            .get("values")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(parse_comment).collect())
            .unwrap_or_default())
    }

    fn comment(&self, number: u64, body: &str) -> Result<(), String> {
        let payload = json!({"content": {"raw": body}});
        self.send(
            "POST",
            &format!("{}/pullrequests/{number}/comments", self.repo_url()),
            Some(&payload),
        )
        .map(|_| ())
    }

    fn merge(&self, number: u64, method: MergeMethod) -> Result<String, String> {
        let strategy = match method {
            MergeMethod::Merge => "merge_commit",
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "rebase_merge",
        };
        let payload = json!({"merge_strategy": strategy, "close_source_branch": false});
        let reply = self.send(
            "POST",
            &format!("{}/pullrequests/{number}/merge", self.repo_url()),
            Some(&payload),
        )?;
        if reply.status == 202 {
            Ok(format!("Merge queued for #{number}"))
        } else {
            Ok(format!("Merged #{number} ({strategy})"))
        }
    }

    fn review(&self, number: u64, verdict: ReviewVerdict, body: &str) -> Result<(), String> {
        if !body.trim().is_empty() {
            self.comment(number, body)?;
        }
        let suffix = match verdict {
            ReviewVerdict::Approve => "approve",
            ReviewVerdict::RequestChanges => "request-changes",
            ReviewVerdict::Comment => return Ok(()),
        };
        self.send(
            "POST",
            &format!("{}/pullrequests/{number}/{suffix}", self.repo_url()),
            None,
        )
        .map(|_| ())
    }

    fn issues(
        &self,
        state: &str,
        limit: usize,
        query: Option<&str>,
    ) -> Result<Vec<IssueItem>, String> {
        let state_filter = match state {
            "closed" => Some(r#"state="closed" OR state="resolved""#),
            "all" => None,
            _ => Some(r#"state="new" OR state="open" OR state="on hold""#),
        };
        let query = query.map(str::trim).filter(|q| !q.is_empty());
        let clauses: Vec<String> = [
            state_filter.map(str::to_owned),
            query.map(|q| {
                let escaped = q.replace('\\', "\\\\").replace('"', "\\\"");
                format!(r#"title ~ "{escaped}""#)
            }),
        ]
        .into_iter()
        .flatten()
        .collect();
        let mut url = format!("{}/issues?pagelen={limit}", self.repo_url());
        if !clauses.is_empty() {
            url.push_str("&q=");
            url.push_str(&enc(&clauses.join(" AND ")));
        }
        let body = self.get(&url)?.json().map_err(|e| e.to_string())?;
        Ok(body
            .get("values")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(parse_issue).collect())
            .unwrap_or_default())
    }

    fn issue(&self, number: u64) -> Result<IssueDetail, String> {
        let base = format!("{}/issues/{number}", self.repo_url());
        let value = self.get(&base)?.json().map_err(|e| e.to_string())?;
        let item = parse_issue(&value).ok_or("Bitbucket returned an unreadable issue")?;
        let comments = self
            .get(&format!("{base}/comments?pagelen=50"))?
            .json()
            .map_err(|e| e.to_string())?;
        let comments = comments
            .get("values")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(parse_comment).collect())
            .unwrap_or_default();
        Ok(IssueDetail {
            item,
            body: str_at(&value, "/content/raw"),
            comments,
        })
    }

    fn issue_comment(&self, number: u64, body: &str) -> Result<(), String> {
        let payload = json!({"content": {"raw": body}});
        self.send(
            "POST",
            &format!("{}/issues/{number}/comments", self.repo_url()),
            Some(&payload),
        )
        .map(|_| ())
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
        number: u64,
        _head_oid: &str,
        path: &str,
        body: &str,
    ) -> Result<(), String> {
        self.do_file_comment(number, path, body)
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
        _labels: &[String],
    ) -> Result<CreatedItem, String> {
        let payload = json!({"title": title, "content": {"raw": body}});
        let created = self.send_json("POST", &format!("{}/issues", self.repo_url()), &payload)?;
        let item = parse_issue(&created).ok_or("Bitbucket returned an unreadable issue")?;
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

    /// Shapes follow the Bitbucket Cloud REST reference (pullrequests, commit statuses, user).
    const PR: &str = r#"{"id":7,"title":"Add login","state":"OPEN","draft":false,
      "description":"Body text","author":{"display_name":"Ada"},
      "links":{"html":{"href":"https://bitbucket.org/acme/app/pull-requests/7"}},
      "source":{"branch":{"name":"feat/login"},"commit":{"hash":"abc123"}},
      "destination":{"branch":{"name":"main"}}}"#;

    fn client(fake: &Fake, user: &str) -> BitbucketClient {
        let cred = Credential {
            account: Account {
                id: "t".into(),
                provider: "bitbucket".into(),
                user: user.into(),
                ..Account::default()
            },
            secret: "s3cret".into(),
        };
        BitbucketClient::new(&fake.base, "acme", "app", Some(&cred))
    }

    #[test]
    fn a_401_is_a_disconnected_status_not_an_error() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/user",
            vec![Resp::json(401, "{}")],
        )]);
        assert!(!client(&fake, "").auth_status().unwrap().connected);
    }

    #[test]
    fn a_foreign_next_link_is_never_requested_and_marks_the_summary_incomplete() {
        let foreign =
            r#"{"values":[{"key":"build","state":"SUCCESSFUL"}],"next":"https://evil.test/steal"}"#;
        let fake = Fake::start(vec![
            Route::new("GET", "/pullrequests/7", vec![Resp::json(200, PR)]),
            Route::new("GET", "statuses", vec![Resp::json(200, foreign)]),
        ]);
        let summary = client(&fake, "").checks(7).unwrap();
        assert!(summary.incomplete);
        assert_eq!(summary.text(), "1 passed, 1 pending");
        assert_eq!(fake.seen().len(), 2, "the foreign link was never requested");
    }
}
