//! Bitbucket Cloud REST 2.0: auth status, branch to pull request lookup, commit statuses and pull
//! request creation. Auth is a Bearer access token, or HTTP Basic with an email/username plus an API
//! token or app password.

use serde_json::{Value, json};

use super::hosted::{
    AuthStatus, BranchReview, ChecksSummary, HostedReview, IssueDetail, NewReview, ReviewVerdict,
    basic_header, enc, ensure_ok, same_origin, str_at,
};
use super::{CheckItem, CommentItem, CreatedItem, ForgeKind, IssueItem, MergeMethod, PrStatus};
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
    pub fn for_remote(owner: &str, repo: &str, host: &str) -> Self {
        let cred = crate::accounts::credential(Provider::Bitbucket, host).or_else(env_credential);
        let base = cred
            .as_ref()
            .map(|c| c.account.base_url.clone())
            .filter(|b| !b.is_empty())
            .or_else(|| std::env::var("LUMEN_BITBUCKET_API_BASE_URL").ok())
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
    let get = |key: &str| std::env::var(key).ok().filter(|v| !v.trim().is_empty());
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
        let body = json!({
            "title": new.title,
            "description": new.body,
            "source": {"branch": {"name": new.head}},
            "destination": {"branch": {"name": base}},
        });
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
    fn auth_status_reads_user_scopes_and_sends_bearer_or_basic() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/user",
            vec![
                Resp::json(200, r#"{"display_name":"Ada L","nickname":"ada"}"#)
                    .with("X-OAuth-Scopes", "pullrequest, repository:write"),
            ],
        )]);
        let status = client(&fake, "").auth_status().unwrap();
        assert!(status.connected);
        assert_eq!(status.user, "Ada L");
        assert_eq!(status.scopes, ["pullrequest", "repository:write"]);
        let _ = client(&fake, "ada@acme.test").auth_status();
        let seen = fake.seen();
        assert_eq!(seen[0].header("authorization"), Some("Bearer s3cret"));
        assert!(
            seen[1]
                .header("authorization")
                .unwrap()
                .starts_with("Basic ")
        );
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
    fn branch_lookup_queries_the_source_branch_and_maps_the_pr() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/pullrequests?",
            vec![Resp::json(200, &format!(r#"{{"values":[{PR}]}}"#))],
        )]);
        let found = client(&fake, "")
            .pr_for_branch("feat/login")
            .unwrap()
            .unwrap();
        assert_eq!(found.pr.number, 7);
        assert_eq!(found.pr.head_ref, "feat/login");
        assert_eq!(found.head_sha, "abc123");
        let target = &fake.seen()[0].target;
        assert!(
            target.contains("source.branch.name%3D%22feat%2Flogin%22"),
            "{target}"
        );
        assert!(target.starts_with("/repositories/acme/app/pullrequests"));
    }

    #[test]
    fn checks_follow_pages_on_the_same_origin() {
        let page1 = r#"{"values":[{"key":"build","name":"Build","state":"SUCCESSFUL","url":"https://ci.test/1"}],
            "next":"{BASE}/repositories/acme/app/commit/abc123/statuses?page=2"}"#;
        let page2 = r#"{"values":[{"key":"lint","state":"FAILED"}]}"#;
        let fake = Fake::start(vec![
            Route::new("GET", "/pullrequests/7", vec![Resp::json(200, PR)]),
            Route::new("GET", "statuses?pagelen", vec![Resp::json(200, page1)]),
            Route::new("GET", "statuses?page=2", vec![Resp::json(200, page2)]),
        ]);
        let summary = client(&fake, "").checks(7).unwrap();
        assert!(!summary.incomplete);
        assert_eq!(summary.text(), "1 passed, 1 failed");
        assert_eq!(summary.items[0].name, "Build");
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

    #[test]
    fn checks_map_states() {
        let fake = Fake::start(vec![
            Route::new("GET", "/pullrequests/7", vec![Resp::json(200, PR)]),
            Route::new(
                "GET",
                "statuses",
                vec![Resp::json(
                    200,
                    r#"{"values":[{"key":"a","state":"SUCCESSFUL"},{"key":"b","state":"FAILED"},
                    {"key":"c","state":"INPROGRESS"},{"key":"d","state":"STOPPED"}]}"#,
                )],
            ),
        ]);
        let summary = client(&fake, "").checks(7).unwrap();
        assert_eq!(summary.text(), "1 passed, 2 failed, 1 pending");
    }

    #[test]
    fn create_uses_the_default_branch_when_no_base_is_given() {
        let fake = Fake::start(vec![
            Route::new(
                "GET",
                "/repositories/acme/app",
                vec![Resp::json(200, r#"{"mainbranch":{"name":"trunk"}}"#)],
            ),
            Route::new("POST", "/pullrequests", vec![Resp::json(201, PR)]),
        ]);
        let created = client(&fake, "")
            .create(&NewReview {
                title: "Add login".into(),
                body: "Body".into(),
                head: "feat/login".into(),
                base: None,
                draft: false,
            })
            .unwrap();
        assert_eq!(created.id, "#7");
        let post = fake
            .seen()
            .into_iter()
            .find(|s| s.method == "POST")
            .unwrap();
        let sent: Value = serde_json::from_str(&post.body).unwrap();
        assert_eq!(sent["destination"]["branch"]["name"], "trunk");
        assert_eq!(sent["source"]["branch"]["name"], "feat/login");
    }

    #[test]
    fn rate_limits_surface_as_classified_errors() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/pullrequests",
            vec![
                Resp::json(429, r#"{"error":{"message":"Too many requests"}}"#)
                    .with("Retry-After", "30"),
            ],
        )]);
        let err = client(&fake, "").pr_for_branch("x").unwrap_err();
        assert!(err.contains("rate limit reached; retry in 30 s"), "{err}");
    }

    #[test]
    fn an_unconfigured_client_refuses_without_network() {
        let client = BitbucketClient::new("", "a", "b", None);
        assert!(!client.configured());
        assert!(
            client
                .pr_for_branch("x")
                .unwrap_err()
                .contains("not connected")
        );
    }

    #[test]
    fn comments_merge_and_reviews_use_the_bitbucket_endpoints() {
        const COMMENT: &str = r#"{"content":{"raw":"Looks good"},"user":{"display_name":"Ada"},
          "created_on":"2026-12-19T10:00:00Z","links":{"html":{"href":"https://bitbucket.org/c/1"}}}"#;
        let fake = Fake::start(vec![
            Route::new(
                "GET",
                "/pullrequests/7/comments",
                vec![Resp::json(200, &format!(r#"{{"values":[{COMMENT}]}}"#))],
            ),
            Route::new(
                "POST",
                "/pullrequests/7/comments",
                vec![Resp::json(201, "{}")],
            ),
            Route::new("POST", "/pullrequests/7/merge", vec![Resp::json(202, "{}")]),
            Route::new(
                "POST",
                "/pullrequests/7/approve",
                vec![Resp::json(200, "{}")],
            ),
            Route::new(
                "POST",
                "/pullrequests/7/request-changes",
                vec![Resp::json(200, "{}")],
            ),
        ]);
        let client = client(&fake, "");
        let comments = client.pr_comments(7).unwrap();
        assert_eq!(comments[0].body, "Looks good");
        assert_eq!(comments[0].author, "Ada");
        client.comment(7, "A comment").unwrap();
        assert_eq!(
            client.merge(7, MergeMethod::Rebase).unwrap(),
            "Merge queued for #7"
        );
        client.review(7, ReviewVerdict::Approve, "Ship it").unwrap();
        client.review(7, ReviewVerdict::RequestChanges, "").unwrap();
        let seen = fake.seen();
        let body_of = |needle: &str| -> Value {
            let request = seen
                .iter()
                .find(|request| request.method == "POST" && request.target.contains(needle))
                .unwrap();
            serde_json::from_str(&request.body).unwrap()
        };
        assert_eq!(
            body_of("/comments").pointer("/content/raw").unwrap(),
            "A comment"
        );
        assert_eq!(
            body_of("/merge").pointer("/merge_strategy").unwrap(),
            "rebase_merge"
        );
        let approvals = seen
            .iter()
            .filter(|request| request.target.contains("/approve"))
            .count();
        assert_eq!(approvals, 1);
        assert!(
            seen.iter()
                .any(|request| request.target.contains("/request-changes"))
        );
    }

    #[test]
    fn issues_list_detail_comment_and_create() {
        const ISSUE: &str = r#"{"id":5,"title":"Crash on open","state":"new",
          "content":{"raw":"Steps"},"links":{"html":{"href":"https://bitbucket.org/acme/app/issues/5"}},
          "reporter":{"display_name":"Ada"},"assignee":{"display_name":"Jun"},
          "updated_on":"2026-12-19T10:00:00Z"}"#;
        let fake = Fake::start(vec![
            Route::new(
                "GET",
                "/issues?pagelen",
                vec![Resp::json(200, &format!(r#"{{"values":[{ISSUE}]}}"#))],
            ),
            Route::new(
                "GET",
                "/issues/5/comments",
                vec![Resp::json(
                    200,
                    r#"{"values":[{"content":{"raw":"Fixed"},"user":{"display_name":"Jun"}}]}"#,
                )],
            ),
            Route::new("GET", "/issues/5", vec![Resp::json(200, ISSUE)]),
            Route::new("POST", "/issues/5/comments", vec![Resp::json(201, "{}")]),
            Route::new("POST", "/issues", vec![Resp::json(201, ISSUE)]),
        ]);
        let client = client(&fake, "");
        let listed = client.issues("open", 10, Some("crash")).unwrap();
        assert_eq!(listed[0].id, "#5");
        assert_eq!(listed[0].state, "OPEN");
        assert_eq!(listed[0].assignee, "Jun");
        let detail = client.issue(5).unwrap();
        assert_eq!(detail.body, "Steps");
        assert_eq!(detail.comments[0].body, "Fixed");
        client.issue_comment(5, "Thanks").unwrap();
        let created = client.issue_create("Bug", "Body", &[]).unwrap();
        assert_eq!(created.id, "#5");
        let target = &fake.seen()[0].target;
        assert!(target.contains("state%3D%22new%22"), "{target}");
        assert!(target.contains("crash"), "{target}");
    }
}
