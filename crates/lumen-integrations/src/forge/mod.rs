//! Local-first forge/task integrations: GitHub via `gh`, GitLab via `glab`,
//! Linear GraphQL, and Jira REST. No hosted broker is involved; credentials
//! stay in process environment variables and are never logged.
//!
//! - `process`: bounded subprocess runner
//! - `json`: lenient serde helpers for third-party payloads
//! - `github` / `gitlab` / `linear` / `jira`: one module per backend
//! - `remote`: repository remote URL parsing and forge detection
//! - `net`: environment and HTTP plumbing shared by Linear and Jira
//! - `format`: one-line rendering for slash-command output

use std::path::Path;
use std::time::Duration;

mod format;
mod github;
mod gitlab;
mod jira;
mod json;
mod linear;
mod net;
mod process;
mod remote;

use serde::{Deserialize, Serialize};

pub use format::{format_issue_list, format_pr_list};

/// Upper bound for forge CLI (`gh`, `glab`) subprocess execution.
pub(super) const CLI_TIMEOUT: Duration = Duration::from_secs(20);
/// Upper bound for captured forge CLI stdout/stderr per stream, in bytes.
pub(super) const CLI_OUTPUT_CAP: usize = 512 * 1024;
/// Upper bound for the `--version` availability probe of a forge CLI.
pub(super) const CLI_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
/// Longest forge error detail shown in a status message, in characters.
pub(super) const ERROR_TEXT_CHARS: usize = 300;
pub use github::{
    GitHubForge, github_available, github_checks, github_comment, github_issue_create,
    github_issues, github_issues_filtered, github_merge, github_pr_create, github_pr_detail,
    github_pr_list, github_pr_list_filtered, github_pr_view, parse_pr_list,
};
pub use gitlab::{
    GitLabForge, gitlab_available, gitlab_checks, gitlab_comment, gitlab_issue_create,
    gitlab_issues, gitlab_issues_filtered, gitlab_merge, gitlab_pr_create, gitlab_pr_detail,
    gitlab_pr_list, gitlab_pr_list_filtered, gitlab_pr_view,
};
pub use jira::{jira_configured, jira_create_issue, jira_issues};
pub use linear::{linear_configured, linear_create_issue, linear_issues};
pub use remote::{ForgeKind, ForgeRemote, detect_remote, parse_remote};

/// Merge strategy requested from a forge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

impl MergeMethod {
    /// Parse `merge`, `squash` or `rebase` (case-insensitive).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "merge" | "merge-commit" => Some(Self::Merge),
            "squash" => Some(Self::Squash),
            "rebase" => Some(Self::Rebase),
            _ => None,
        }
    }

    pub fn flag(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Squash => "squash",
            Self::Rebase => "rebase",
        }
    }
}

/// One comment on a pull/merge request.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommentItem {
    pub author: String,
    pub body: String,
    pub created_at: String,
    pub url: String,
}

/// Pull/merge request page data: summary, description, author and comments.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrDetail {
    pub pr: PrStatus,
    pub body: String,
    pub author: String,
    pub comments: Vec<CommentItem>,
}

/// A task row on the Tasks page: an issue or a pull request from any forge.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum TaskKind {
    Issue,
    PullRequest,
}

/// Unified task row used by the Tasks page.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ForgeTask {
    pub id: String,
    pub title: String,
    pub state: String,
    pub url: String,
    pub labels: Vec<String>,
    pub assignee: String,
    pub source: String,
    pub kind: TaskKind,
    pub number: Option<u64>,
}

/// Convert issue results to task rows.
pub fn tasks_from_issues(items: &[IssueItem]) -> Vec<ForgeTask> {
    items
        .iter()
        .map(|item| ForgeTask {
            id: item.id.clone(),
            title: item.title.clone(),
            state: item.state.clone(),
            url: item.url.clone(),
            labels: item.labels.clone(),
            assignee: item.assignee.clone(),
            source: item.source.clone(),
            kind: TaskKind::Issue,
            number: item.id.parse::<u64>().ok(),
        })
        .collect()
}

