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

mod adf;
mod azure_devops;
mod bitbucket;
mod edit;
mod format;
mod gitea;
mod github;
mod gitlab;
mod hosted;
mod identity;
mod jira;
mod jira_api;
mod json;
mod lifecycle;
mod linear;
mod linear_api;
mod net;
mod process;
mod project;
mod remote;
mod review;
mod review_gitlab;
mod tracker;

use serde::{Deserialize, Serialize};

pub use adf::{adf_to_text, text_to_adf};
pub use azure_devops::AzureDevOpsClient;
pub use bitbucket::BitbucketClient;
pub use edit::{
    PrEdit, REACTIONS, ReactTarget, diff_names, gitlab_award_name, parse_names, parse_people,
};
pub use format::{format_issue_list, format_pr_list};
pub use gitea::{GiteaClient, normalize_base as gitea_api_base};
pub use hosted::{
    AuthStatus, BranchReview, ChecksSummary, HostedReview, IssueDetail, NewReview, ReviewVerdict,
};
pub use identity::{
    cli_authenticated, cli_available, cli_token, github_api_root, github_status, gitlab_api_root,
    gitlab_status,
};
pub use jira_api::{
    JiraAuth, JiraClient, JiraComment, JiraIdentity, JiraIssueDetail, JiraPage, JiraTransition,
};
pub use linear_api::{
    LinearClient, LinearComment, LinearIdentity, LinearIssue, LinearState, LinearTeam, LinearUpdate,
};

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
    github_issue_detail, github_issues, github_issues_filtered, github_merge, github_pr_create,
    github_pr_detail, github_pr_list, github_pr_list_filtered, github_pr_rows, github_pr_view,
    github_viewer_login, parse_pr_list, parse_pr_rows,
};
pub use gitlab::{
    GitLabForge, gitlab_available, gitlab_checks, gitlab_comment, gitlab_issue_create,
    gitlab_issue_detail, gitlab_issues, gitlab_issues_filtered, gitlab_merge, gitlab_pr_create,
    gitlab_pr_detail, gitlab_pr_list, gitlab_pr_list_filtered, gitlab_pr_rows, gitlab_pr_view,
};
pub use jira::{jira_configured, jira_create_issue, jira_issues};
pub use linear::{linear_configured, linear_create_issue, linear_issues};
pub use project::{
    ProjectField, ProjectFieldOption, ProjectFieldValue, ProjectIteration, ProjectMutationValue,
    ProjectOwnerType, ProjectRef, ProjectRow, ProjectSummary, ProjectTable, ProjectView,
    ProjectViewSummary, clear_project_field, fetch_project_table, github_list_project_views,
    github_list_projects, parse_project_ref, picker_filter_projects, reorder_project_item,
    resolve_project_ref, update_project_field,
};
pub use remote::{ForgeKind, ForgeRemote, detect_remote, parse_remote};
pub use review::{
    github_file_comment, github_pr_auto_merge, github_pr_files, github_pr_threads,
    github_resolve_thread, github_thread_reply, parse_diff_sections, parse_pr_threads,
};
pub use review_gitlab::{
    gitlab_file_comment, gitlab_pr_auto_merge, gitlab_pr_files, gitlab_pr_threads,
    gitlab_resolve_thread, gitlab_thread_reply,
};
pub use tracker::{
    TrackerIssue, TrackerMove, is_tracker, tracker_comment, tracker_issue, tracker_move,
};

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

/// One reaction kind on a comment and how many people used it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reaction {
    /// The host's word (`THUMBS_UP`, `HEART`, ...), or the emoji name GitLab reports.
    pub content: String,
    pub count: u32,
}

/// One comment on a pull/merge request.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommentItem {
    pub author: String,
    pub body: String,
    pub created_at: String,
    pub url: String,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
}

/// A person or team asked to review, or who reviewed.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reviewer {
    pub name: String,
    /// `REQUESTED`, `APPROVED`, `CHANGES_REQUESTED`, `COMMENTED` or `DISMISSED`.
    pub state: String,
}

