//! Azure DevOps Services / Server REST: auth status, branch to pull request lookup, PR and commit
//! statuses and pull request creation. The `api-version` is negotiated per origin (7.1, then 6.1, then
//! 5.1; a `-preview` suffix is added when the service asks for it) and remembered.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde_json::{Value, json};

mod ops;

use super::hosted::{
    AuthStatus, BranchReview, ChecksSummary, HostedReview, IssueDetail, NewReview, ReviewVerdict,
    basic_header, enc, str_at,
};
use super::{
    CheckItem, CommentItem, CreatedItem, ForgeCaps, ForgeKind, ForgeRemote, IssueItem, MergeMethod,
    PrEdit, PrFile, PrStatus, PrThreads,
};
use crate::IntegrationsError;
use crate::accounts::{Credential, Provider};
use crate::rest::{Call, Reply};

/// Versions tried, newest first.
const VERSIONS: [&str; 3] = ["7.1", "6.1", "5.1"];
/// Attempts per request while negotiating.
const MAX_ATTEMPTS: usize = 4;

fn version_cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The version to try after `current` failed with `body`, or `None` when negotiation is exhausted.
fn next_version(current: &str, body: &str) -> Option<String> {
    if body.contains("VssInvalidPreviewVersionException") && !current.ends_with("-preview") {
        return Some(format!("{current}-preview"));
    }
    if body.contains("VssVersionOutOfRangeException") {
        let stable = current.trim_end_matches("-preview");
        let index = VERSIONS.iter().position(|v| *v == stable)?;
        return VERSIONS.get(index + 1).map(|v| (*v).to_owned());
    }
    None
}

/// Client for one Azure DevOps repository.
#[derive(Debug)]
pub struct AzureDevOpsClient {
    /// `https://dev.azure.com/{org}` (or a Server collection URL), no trailing slash.
    base: String,
    project: String,
    repo: String,
    auth: Option<String>,
}

impl AzureDevOpsClient {
    /// Client for `project/repo` under `base` using `credential` (the PAT is the Basic password).
    #[must_use]
    pub fn new(base: &str, project: &str, repo: &str, credential: Option<&Credential>) -> Self {
        Self {
            base: base.trim().trim_end_matches('/').to_owned(),
            project: project.to_owned(),
            repo: repo.to_owned(),
            auth: credential.map(|c| basic_header(&c.account.user, &c.secret)),
        }
    }

    /// Client for a parsed remote: `dev.azure.com/{org}/{project}/_git/{repo}`, its SSH form, or
    /// `{org}.visualstudio.com/{project}/_git/{repo}`.
    #[must_use]
    pub(crate) fn for_remote(remote: &ForgeRemote) -> Self {
        let cred = crate::accounts::credential(Provider::AzureDevOps, &remote.host)
            .or_else(env_credential);
        let (org, project_repo) = if remote.host.ends_with(".visualstudio.com") {
            (
                remote.host.trim_end_matches(".visualstudio.com").to_owned(),
                format!("{}/{}", remote.owner, remote.repo),
            )
        } else {
            (remote.owner.clone(), remote.repo.clone())
        };
        let (project, repo) = project_repo
            .split_once('/')
            .map_or((project_repo.as_str(), project_repo.as_str()), |(p, r)| {
                (p, r)
            });
        let base = cred
            .as_ref()
            .map(|c| c.account.base_url.clone())
            .filter(|b| !b.is_empty())
            .unwrap_or_else(|| format!("https://dev.azure.com/{org}"));
        Self::new(&base, project, repo, cred.as_ref())
    }

    fn origin(&self) -> String {
        let rest = self
            .base
            .split_once("://")
            .map_or(self.base.as_str(), |(_, r)| r);
        let scheme = self.base.split_once("://").map_or("https", |(s, _)| s);
        format!("{scheme}://{}", rest.split('/').next().unwrap_or_default())
    }

    fn repo_api(&self) -> String {
        format!(
            "{}/{}/_apis/git/repositories/{}",
            self.base,
            enc(&self.project),
            enc(&self.repo)
        )
    }

