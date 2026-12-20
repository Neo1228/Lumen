//! Azure DevOps Services / Server REST: auth status, branch to pull request lookup, PR and commit
//! statuses and pull request creation. The `api-version` is negotiated per origin (7.1, then 6.1, then
//! 5.1; a `-preview` suffix is added when the service asks for it) and remembered.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde_json::{Value, json};

use super::hosted::{
    AuthStatus, BranchReview, ChecksSummary, HostedReview, NewReview, basic_header, enc, str_at,
};
use super::{CheckItem, CreatedItem, ForgeKind, ForgeRemote, PrStatus};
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
        let auth = self
            .auth
            .as_deref()
            .ok_or("Azure DevOps is not connected")?;
        let origin = self.origin();
        let mut version = version_cache()
            .lock()
            .ok()
            .and_then(|cache| cache.get(&origin).cloned())
            .unwrap_or_else(|| VERSIONS[0].to_owned());
        let joiner = if url.contains('?') { '&' } else { '?' };
        for _ in 0..MAX_ATTEMPTS {
            let mut call = Call::new(method, format!("{url}{joiner}api-version={version}"))
                .header("Authorization", auth);
            if let Some(body) = body {
                call = call.json(body);
            }
            let reply = call.send().map_err(|e| e.to_string())?;
            if reply.ok() && reply.status != 203 {
                if let Ok(mut cache) = version_cache().lock() {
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

    const PREVIEW_ERR: &str = r#"{"$id":"1","message":"The requested version \"7.1\" of the resource is under preview. The -preview flag must be supplied in the api-version for such requests. For example: \"7.1-preview\"","typeName":"Microsoft.VisualStudio.Services.WebApi.Exceptions.VssInvalidPreviewVersionException, Microsoft.VisualStudio.Services.WebApi","typeKey":"VssInvalidPreviewVersionException"}"#;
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
}