/// One changed file of a pull/merge request with its patch.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrFile {
    pub path: String,
    /// The previous path of a renamed file (empty otherwise).
    pub old_path: String,
    /// `added`, `modified`, `removed`, `renamed` or `copied`.
    pub status: String,
    pub additions: u32,
    pub deletions: u32,
    /// Unified diff of the file (hunks onward); empty for binary or oversized files.
    pub patch: String,
}

/// One comment inside a review thread.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThreadComment {
    pub id: String,
    pub author: String,
    pub body: String,
    pub created_at: String,
    pub url: String,
    pub reactions: Vec<Reaction>,
}

/// A review thread anchored to a line (or a whole file) of the diff.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReviewThread {
    pub id: String,
    pub path: String,
    /// Line the thread sits on; `None` for a file-level thread.
    pub line: Option<u32>,
    pub resolved: bool,
    /// The code the thread points at changed since it was written.
    pub outdated: bool,
    /// The host lets the viewer resolve this thread.
    pub can_resolve: bool,
    pub comments: Vec<ThreadComment>,
}

/// Review threads and the reactions of the conversation comments.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrThreads {
    pub threads: Vec<ReviewThread>,
    /// Reactions of conversation comments, by comment URL.
    pub comment_reactions: Vec<(String, Vec<Reaction>)>,
    /// Commit the request's head points at (the anchor of a new file comment).
    pub head_oid: String,
}

/// Pull/merge request page data: summary, description, author and comments.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrDetail {
    pub pr: PrStatus,
    pub body: String,
    pub author: String,
    pub comments: Vec<CommentItem>,
    #[serde(default)]
    pub draft: bool,
    /// Merge state word as the host reports it (`CLEAN`, `BLOCKED`, `BEHIND`, `DIRTY`, ...).
    #[serde(default)]
    pub merge_state: String,
    /// `APPROVED`, `CHANGES_REQUESTED`, `REVIEW_REQUIRED` or empty.
    #[serde(default)]
    pub review_decision: String,
    /// The merge method auto-merge is armed with (`merge`, `squash`, `rebase`), when it is.
    #[serde(default)]
    pub auto_merge: Option<String>,
    #[serde(default)]
    pub reviewers: Vec<Reviewer>,
    /// Commit the head points at.
    #[serde(default)]
    pub head_oid: String,
    /// Labels of the issue or pull request.
    #[serde(default)]
    pub labels: Vec<String>,
    /// Logins assigned to the issue or pull request.
    #[serde(default)]
    pub assignees: Vec<String>,
}

/// A task row on the Tasks page: an issue or a pull request from any forge.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum TaskKind {
    #[default]
    Issue,
    PullRequest,
}

/// Unified task row used by the Tasks page.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ForgeTask {
    pub id: String,
    pub title: String,
    pub state: String,
    pub url: String,
    pub labels: Vec<String>,
    /// First assignee (or all, comma separated), kept for the compact views.
    pub assignee: String,
    pub source: String,
    pub kind: TaskKind,
    pub number: Option<u64>,
    /// Login of whoever opened the item.
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub assignees: Vec<String>,
    /// Requested reviewers plus those who already reviewed (pull requests).
    #[serde(default)]
    pub reviewers: Vec<String>,
    /// Review decision word as the host reports it (`APPROVED`, `CHANGES_REQUESTED`, ...).
    #[serde(default)]
    pub review_decision: String,
    /// Checks summary such as `3 passed, 1 failed` (`none` when the head has no checks).
    #[serde(default)]
    pub checks: String,
    /// Merge state word as the host reports it (`CLEAN`, `BLOCKED`, `DIRTY`, ...).
    #[serde(default)]
    pub merge_state: String,
    /// `OPEN`-style `mergeable` word (`MERGEABLE`, `CONFLICTING`, `UNKNOWN`).
    #[serde(default)]
    pub mergeable: String,
    #[serde(default)]
    pub draft: bool,
    /// ISO-8601 time of the last update, as the host sent it.
    #[serde(default)]
    pub updated_at: String,
    /// Source branch of a pull request.
    #[serde(default)]
    pub head_ref: String,
    /// Repository label the row came from (a file name), shown as a chip when several repos
    /// share the list.
    #[serde(default)]
    pub repo: String,
}