/// Convert pull request results to task rows for `source`.
pub fn tasks_from_prs(source: &str, items: &[PrStatus]) -> Vec<ForgeTask> {
    items
        .iter()
        .map(|pr| ForgeTask {
            id: format!("#{}", pr.number),
            title: pr.title.clone(),
            state: pr.state.clone(),
            url: pr.url.clone(),
            labels: Vec::new(),
            assignee: String::new(),
            source: source.to_owned(),
            kind: TaskKind::PullRequest,
            number: Some(pr.number),
        })
        .collect()
}

/// Forge-neutral operations shared by GitHub and GitLab.
///
/// Every method blocks on a subprocess or HTTP call: callers must run it off the UI thread.
pub trait Forge: Send + Sync {
    fn kind(&self) -> ForgeKind;
    /// Whether the forge's CLI is installed and runnable.
    fn available(&self) -> bool;
    /// List pull/merge requests. `state` is `open`, `closed`, `merged` or `all`.
    fn pr_list(
        &self,
        cwd: &Path,
        limit: usize,
        state: &str,
        query: Option<&str>,
    ) -> Result<Vec<PrStatus>, String>;
    /// Summary, description, author and comments for one request.
    fn pr_detail(&self, cwd: &Path, selector: &str) -> Result<PrDetail, String>;
    fn pr_create(
        &self,
        cwd: &Path,
        title: &str,
        body: &str,
        base: Option<&str>,
    ) -> Result<CreatedItem, String>;
    fn checks(&self, cwd: &Path, selector: &str) -> Result<Vec<CheckItem>, String>;
    fn comment(&self, cwd: &Path, selector: &str, body: &str) -> Result<(), String>;
    fn merge(&self, cwd: &Path, selector: &str, method: MergeMethod) -> Result<String, String>;
    /// List issues. `state` is `open`, `closed` or `all`.
    fn issues(
        &self,
        cwd: &Path,
        limit: usize,
        state: &str,
        query: Option<&str>,
    ) -> Result<Vec<IssueItem>, String>;
    fn issue_create(
        &self,
        cwd: &Path,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<CreatedItem, String>;
}

/// Forge implementation for a parsed remote. Bitbucket, Gitea and Azure DevOps are detected
/// (so `/forge status` can report the remote) but have no backend yet.
pub fn forge_for_remote(remote: &ForgeRemote) -> Result<Box<dyn Forge>, String> {
    match remote.kind {
        ForgeKind::GitHub => Ok(Box::new(GitHubForge)),
        ForgeKind::GitLab => Ok(Box::new(GitLabForge)),
        other => Err(format!(
            "{} remotes are detected but not supported yet; /forge works with GitHub (gh) and GitLab (glab) repositories",
            other.label()
        )),
    }
}

/// Forge for the repository at `cwd`: detected from `origin`, defaulting to GitHub when the
/// directory has no recognized remote (so standalone `/forge ...` keeps working).
pub fn forge_for_cwd(cwd: &Path) -> Result<Box<dyn Forge>, String> {
    match detect_remote(cwd) {
        Some(remote) => forge_for_remote(&remote),
        None => Ok(Box::new(GitHubForge)),
    }
}

/// Maximum number of items accepted by list/search calls.
const MAX_LIMIT: usize = 100;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrStatus {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub url: String,
    pub head_ref: String,
    pub base_ref: String,
    pub mergeable: String,
    pub checks: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct IssueItem {
    pub id: String,
    pub title: String,
    pub state: String,
    pub url: String,
    pub labels: Vec<String>,
    pub assignee: String,
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckItem {
    pub name: String,
    pub status: String,
    pub conclusion: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CreatedItem {
    pub id: String,
    pub title: String,
    pub url: String,
}

fn clamp_limit(limit: usize) -> usize {
    limit.clamp(1, MAX_LIMIT)
}

/// `primary`, or `fallback` when `primary` is empty.
fn or_else_empty(primary: String, fallback: String) -> String {
    if primary.is_empty() {
        fallback
    } else {
        primary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_limits_to_one_through_hundred() {
        assert_eq!(clamp_limit(0), 1);
        assert_eq!(clamp_limit(1), 1);
        assert_eq!(clamp_limit(37), 37);
        assert_eq!(clamp_limit(100), 100);
        assert_eq!(clamp_limit(1000), 100);
    }

    #[test]
    fn or_else_empty_prefers_a_non_empty_primary() {
        assert_eq!(or_else_empty("a".into(), "b".into()), "a");
        assert_eq!(or_else_empty(String::new(), "b".into()), "b");
    }
}
