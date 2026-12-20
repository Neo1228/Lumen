//! Azure DevOps Services / Server REST: auth status, branch to pull request lookup, PR and commit
//! statuses and pull request creation. The `api-version` is negotiated per origin (7.1, then 6.1, then
//! 5.1; a `-preview` suffix is added when the service asks for it) and remembered.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde_json::{Value, json};

use super::hosted::{
    AuthStatus, BranchReview, ChecksSummary, HostedReview, IssueDetail, NewReview, ReviewVerdict,
    basic_header, enc, str_at,
};
use super::{
    CheckItem, CommentItem, CreatedItem, ForgeKind, ForgeRemote, IssueItem, MergeMethod, PrStatus,
};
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
    pub fn for_remote(remote: &ForgeRemote) -> Self {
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
    ) -> Result<Reply, String> {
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
    ) -> Result<Reply, String> {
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
            let reply = call.send().map_err(|e| e.to_string())?;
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
        Err("Azure DevOps API version negotiation did not settle".to_owned())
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

fn describe(reply: &Reply) -> String {
    if reply.status == 203 {
        return "Azure DevOps answered with a sign-in page; the token is invalid or expired"
            .to_owned();
    }
    let detail = crate::rest::error_detail(&reply.body);
    crate::rest::classify(reply, super::hosted::now()).message("Azure DevOps", &detail)
}

fn env_credential() -> Option<Credential> {
    let get = |key: &str| std::env::var(key).ok().filter(|v| !v.trim().is_empty());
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
            Err(message)
                if message.contains("rejected the token") || message.contains("sign-in page") =>
            {
                Ok(AuthStatus::default())
            }
            Err(message) => Err(message),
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
        .map(|_| ())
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
        .map(|_| ())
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

    fn issue_comment(&self, number: u64, body: &str) -> Result<(), String> {
        let payload = json!({"text": body});
        self.request_from(
            "POST",
            &format!("{}/wit/workItems/{number}/comments", self.project_api()),
            Some(&payload),
            "7.1-preview.4",
            None,
        )
        .map(|_| ())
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

    /// Shapes follow the Azure DevOps Git REST reference (7.1): pull requests, statuses, connectionData.
    const PR: &str = r#"{"pullRequestId":42,"title":"Add feature","status":"active","isDraft":true,
      "description":"Details","mergeStatus":"succeeded",
      "createdBy":{"displayName":"Ada"},
      "sourceRefName":"refs/heads/feat/x","targetRefName":"refs/heads/main",
      "lastMergeSourceCommit":{"commitId":"c0ffee"},
      "repository":{"webUrl":"https://dev.azure.com/acme/proj/_git/app"}}"#;

    const PREVIEW_ERR: &str = r#"{"$id":"1","message":"The requested version \"7.1\" of the resource is under preview. The -preview flag must be supplied in the api-version for such requests. Such as: \"7.1-preview\"","typeName":"Microsoft.VisualStudio.Services.WebApi.Exceptions.VssInvalidPreviewVersionException, Microsoft.VisualStudio.Services.WebApi","typeKey":"VssInvalidPreviewVersionException"}"#;
    const RANGE_ERR: &str = r#"{"$id":"1","message":"The requested version \"7.1\" of the resource is not supported. The latest version supported by this server is \"5.1\".","typeName":"Microsoft.VisualStudio.Services.WebApi.Exceptions.VssVersionOutOfRangeException, Microsoft.VisualStudio.Services.WebApi","typeKey":"VssVersionOutOfRangeException"}"#;

    fn client(fake: &Fake) -> AzureDevOpsClient {
        let cred = Credential {
            account: Account::default(),
            secret: "pat-value".into(),
        };
        AzureDevOpsClient::new(&format!("{}/acme", fake.base), "proj", "app", Some(&cred))
    }

    #[test]
    fn version_steps_follow_the_service_hints() {
        assert_eq!(
            next_version("7.1", PREVIEW_ERR).as_deref(),
            Some("7.1-preview")
        );
        assert_eq!(next_version("7.1-preview", PREVIEW_ERR), None);
        assert_eq!(next_version("7.1", RANGE_ERR).as_deref(), Some("6.1"));
        assert_eq!(next_version("6.1", RANGE_ERR).as_deref(), Some("5.1"));
        assert_eq!(next_version("5.1", RANGE_ERR), None);
        assert_eq!(next_version("7.1", "{}"), None);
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

    #[test]
    fn an_old_server_steps_down_to_5_1_and_the_choice_is_remembered() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/pullrequests?",
            vec![
                Resp::json(400, RANGE_ERR),
                Resp::json(400, RANGE_ERR),
                Resp::json(200, &format!(r#"{{"value":[{PR}]}}"#)),
            ],
        )]);
        let client = client(&fake);
        let found = client.pr_for_branch("feat/x").unwrap().unwrap();
        assert_eq!(found.pr.number, 42);
        let versions: Vec<String> = fake
            .seen()
            .iter()
            .map(|s| s.target.rsplit("api-version=").next().unwrap().to_owned())
            .collect();
        assert_eq!(versions, ["7.1", "6.1", "5.1"]);
        // The next call starts from the remembered version.
        let _ = client.pr_for_branch("feat/x");
        assert!(
            fake.seen()
                .last()
                .unwrap()
                .target
                .ends_with("api-version=5.1")
        );
    }

    #[test]
    fn branch_lookup_filters_on_the_source_ref_and_maps_fields() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/pullrequests?",
            vec![Resp::json(200, &format!(r#"{{"value":[{PR}]}}"#))],
        )]);
        let found = client(&fake).pr_for_branch("feat/x").unwrap().unwrap();
        assert!(found.draft);
        assert_eq!(found.pr.state, "OPEN");
        assert_eq!(found.pr.mergeable, "MERGEABLE");
        assert_eq!(
            found.pr.url,
            "https://dev.azure.com/acme/proj/_git/app/pullrequest/42"
        );
        assert_eq!(found.head_sha, "c0ffee");
        assert!(
            fake.seen()[0]
                .target
                .contains("searchCriteria.sourceRefName=refs%2Fheads%2Ffeat%2Fx")
        );
        assert!(
            fake.seen()[0]
                .target
                .starts_with("/acme/proj/_apis/git/repositories/app/pullrequests")
        );
    }

    #[test]
    fn checks_fall_back_to_commit_statuses_when_the_pr_has_none() {
        let fake = Fake::start(vec![
            Route::new(
                "GET",
                "/pullrequests/42/statuses",
                vec![Resp::json(200, r#"{"value":[]}"#)],
            ),
            Route::new("GET", "/pullrequests/42?", vec![Resp::json(200, PR)]),
            Route::new(
                "GET",
                "/commits/c0ffee/statuses",
                vec![Resp::json(
                    200,
                    r#"{"value":[{"state":"succeeded","context":{"genre":"ci","name":"build"},"targetUrl":"https://ci.test/9"},
                    {"state":"failed","context":{"name":"lint"}},{"state":"notApplicable","context":{"name":"docs"}}]}"#,
                )],
            ),
        ]);
        let summary = client(&fake).checks(42).unwrap();
        assert_eq!(summary.text(), "2 passed, 1 failed");
        assert_eq!(summary.items[0].name, "ci/build");
    }

    #[test]
    fn create_resolves_the_default_branch_and_posts_refs() {
        let fake = Fake::start(vec![
            Route::new(
                "GET",
                "/repositories/app?",
                vec![Resp::json(200, r#"{"defaultBranch":"refs/heads/trunk"}"#)],
            ),
            Route::new("POST", "/pullrequests", vec![Resp::json(201, PR)]),
        ]);
        let created = client(&fake)
            .create(&NewReview {
                title: "Add feature".into(),
                body: "d".into(),
                head: "feat/x".into(),
                base: None,
                draft: true,
            })
            .unwrap();
        assert_eq!(created.id, "#42");
        let post = fake
            .seen()
            .into_iter()
            .find(|s| s.method == "POST")
            .unwrap();
        let sent: Value = serde_json::from_str(&post.body).unwrap();
        assert_eq!(sent["targetRefName"], "refs/heads/trunk");
        assert_eq!(sent["sourceRefName"], "refs/heads/feat/x");
        assert_eq!(sent["isDraft"], true);
    }

    #[test]
    fn a_203_sign_in_page_means_not_connected() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "connectionData",
            vec![Resp::json(203, "<html>Sign in</html>")],
        )]);
        assert!(!client(&fake).auth_status().unwrap().connected);
    }

    #[test]
    fn remotes_map_to_org_project_and_repo() {
        let https = super::super::parse_remote("https://dev.azure.com/acme/proj/_git/app").unwrap();
        let client = AzureDevOpsClient::for_remote(&https);
        assert_eq!(
            (
                client.base.as_str(),
                client.project.as_str(),
                client.repo.as_str()
            ),
            ("https://dev.azure.com/acme", "proj", "app")
        );
        let vs = super::super::parse_remote("https://acme.visualstudio.com/proj/_git/app").unwrap();
        let client = AzureDevOpsClient::for_remote(&vs);
        assert_eq!(
            (
                client.base.as_str(),
                client.project.as_str(),
                client.repo.as_str()
            ),
            ("https://dev.azure.com/acme", "proj", "app")
        );
        let ssh = super::super::parse_remote("git@ssh.dev.azure.com:v3/acme/proj/app").unwrap();
        let client = AzureDevOpsClient::for_remote(&ssh);
        assert_eq!(
            (client.project.as_str(), client.repo.as_str()),
            ("proj", "app")
        );
    }

    #[test]
    fn comments_merge_and_review_use_azure_threads_and_reviewer_votes() {
        const THREADS: &str = r#"{"value":[
          {"id":1,"status":"active","comments":[
            {"id":1,"author":{"displayName":"Ada"},"content":"First","publishedDate":"2026-12-19T10:00:00Z","commentType":"text"}
          ]},
          {"id":2,"status":"active","threadContext":{"filePath":"/src/a.rs"},"comments":[
            {"id":2,"author":{"displayName":"Bo"},"content":"Inline","commentType":"text"}
          ]},
          {"id":3,"comments":[{"id":3,"author":{"displayName":"CI"},"content":"Merged","commentType":"system"}]}
        ]}"#;
        let fake = Fake::start(vec![
            Route::new(
                "GET",
                "/pullrequests/42/threads",
                vec![Resp::json(200, THREADS)],
            ),
            Route::new(
                "POST",
                "/pullrequests/42/threads",
                vec![Resp::json(200, "{}")],
            ),
            Route::new("GET", "/pullrequests/42?", vec![Resp::json(200, PR)]),
            Route::new("PATCH", "/pullrequests/42", vec![Resp::json(200, PR)]),
            Route::new(
                "GET",
                "connectionData",
                vec![Resp::json(
                    200,
                    r#"{"authenticatedUser":{"id":"user-1","displayName":"Ada"}}"#,
                )],
            ),
            Route::new("PUT", "/reviewers/user-1", vec![Resp::json(200, "{}")]),
        ]);
        let client = client(&fake);
        let comments = client.pr_comments(42).unwrap();
        assert_eq!(
            comments.len(),
            1,
            "inline and system comments are not conversation comments"
        );
        assert_eq!(comments[0].body, "First");
        client.comment(42, "Hello").unwrap();
        assert_eq!(
            client.merge(42, MergeMethod::Squash).unwrap(),
            "Merged #42 (squash)"
        );
        client.review(42, ReviewVerdict::Approve, "").unwrap();
        let seen = fake.seen();
        let post = seen
            .iter()
            .find(|request| request.method == "POST" && request.target.contains("/threads"))
            .unwrap();
        let thread: Value = serde_json::from_str(&post.body).unwrap();
        assert_eq!(thread["comments"][0]["content"], "Hello");
        let patch = seen
            .iter()
            .find(|request| request.method == "PATCH")
            .unwrap();
        let merge: Value = serde_json::from_str(&patch.body).unwrap();
        assert_eq!(merge["status"], "completed");
        assert_eq!(merge["lastMergeSourceCommit"]["commitId"], "c0ffee");
        assert_eq!(merge["completionOptions"]["mergeStrategy"], "squash");
        let vote = seen.iter().find(|request| request.method == "PUT").unwrap();
        let vote_body: Value = serde_json::from_str(&vote.body).unwrap();
        assert_eq!(vote_body["vote"], 10);
        assert!(vote.target.contains("api-version=7.1"));
    }

    #[test]
    fn work_items_are_listed_created_commented_and_read() {
        const ITEM: &str = r#"{"id":9,"fields":{
          "System.Title":"Crash","System.State":"Active","System.Description":"Details",
          "System.Tags":"bug; urgent","System.CreatedBy":{"displayName":"Ada"},
          "System.AssignedTo":{"displayName":"Jun"},"System.ChangedDate":"2026-12-19T10:00:00Z"}}"#;
        let fake = Fake::start(vec![
            Route::new(
                "POST",
                "/_apis/wit/wiql",
                vec![Resp::json(200, r#"{"workItems":[{"id":9}]}"#)],
            ),
            Route::new(
                "GET",
                "/_apis/wit/workitems?ids=9",
                vec![Resp::json(200, &format!(r#"{{"value":[{ITEM}]}}"#))],
            ),
            Route::new(
                "GET",
                "/_apis/wit/workitems/9?",
                vec![Resp::json(200, ITEM)],
            ),
            Route::new(
                "GET",
                "/_apis/wit/workItems/9/comments",
                vec![Resp::json(
                    200,
                    r#"{"comments":[{"text":"Looking","createdBy":{"displayName":"Jun"},"createdDate":"2026-12-19T11:00:00Z"}]}"#,
                )],
            ),
            Route::new(
                "POST",
                "/_apis/wit/workItems/9/comments",
                vec![Resp::json(200, "{}")],
            ),
            Route::new(
                "POST",
                "/_apis/wit/workitems/$Issue",
                vec![Resp::json(200, ITEM)],
            ),
        ]);
        let client = client(&fake);
        let listed = client.issues("open", 10, Some("crash")).unwrap();
        assert_eq!(listed[0].id, "#9");
        assert_eq!(listed[0].labels, ["bug", "urgent"]);
        assert_eq!(listed[0].assignee, "Jun");
        let detail = client.issue(9).unwrap();
        assert_eq!(detail.body, "Details");
        assert_eq!(detail.comments[0].body, "Looking");
        client.issue_comment(9, "Thanks").unwrap();
        let created = client
            .issue_create("New issue", "Body", &["bug".to_owned()])
            .unwrap();
        assert_eq!(created.id, "#9");
        let seen = fake.seen();
        let wiql = seen
            .iter()
            .find(|request| request.target.contains("/wit/wiql"))
            .unwrap();
        let wiql_body: Value = serde_json::from_str(&wiql.body).unwrap();
        assert!(
            wiql_body["query"]
                .as_str()
                .unwrap()
                .contains("CONTAINS 'crash'")
        );
        let create = seen
            .iter()
            .find(|request| request.target.contains("workitems/$Issue"))
            .unwrap();
        assert_eq!(
            create.header("content-type"),
            Some("application/json-patch+json")
        );
        let patch: Value = serde_json::from_str(&create.body).unwrap();
        assert_eq!(patch[0]["path"], "/fields/System.Title");
        assert_eq!(patch[2]["value"], "bug");
    }
}