    /// Send one request with version negotiation. `url` has no `api-version`.
    fn request(
        &self,
        method: &'static str,
        url: &str,
        body: Option<&Value>,
    ) -> Result<Reply, IntegrationsError> {
        self.request_from(method, url, body, VERSIONS[0], None)
    }

    /// Send one request starting from `start_version`, optionally with a custom JSON media type.
    fn request_from(
        &self,
        method: &'static str,
        url: &str,
        body: Option<&Value>,
        start_version: &str,
        content_type: Option<&str>,
    ) -> Result<Reply, IntegrationsError> {
        let auth = self
            .auth
            .as_deref()
            .ok_or("Azure DevOps is not connected")?;
        let origin = self.origin();
        let mut version = if start_version == VERSIONS[0] {
            version_cache()
                .lock()
                .ok()
                .and_then(|cache| cache.get(&origin).cloned())
                .unwrap_or_else(|| start_version.to_owned())
        } else {
            start_version.to_owned()
        };
        let joiner = if url.contains('?') { '&' } else { '?' };
        for _ in 0..MAX_ATTEMPTS {
            let mut call = Call::new(method, format!("{url}{joiner}api-version={version}"))
                .header("Authorization", auth);
            if let Some(body) = body {
                call = match content_type {
                    Some(media) => call.json_as(media, body),
                    None => call.json(body),
                };
            }
            let reply = call.send()?;
            if reply.ok() && reply.status != 203 {
                if start_version == VERSIONS[0]
                    && let Ok(mut cache) = version_cache().lock()
                {
                    cache.insert(origin, version);
                }
                return Ok(reply);
            }
            if let Some(next) = next_version(&version, &reply.body) {
                version = next;
                continue;
            }
            return Err(describe(&reply));
        }
        Err("Azure DevOps API version negotiation did not settle".into())
    }

    fn project_api(&self) -> String {
        format!("{}/{}/_apis", self.base, enc(&self.project))
    }

    fn work_item_url(&self, id: u64) -> String {
        format!("{}/{}/_workitems/edit/{id}", self.base, self.project)
    }