/// A pull request with the columns the Tasks page shows.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrRow {
    pub pr: PrStatus,
    pub author: String,
    pub assignees: Vec<String>,
    pub labels: Vec<String>,
    pub reviewers: Vec<String>,
    pub review_decision: String,
    pub draft: bool,
    pub updated_at: String,
    pub merge_state: String,
}

impl PrRow {
    /// A row with no extra columns, from a bare status.
    pub fn from_status(pr: PrStatus) -> Self {
        Self {
            pr,
            ..Self::default()
        }
    }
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
            author: item.author.clone(),
            assignees: item.assignees.clone(),
            updated_at: item.updated_at.clone(),
            ..ForgeTask::default()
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
            checks: pr.checks.clone(),
            mergeable: pr.mergeable.clone(),
            head_ref: pr.head_ref.clone(),
            ..ForgeTask::default()
        })
        .collect()
}

/// Convert pull request rows to task rows for `source`.
pub fn tasks_from_pr_rows(source: &str, rows: &[PrRow]) -> Vec<ForgeTask> {
    rows.iter()
        .map(|row| ForgeTask {
            id: format!("#{}", row.pr.number),
            title: row.pr.title.clone(),
            state: row.pr.state.clone(),
            url: row.pr.url.clone(),
            labels: row.labels.clone(),
            assignee: row.assignees.join(", "),
            source: source.to_owned(),
            kind: TaskKind::PullRequest,
            number: Some(row.pr.number),
            author: row.author.clone(),
            assignees: row.assignees.clone(),
            reviewers: row.reviewers.clone(),
            review_decision: row.review_decision.clone(),
            checks: row.pr.checks.clone(),
            merge_state: row.merge_state.clone(),
            mergeable: row.pr.mergeable.clone(),
            draft: row.draft,
            updated_at: row.updated_at.clone(),
            head_ref: row.pr.head_ref.clone(),
            repo: String::new(),
        })
        .collect()
}

/// What the pull request dialog sends to a forge that creates through its API.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrCreate {
    pub title: String,
    pub body: String,
    /// Target branch; `None` asks the host for its default.
    pub base: Option<String>,
    pub draft: bool,
    /// Logins asked to review.
    pub reviewers: Vec<String>,
}

/// Which lifecycle and review actions a forge offers; a button without its flag stays hidden.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ForgeCaps {
    pub close: bool,
    pub reopen: bool,
    /// Mark a draft ready (and back to draft).
    pub draft: bool,
    pub update_branch: bool,
    pub rerun_checks: bool,
    /// Review threads can be read, replied to and resolved.
    pub threads: bool,
    pub file_comment: bool,
    /// Title and description (and the people the host allows) can be edited.
    pub edit: bool,
    /// The CI log behind a check can be read.
    pub check_log: bool,
}

impl ForgeCaps {
    /// Everything the GitHub and GitLab CLIs offer.
    #[must_use]
    pub const fn cli() -> Self {
        Self {
            close: true,
            reopen: true,
            draft: true,
            update_branch: true,
            rerun_checks: true,
            threads: true,
            file_comment: true,
            edit: true,
            check_log: true,
        }
    }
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
    /// Pull requests with author, assignees, reviewers and update time for the Tasks page.
    /// Hosts that report no extras fall back to the bare list.
    fn pr_rows(
        &self,
        cwd: &Path,
        limit: usize,
        state: &str,
        query: Option<&str>,
    ) -> Result<Vec<PrRow>, String> {
        Ok(self
            .pr_list(cwd, limit, state, query)?
            .into_iter()
            .map(PrRow::from_status)
            .collect())
    }
    fn pr_detail(&self, cwd: &Path, selector: &str) -> Result<PrDetail, String>;
    /// Changed files of request `number` with +/- counts and patches.
    fn pr_files(&self, cwd: &Path, number: u64) -> Result<Vec<PrFile>, String> {
        let _ = (cwd, number);
        Err("changed files are not available for this host".to_owned())
    }
    /// Review threads and comment reactions of request `number`.
    fn pr_threads(&self, cwd: &Path, number: u64) -> Result<PrThreads, String> {
        let _ = (cwd, number);
        Ok(PrThreads::default())
    }
    /// Arm (`enable`) or disarm auto-merge on request `number`.
    fn pr_auto_merge(
        &self,
        cwd: &Path,
        number: u64,
        enable: bool,
        method: MergeMethod,
    ) -> Result<String, String> {
        let _ = (cwd, number, enable, method);
        Err("auto-merge is not available for this host".to_owned())
    }
    /// Change the title, description, labels, assignees or requested reviewers of a
    /// pull/merge request or issue.
    fn edit(
        &self,
        cwd: &Path,
        selector: &str,
        kind: TaskKind,
        edit: &PrEdit,
    ) -> Result<String, String> {
        let _ = (cwd, selector, kind, edit);
        Err("editing is not available for this host".to_owned())
    }
    /// Toggle the viewer's reaction `content` (one of [`REACTIONS`]) on a request, an issue or one
    /// of their comments.
    fn react(&self, cwd: &Path, target: &ReactTarget, content: &str) -> Result<String, String> {
        let _ = (cwd, target, content);
        Err("reactions are not available for this host".to_owned())
    }
    /// Reactions of request or issue `number` and of its comments, by web address.
    fn reactions(
        &self,
        cwd: &Path,
        kind: TaskKind,
        number: u64,
    ) -> Result<Vec<(String, Vec<Reaction>)>, String> {
        let _ = (cwd, kind, number);
        Ok(Vec::new())
    }
    /// Close (`open == false`) or reopen a pull/merge request or issue.
    fn set_open(
        &self,
        cwd: &Path,
        selector: &str,
        kind: TaskKind,
        open: bool,
    ) -> Result<String, String> {
        let _ = (cwd, selector, kind, open);
        Err("closing and reopening is not available for this host".to_owned())
    }
    /// Turn a pull/merge request back into a draft (`draft`) or mark it ready for review.
    fn set_draft(&self, cwd: &Path, selector: &str, draft: bool) -> Result<String, String> {
        let _ = (cwd, selector, draft);
        Err("draft state is not available for this host".to_owned())
    }
    /// Bring the request's branch up to date with its base branch.
    fn update_branch(&self, cwd: &Path, selector: &str) -> Result<String, String> {
        let _ = (cwd, selector);
        Err("updating the branch is not available for this host".to_owned())
    }
    /// Re-run the failed checks of a request.
    fn rerun_checks(&self, cwd: &Path, selector: &str) -> Result<String, String> {
        let _ = (cwd, selector);
        Err("re-running checks is not available for this host".to_owned())
    }
    /// Resolve or reopen a review thread.
    fn pr_resolve_thread(
        &self,
        cwd: &Path,
        number: u64,
        thread_id: &str,
        resolved: bool,
    ) -> Result<(), String> {
        let _ = (cwd, number, thread_id, resolved);
        Err("review threads are not available for this host".to_owned())
    }
    /// Reply in a review thread.
    fn pr_thread_reply(
        &self,
        cwd: &Path,
        number: u64,
        thread_id: &str,
        body: &str,
    ) -> Result<(), String> {
        let _ = (cwd, number, thread_id, body);
        Err("review threads are not available for this host".to_owned())
    }
    /// Comment on a whole file of request `number` (anchored to `head_oid` where the host needs it).
    fn pr_file_comment(
        &self,
        cwd: &Path,
        number: u64,
        head_oid: &str,
        path: &str,
        body: &str,
    ) -> Result<(), String> {
        let _ = (cwd, number, head_oid, path, body);
        Err("file comments are not available for this host".to_owned())
    }
    /// Title, body, author and comments of one issue (`selector` is its number or URL).
    fn issue_detail(&self, cwd: &Path, selector: &str) -> Result<PrDetail, String>;
    fn pr_create(
        &self,
        cwd: &Path,
        title: &str,
        body: &str,
        base: Option<&str>,
    ) -> Result<CreatedItem, String>;
    /// Create a request with the dialog's draft flag and reviewers. The default ignores both;
    /// forges that create through a REST API override it.
    fn pr_create_with(&self, cwd: &Path, new: &PrCreate) -> Result<CreatedItem, String> {
        self.pr_create(cwd, &new.title, &new.body, new.base.as_deref())
    }
    /// Which lifecycle and review actions the host offers.
    fn capabilities(&self) -> ForgeCaps {
        ForgeCaps::cli()
    }
    /// Tail of the CI log behind the check at web address `url`.
    fn check_log(&self, cwd: &Path, url: &str) -> Result<String, String> {
        let _ = (cwd, url);
        Err("CI logs are not available for this host".to_owned())
    }
    fn checks(&self, cwd: &Path, selector: &str) -> Result<Vec<CheckItem>, String>;
    fn comment(&self, cwd: &Path, selector: &str, body: &str) -> Result<(), String>;
    /// Post a comment on an issue (default: same endpoint as a pull request).
    fn issue_comment(&self, cwd: &Path, selector: &str, body: &str) -> Result<(), String> {
        self.comment(cwd, selector, body)
    }
    /// Submit a review verdict on request `number`.
    fn pr_review(
        &self,
        cwd: &Path,
        number: u64,
        verdict: ReviewVerdict,
        body: &str,
    ) -> Result<(), String> {
        let _ = (cwd, number, verdict, body);
        Err("reviewing is not available for this host".to_owned())
    }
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

/// Forge implementation for a parsed remote. GitHub and GitLab drive their CLIs; Bitbucket, Gitea
/// (including self-hosted hosts configured under Settings > Integrations) and Azure DevOps use their
/// REST APIs with the stored credentials.
pub fn forge_for_remote(remote: &ForgeRemote) -> Result<Box<dyn Forge>, String> {
    let hosted = |client: Box<dyn HostedReview>| -> Result<Box<dyn Forge>, String> {
        Ok(Box::new(hosted::HostedForge { client }))
    };
    match remote.kind {
        ForgeKind::GitHub => Ok(Box::new(GitHubForge)),
        ForgeKind::GitLab => Ok(Box::new(GitLabForge)),
        ForgeKind::Bitbucket => hosted(Box::new(BitbucketClient::for_remote(
            &remote.owner,
            &remote.repo,
            &remote.host,
        ))),
        ForgeKind::AzureDevOps => hosted(Box::new(AzureDevOpsClient::for_remote(remote))),
        ForgeKind::Gitea | ForgeKind::Unknown => {
            match GiteaClient::for_remote(&remote.owner, &remote.repo, &remote.host) {
                Some(client) => hosted(Box::new(client)),
                None => Err(format!(
                    "{} is not a connected code host; add it under Settings > Integrations (Gitea/Forgejo base URL and token), or use GitHub (gh) / GitLab (glab)",
                    remote.host
                )),
            }
        }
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

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct IssueItem {
    pub id: String,
    pub title: String,
    pub state: String,
    pub url: String,
    pub labels: Vec<String>,
    pub assignee: String,
    pub source: String,
    /// Login of whoever opened the issue.
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub assignees: Vec<String>,
    /// ISO-8601 time of the last update, as the host sent it.
    #[serde(default)]
    pub updated_at: String,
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