    fn parse_work_item(&self, value: &Value) -> Option<IssueItem> {
        let id = value.get("id").and_then(Value::as_u64)?;
        let raw_state = str_at(value, "/fields/System.State");
        let state = match raw_state.as_str() {
            "Closed" | "Removed" | "Done" => "CLOSED",
            _ => "OPEN",
        };
        let assignee = str_at(value, "/fields/System.AssignedTo/displayName");
        let labels: Vec<String> = str_at(value, "/fields/System.Tags")
            .split(';')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_owned)
            .collect();
        Some(IssueItem {
            id: format!("#{id}"),
            title: str_at(value, "/fields/System.Title"),
            state: state.to_owned(),
            url: self.work_item_url(id),
            labels,
            assignee: assignee.clone(),
            source: "azure-devops".to_owned(),
            author: str_at(value, "/fields/System.CreatedBy/displayName"),
            assignees: if assignee.is_empty() {
                Vec::new()
            } else {
                vec![assignee]
            },
            updated_at: str_at(value, "/fields/System.ChangedDate"),
        })
    }

    fn work_item_comments(&self, id: u64) -> Result<Vec<CommentItem>, String> {
        let reply = self.request_from(
            "GET",
            &format!("{}/wit/workItems/{id}/comments", self.project_api()),
            None,
            "7.1-preview.4",
            None,
        )?;
        let body = reply.json().map_err(|e| e.to_string())?;
        Ok(body
            .get("comments")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| CommentItem {
                        author: str_at(item, "/createdBy/displayName"),
                        body: str_at(item, "/text"),
                        created_at: str_at(item, "/createdDate"),
                        url: String::new(),
                        reactions: Vec::new(),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    fn auth_identity(&self) -> Result<String, String> {
        let body = self
            .request("GET", &format!("{}/_apis/connectionData", self.base), None)?
            .json()
            .map_err(|e| e.to_string())?;
        let id = str_at(&body, "/authenticatedUser/id");
        if id.is_empty() {
            Err("Azure DevOps did not report the signed-in user id".to_owned())
        } else {
            Ok(id)
        }
    }

    fn get_json(&self, url: &str) -> Result<Value, String> {
        self.request("GET", url, None)?
            .json()
            .map_err(|e| e.to_string())
    }
}

fn describe(reply: &Reply) -> IntegrationsError {
    if reply.status == 203 {
        return IntegrationsError::Rejected(
            "Azure DevOps answered with a sign-in page; the token is invalid or expired".to_owned(),
        );
    }
    let detail = crate::rest::error_detail(&reply.body);
    crate::rest::classify(reply, super::hosted::now()).error("Azure DevOps", &detail)
}

fn env_credential() -> Option<Credential> {
    let get = |key: &str| {
        lumen_common::proc::login_env::var(key)
            .ok()
            .filter(|v| !v.trim().is_empty())
    };
    let secret = [
        "AZURE_DEVOPS_TOKEN",
        "AZURE_DEVOPS_PAT",
        "AZURE_DEVOPS_ACCESS_TOKEN",
    ]
    .into_iter()
    .find_map(get)?;
    Some(Credential {
        account: crate::accounts::Account {
            id: "env".into(),
            provider: Provider::AzureDevOps.id().into(),
            user: get("AZURE_DEVOPS_USERNAME").unwrap_or_default(),
            ..crate::accounts::Account::default()
        },
        secret,
    })
}

fn branch_name(reference: &str) -> String {
    reference
        .strip_prefix("refs/heads/")
        .unwrap_or(reference)
        .to_owned()
}

fn parse_review(value: &Value) -> Option<BranchReview> {
    let number = value.get("pullRequestId").and_then(Value::as_u64)?;
    let state = match str_at(value, "/status").as_str() {
        "active" => "OPEN",
        "completed" => "MERGED",
        _ => "CLOSED",
    };
    let mergeable = match str_at(value, "/mergeStatus").as_str() {
        "succeeded" => "MERGEABLE",
        "conflicts" => "CONFLICTING",
        _ => "UNKNOWN",
    };
    let web = str_at(value, "/repository/webUrl");
    Some(BranchReview {
        pr: PrStatus {
            number,
            title: str_at(value, "/title"),
            state: state.to_owned(),
            url: if web.is_empty() {
                String::new()
            } else {
                format!("{web}/pullrequest/{number}")
            },
            head_ref: branch_name(&str_at(value, "/sourceRefName")),
            base_ref: branch_name(&str_at(value, "/targetRefName")),
            mergeable: mergeable.to_owned(),
            checks: String::new(),
        },
        draft: value
            .get("isDraft")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        author: str_at(value, "/createdBy/displayName"),
        head_sha: str_at(value, "/lastMergeSourceCommit/commitId"),
    })
}

fn parse_status(value: &Value) -> CheckItem {
    let (status, conclusion) = match str_at(value, "/state").as_str() {
        "succeeded" => ("completed", "success"),
        "failed" => ("completed", "failure"),
        "error" => ("completed", "error"),
        "notApplicable" => ("completed", "skipped"),
        _ => ("in_progress", "pending"),
    };
    let genre = str_at(value, "/context/genre");
    let name = str_at(value, "/context/name");
    CheckItem {
        name: if genre.is_empty() {
            name
        } else {
            format!("{genre}/{name}")
        },
        status: status.to_owned(),
        conclusion: conclusion.to_owned(),
        url: str_at(value, "/targetUrl"),
    }
}

fn parse_code_comment(value: &Value) -> Option<CommentItem> {
    if value
        .get("commentType")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.eq_ignore_ascii_case("system"))
    {
        return None;
    }
    Some(CommentItem {
        author: str_at(value, "/author/displayName"),
        body: str_at(value, "/content"),
        created_at: str_at(value, "/publishedDate"),
        url: str_at(value, "/_links/self/href"),
        reactions: Vec::new(),
    })
}

impl HostedReview for AzureDevOpsClient {
    fn kind(&self) -> ForgeKind {
        ForgeKind::AzureDevOps
    }

    fn configured(&self) -> bool {
        self.auth.is_some()
    }

    fn auth_status(&self) -> Result<AuthStatus, String> {
        let auth = self
            .auth
            .as_deref()
            .ok_or("Azure DevOps is not connected")?;
        let _ = auth;
        match self.request("GET", &format!("{}/_apis/connectionData", self.base), None) {
            Ok(reply) => {
                let body = reply.json().map_err(|e| e.to_string())?;
                let user = [
                    str_at(&body, "/authenticatedUser/providerDisplayName"),
                    str_at(&body, "/authenticatedUser/customDisplayName"),
                ]
                .into_iter()
                .find(|n| !n.is_empty())
                .unwrap_or_default();
                let version = version_cache()
                    .lock()
                    .ok()
                    .and_then(|c| c.get(&self.origin()).cloned())
                    .unwrap_or_default();
                Ok(AuthStatus {
                    connected: true,
                    user,
                    scopes: Vec::new(),
                    rate_limit: reply.rate_limit(),
                    api_version: version,
                })
            }
            Err(IntegrationsError::Rejected(_)) => Ok(AuthStatus::default()),
            Err(err) => Err(err.into()),
        }
    }

    fn list(&self, state: &str, limit: usize) -> Result<Vec<BranchReview>, String> {
        let status = match state {
            "closed" => "abandoned",
            "merged" => "completed",
            "all" => "all",
            _ => "active",
        };
        let url = format!(
            "{}/pullrequests?searchCriteria.status={status}&%24top={limit}",
            self.repo_api()
        );
        let body = self.get_json(&url)?;
        Ok(body
            .get("value")
            .and_then(Value::as_array)
            .map(|v| v.iter().filter_map(parse_review).collect())
            .unwrap_or_default())
    }

    fn pr_for_branch(&self, branch: &str) -> Result<Option<BranchReview>, String> {
        let url = format!(
            "{}/pullrequests?searchCriteria.status=active&searchCriteria.sourceRefName={}&%24top=5",
            self.repo_api(),
            enc(&format!("refs/heads/{branch}"))
        );
        let body = self.get_json(&url)?;
        Ok(body
            .get("value")
            .and_then(Value::as_array)
            .and_then(|v| v.iter().find_map(parse_review)))
    }

    fn pr_by_number(&self, number: u64) -> Result<(BranchReview, String), String> {
        let body = self.get_json(&format!("{}/pullrequests/{number}", self.repo_api()))?;
        let review =
            parse_review(&body).ok_or("Azure DevOps returned an unreadable pull request")?;
        Ok((review, str_at(&body, "/description")))
    }

    fn checks(&self, number: u64) -> Result<ChecksSummary, String> {
        let (review, _) = self.pr_by_number(number)?;
        let mut items: Vec<CheckItem> = self
            .get_json(&format!(
                "{}/pullrequests/{number}/statuses",
                self.repo_api()
            ))?
            .get("value")
            .and_then(Value::as_array)
            .map(|v| v.iter().map(parse_status).collect())
            .unwrap_or_default();
        if items.is_empty() && !review.head_sha.is_empty() {
            items = self
                .get_json(&format!(
                    "{}/commits/{}/statuses",
                    self.repo_api(),
                    enc(&review.head_sha)
                ))?
                .get("value")
                .and_then(Value::as_array)
                .map(|v| v.iter().map(parse_status).collect())
                .unwrap_or_default();
        }
        Ok(ChecksSummary {
            items,
            incomplete: false,
        })
    }

    fn create(&self, new: &NewReview) -> Result<CreatedItem, String> {
        let target = match new.base.as_deref().filter(|b| !b.is_empty()) {
            Some(base) => format!("refs/heads/{base}"),
            None => {
                let repo = self.get_json(&self.repo_api())?;
                let default = str_at(&repo, "/defaultBranch");
                if default.is_empty() {
                    return Err(
                        "Azure DevOps did not report a default branch; pass a base branch".into(),
                    );
                }
                default
            }
        };
        let payload = json!({
            "sourceRefName": format!("refs/heads/{}", new.head),
            "targetRefName": target,
            "title": new.title,
            "description": new.body,
            "isDraft": new.draft,
        });
        let created = self
            .request(
                "POST",
                &format!("{}/pullrequests", self.repo_api()),
                Some(&payload),
            )?
            .json()
            .map_err(|e| e.to_string())?;
        let review =
            parse_review(&created).ok_or("Azure DevOps returned an unreadable pull request")?;
        Ok(CreatedItem {
            id: format!("#{}", review.pr.number),
            title: review.pr.title,
            url: review.pr.url,
        })
    }

    fn pr_comments(&self, number: u64) -> Result<Vec<CommentItem>, String> {
        let body = self
            .request(
                "GET",
                &format!("{}/pullrequests/{number}/threads", self.repo_api()),
                None,
            )?
            .json()
            .map_err(|e| e.to_string())?;
        let mut comments = Vec::new();
        if let Some(threads) = body.get("value").and_then(Value::as_array) {
            for thread in threads {
                if thread
                    .pointer("/threadContext/filePath")
                    .and_then(Value::as_str)
                    .is_some_and(|path| !path.is_empty())
                {
                    continue;
                }
                if let Some(items) = thread.get("comments").and_then(Value::as_array) {
                    comments.extend(items.iter().filter_map(parse_code_comment));
                }
            }
        }
        Ok(comments)
    }

    fn comment(&self, number: u64, body: &str) -> Result<(), String> {
        let payload = json!({
            "comments": [{"parentCommentId": 0, "content": body, "commentType": 1}],
            "status": 1,
        });
        self.request(
            "POST",
            &format!("{}/pullrequests/{number}/threads", self.repo_api()),
            Some(&payload),
        )
        .map(|_| ())?;
        Ok(())
    }

    fn merge(&self, number: u64, method: MergeMethod) -> Result<String, String> {
        let (review, _) = self.pr_by_number(number)?;
        if review.head_sha.is_empty() {
            return Err("Azure DevOps did not report the pull request's source commit".to_owned());
        }
        let strategy = match method {
            MergeMethod::Merge => "noFastForward",
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "rebase",
        };
        let payload = json!({
            "status": "completed",
            "lastMergeSourceCommit": {"commitId": review.head_sha},
            "completionOptions": {"mergeStrategy": strategy, "deleteSourceBranch": false},
        });
        self.request(
            "PATCH",
            &format!("{}/pullrequests/{number}", self.repo_api()),
            Some(&payload),
        )?;
        Ok(format!("Merged #{number} ({strategy})"))
    }

    fn review(&self, number: u64, verdict: ReviewVerdict, body: &str) -> Result<(), String> {
        if !body.trim().is_empty() {
            self.comment(number, body)?;
        }
        let vote = match verdict {
            ReviewVerdict::Approve => 10,
            ReviewVerdict::RequestChanges => -10,
            ReviewVerdict::Comment => return Ok(()),
        };
        let id = self.auth_identity()?;
        let payload = json!({"vote": vote});
        self.request(
            "PUT",
            &format!(
                "{}/pullrequests/{number}/reviewers/{}",
                self.repo_api(),
                enc(&id)
            ),
            Some(&payload),
        )
        .map(|_| ())?;
        Ok(())
    }

    fn issues(
        &self,
        state: &str,
        limit: usize,
        query: Option<&str>,
    ) -> Result<Vec<IssueItem>, String> {
        let state_clause = match state {
            "closed" => " AND ([System.State] = 'Closed' OR [System.State] = 'Removed')",
            "all" => "",
            _ => " AND [System.State] <> 'Closed' AND [System.State] <> 'Removed'",
        };
        let search = query
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(|q| format!(" AND [System.Title] CONTAINS '{}'", q.replace('\'', "''")))
            .unwrap_or_default();
        let wiql = format!(
            "SELECT [System.Id] FROM WorkItems WHERE [System.TeamProject] = @project AND [System.WorkItemType] = 'Issue'{state_clause}{search} ORDER BY [System.ChangedDate] DESC"
        );
        let body = self
            .request(
                "POST",
                &format!("{}/wit/wiql", self.project_api()),
                Some(&json!({"query": wiql})),
            )?
            .json()
            .map_err(|e| e.to_string())?;
        let ids: Vec<String> = body
            .get("workItems")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("id").and_then(Value::as_u64))
                    .take(limit)
                    .map(|id| id.to_string())
                    .collect()
            })
            .unwrap_or_default();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let details = self.get_json(&format!(
            "{}/wit/workitems?ids={}",
            self.project_api(),
            ids.join(",")
        ))?;
        Ok(details
            .get("value")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| self.parse_work_item(item))
                    .collect()
            })
            .unwrap_or_default())
    }

    fn issue(&self, number: u64) -> Result<IssueDetail, String> {
        let value = self.get_json(&format!("{}/wit/workitems/{number}", self.project_api()))?;
        let item = self
            .parse_work_item(&value)
            .ok_or("Azure DevOps returned an unreadable work item")?;
        let comments = self.work_item_comments(number).unwrap_or_default();
        Ok(IssueDetail {
            item,
            body: str_at(&value, "/fields/System.Description"),
            comments,
        })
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

    fn issue_comment(&self, number: u64, body: &str) -> Result<(), String> {
        let payload = json!({"text": body});
        self.request_from(
            "POST",
            &format!("{}/wit/workItems/{number}/comments", self.project_api()),
            Some(&payload),
            "7.1-preview.4",
            None,
        )
        .map(|_| ())?;
        Ok(())
    }

    fn issue_create(
        &self,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<CreatedItem, String> {
        let mut ops = vec![
            json!({"op": "add", "path": "/fields/System.Title", "value": title}),
            json!({"op": "add", "path": "/fields/System.Description", "value": body}),
        ];
        if !labels.is_empty() {
            ops.push(json!({
                "op": "add",
                "path": "/fields/System.Tags",
                "value": labels.join("; "),
            }));
        }
        let created = self
            .request_from(
                "POST",
                &format!("{}/wit/workitems/$Issue", self.project_api()),
                Some(&Value::Array(ops)),
                VERSIONS[0],
                Some("application/json-patch+json"),
            )?
            .json()
            .map_err(|e| e.to_string())?;
        let item = self
            .parse_work_item(&created)
            .ok_or("Azure DevOps returned an unreadable work item")?;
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

    const PREVIEW_ERR: &str = r#"{"$id":"1","message":"The requested version \"7.1\" of the resource is under preview. The -preview flag must be supplied in the api-version for such requests. Such as: \"7.1-preview\"","typeName":"Microsoft.VisualStudio.Services.WebApi.Exceptions.VssInvalidPreviewVersionException, Microsoft.VisualStudio.Services.WebApi","typeKey":"VssInvalidPreviewVersionException"}"#;

    fn client(fake: &Fake) -> AzureDevOpsClient {
        let cred = Credential {
            account: Account::default(),
            secret: "pat-value".into(),
        };
        AzureDevOpsClient::new(&format!("{}/acme", fake.base), "proj", "app", Some(&cred))
    }

    #[test]
    fn connection_data_negotiates_the_preview_suffix_and_uses_basic_with_empty_user() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "connectionData",
            vec![
                Resp::json(400, PREVIEW_ERR),
                Resp::json(
                    200,
                    r#"{"authenticatedUser":{"providerDisplayName":"Ada L"}}"#,
                ),
            ],
        )]);
        let status = client(&fake).auth_status().unwrap();
        assert_eq!((status.connected, status.user.as_str()), (true, "Ada L"));
        assert_eq!(status.api_version, "7.1-preview");
        let seen = fake.seen();
        assert!(seen[0].target.ends_with("api-version=7.1"));
        assert!(seen[1].target.ends_with("api-version=7.1-preview"));
        let expected = format!("Basic {}", crate::codec::base64_encode(b":pat-value"));
        assert_eq!(seen[1].header("authorization"), Some(expected.as_str()));
    }
}
