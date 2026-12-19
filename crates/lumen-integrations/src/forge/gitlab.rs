//! GitLab through the `glab` CLI.

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use super::github::created_from_output;
use super::json::{array, lenient, names, number, object, objects, text};
use super::process::run_cli;
use super::{
    CLI_OUTPUT_CAP, CLI_PROBE_TIMEOUT, CLI_TIMEOUT, CheckItem, CommentItem, CreatedItem, Forge,
    ForgeKind, IssueItem, MergeMethod, PrDetail, PrFile, PrRow, PrStatus, PrThreads, Reviewer,
    clamp_limit, or_else_empty,
};
use crate::codec::percent_encode;
use crate::error::IntegrationsError;

/// Page size requested from GitLab list endpoints.
const PER_PAGE: usize = 100;

pub(super) fn run_glab(cwd: &Path, args: &[&str]) -> Result<String, IntegrationsError> {
    run_cli("glab", args, Some(cwd), CLI_TIMEOUT, CLI_OUTPUT_CAP)
}

/// Whether the `glab` CLI is installed and runnable.
pub fn gitlab_available() -> bool {
    run_cli(
        "glab",
        &["--version"],
        None,
        CLI_PROBE_TIMEOUT,
        CLI_OUTPUT_CAP,
    )
    .is_ok()
}

pub(super) fn non_empty_selector(selector: &str) -> Result<&str, IntegrationsError> {
    let trimmed = selector.trim();
    if trimmed.is_empty() {
        Err("merge request selector is required".to_owned().into())
    } else if trimmed.starts_with('-') || trimmed.chars().any(char::is_control) {
        Err("merge request selector must not start with '-'"
            .to_owned()
            .into())
    } else {
        Ok(trimmed)
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawAuthor {
    #[serde(deserialize_with = "text")]
    username: String,
    #[serde(deserialize_with = "text")]
    name: String,
    #[serde(deserialize_with = "text")]
    login: String,
}

impl RawAuthor {
    fn display(&self) -> String {
        let name = or_else_empty(self.name.clone(), self.username.clone());
        or_else_empty(name, self.login.clone())
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawPipeline {
    #[serde(deserialize_with = "number")]
    id: Option<u64>,
    #[serde(deserialize_with = "text")]
    status: String,
    #[serde(rename = "web_url", deserialize_with = "text")]
    web_url: String,
    #[serde(deserialize_with = "text")]
    url: String,
    #[serde(deserialize_with = "text")]
    sha: String,
    #[serde(deserialize_with = "text")]
    r#ref: String,
}

impl RawPipeline {
    fn url(&self) -> String {
        or_else_empty(self.web_url.clone(), self.url.clone())
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawMr {
    #[serde(deserialize_with = "number")]
    iid: Option<u64>,
    #[serde(deserialize_with = "number")]
    id: Option<u64>,
    #[serde(deserialize_with = "text")]
    title: String,
    #[serde(deserialize_with = "text")]
    state: String,
    #[serde(rename = "web_url", deserialize_with = "text")]
    web_url: String,
    #[serde(deserialize_with = "text")]
    url: String,
    #[serde(rename = "source_branch", deserialize_with = "text")]
    source_branch: String,
    #[serde(rename = "target_branch", deserialize_with = "text")]
    target_branch: String,
    #[serde(rename = "merge_status", deserialize_with = "text")]
    merge_status: String,
    #[serde(rename = "detailed_merge_status", deserialize_with = "text")]
    detailed_merge_status: String,
    #[serde(deserialize_with = "text")]
    description: String,
    #[serde(deserialize_with = "object")]
    author: RawAuthor,
    #[serde(rename = "head_pipeline", deserialize_with = "object")]
    head_pipeline: RawPipeline,
    #[serde(deserialize_with = "text")]
    sha: String,
    #[serde(deserialize_with = "lenient")]
    assignees: Vec<Value>,
    #[serde(deserialize_with = "lenient")]
    reviewers: Vec<Value>,
    #[serde(deserialize_with = "lenient")]
    labels: Vec<Value>,
    #[serde(rename = "updated_at", deserialize_with = "text")]
    updated_at: String,
    #[serde(deserialize_with = "lenient")]
    draft: bool,
    #[serde(rename = "work_in_progress", deserialize_with = "lenient")]
    work_in_progress: bool,
    #[serde(rename = "merge_when_pipeline_succeeds", deserialize_with = "lenient")]
    merge_when_pipeline_succeeds: bool,
}

/// GitLab's `detailed_merge_status` word in the GitHub `mergeStateStatus` vocabulary the page
/// reads: `CLEAN`, `BLOCKED`, `DIRTY`, `DRAFT`, `UNKNOWN`.
fn merge_state_word(raw: &RawMr) -> String {
    let status = or_else_empty(raw.detailed_merge_status.clone(), raw.merge_status.clone());
    match status.trim().to_ascii_lowercase().as_str() {
        "mergeable" | "can_be_merged" => "CLEAN",
        "ci_must_pass"
        | "ci_still_running"
        | "not_approved"
        | "discussions_not_resolved"
        | "blocked_status"
        | "requested_changes"
        | "merge_request_blocked" => "BLOCKED",
        "need_rebase" => "BEHIND",
        "conflict" | "cannot_be_merged" => "DIRTY",
        "draft_status" => "DRAFT",
        _ => "UNKNOWN",
    }
    .to_owned()
}

fn normalize_pr_state(state: &str) -> String {
    match state.trim().to_ascii_lowercase().as_str() {
        "opened" | "open" => "OPEN".to_owned(),
        "closed" => "CLOSED".to_owned(),
        "merged" => "MERGED".to_owned(),
        "locked" => "LOCKED".to_owned(),
        other => other.to_ascii_uppercase(),
    }
}

fn mergeable_label(raw: &RawMr) -> String {
    let raw = or_else_empty(raw.detailed_merge_status.clone(), raw.merge_status.clone());
    match raw.trim().to_ascii_lowercase().as_str() {
        "" => "UNKNOWN".to_owned(),
        "can_be_merged"
        | "mergeable"
        | "ci_must_pass"
        | "ci_still_running"
        | "not_approved"
        | "discussions_not_resolved"
        | "merge_when_pipeline_succeeds" => "MERGEABLE".to_owned(),
        "cannot_be_merged" | "conflict" | "draft_status" | "not_open" => "CONFLICT".to_owned(),
        "checking" | "preparing" | "unchecked" => "UNKNOWN".to_owned(),
        other => other.to_ascii_uppercase(),
    }
}

fn pipeline_summary(status: &str) -> String {
    match status.trim().to_ascii_lowercase().as_str() {
        "" => "none".to_owned(),
        "success" => "1 passed".to_owned(),
        "failed" | "canceled" | "cancelled" => "1 failed".to_owned(),
        _ => "1 pending".to_owned(),
    }
}

impl From<RawMr> for PrStatus {
    fn from(raw: RawMr) -> Self {
        let mergeable = mergeable_label(&raw);
        let checks = pipeline_summary(&raw.head_pipeline.status);
        Self {
            number: raw.iid.or(raw.id).unwrap_or(0),
            title: raw.title,
            state: normalize_pr_state(&raw.state),
            url: or_else_empty(raw.web_url, raw.url),
            head_ref: raw.source_branch,
            base_ref: raw.target_branch,
            mergeable,
            checks,
        }
    }
}

/// Parse a `glab api` merge request JSON array with the Tasks-page columns.
pub(super) fn parse_gitlab_pr_rows(json: &str) -> Vec<PrRow> {
    objects::<RawMr>(array(json))
        .into_iter()
        .map(|raw| {
            let author = raw.author.display();
            let assignees: Vec<String> = authors(&raw.assignees);
            let reviewers: Vec<String> = authors(&raw.reviewers);
            let labels = names(&raw.labels, "name");
            let draft = raw.draft || raw.work_in_progress;
            let updated_at = raw.updated_at.clone();
            let merge_state = merge_state_word(&raw);
            PrRow {
                pr: PrStatus::from(raw),
                author,
                assignees,
                labels,
                reviewers,
                review_decision: String::new(),
                draft,
                updated_at,
                merge_state,
            }
        })
        .collect()
}

/// Display names of GitLab user objects.
fn authors(entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| serde_json::from_value::<RawAuthor>(entry.clone()).ok())
        .map(|author| author.display())
        .filter(|name| !name.is_empty())
        .collect()
}

/// List merge requests with the Tasks-page columns.
pub fn gitlab_pr_rows(
    cwd: &Path,
    limit: usize,
    state: &str,
    query: Option<&str>,
) -> Result<Vec<PrRow>, IntegrationsError> {
    let per_page = clamp_limit(limit);
    let state = gl_state(state, true);
    let mut endpoint = format!("projects/:id/merge_requests?state={state}&per_page={per_page}");
    if let Some(query) = query.map(str::trim).filter(|query| !query.is_empty()) {
        endpoint.push_str("&search=");
        endpoint.push_str(&percent_encode(query));
    }
    Ok(parse_gitlab_pr_rows(&run_glab(cwd, &["api", &endpoint])?))
}

/// Parse a `glab api` merge request JSON array defensively.
pub(super) fn parse_gitlab_pr_list(json: &str) -> Vec<PrStatus> {
    objects::<RawMr>(array(json))
        .into_iter()
        .map(PrStatus::from)
        .collect()
}

fn gl_state(state: &str, allow_merged: bool) -> &'static str {
    match state.trim().to_ascii_lowercase().as_str() {
        "closed" => "closed",
        "merged" if allow_merged => "merged",
        "merged" => "closed",
        "all" => "all",
        _ => "opened",
    }
}

/// List merge requests for the repository at `cwd` (open only).
pub fn gitlab_pr_list(cwd: &Path, limit: usize) -> Result<Vec<PrStatus>, IntegrationsError> {
    gitlab_pr_list_filtered(cwd, limit, "open", None)
}

/// List merge requests with a state filter (`open`, `closed`, `merged`, `all`) and search.
pub fn gitlab_pr_list_filtered(
    cwd: &Path,
    limit: usize,
    state: &str,
    query: Option<&str>,
) -> Result<Vec<PrStatus>, IntegrationsError> {
    let per_page = clamp_limit(limit);
    let state = gl_state(state, true);
    let mut endpoint = format!("projects/:id/merge_requests?state={state}&per_page={per_page}");
    if let Some(query) = query.map(str::trim).filter(|query| !query.is_empty()) {
        endpoint.push_str("&search=");
        endpoint.push_str(&percent_encode(query));
    }
    let stdout = run_glab(cwd, &["api", &endpoint])?;
    Ok(parse_gitlab_pr_list(&stdout))
}

/// Resolve an MR selector (IID, URL ending in the IID, or source branch) to the IID.
pub(super) fn resolve_mr_iid(cwd: &Path, selector: &str) -> Result<String, IntegrationsError> {
    let selector = non_empty_selector(selector)?;
    if selector.chars().all(|c| c.is_ascii_digit()) {
        return Ok(selector.to_owned());
    }
    if selector.starts_with("http://") || selector.starts_with("https://") {
        let tail = selector
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("");
        if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
            return Ok(tail.to_owned());
        }
    }
    let endpoint = format!(
        "projects/:id/merge_requests?source_branch={}&state=all&per_page=1",
        percent_encode(selector)
    );
    let stdout = run_glab(cwd, &["api", &endpoint])?;
    let found = objects::<RawMr>(array(&stdout))
        .into_iter()
        .next()
        .and_then(|raw| raw.iid.or(raw.id));
    found
        .map(|iid| iid.to_string())
        .ok_or_else(|| format!("no merge request found for '{selector}'"))
        .map_err(IntegrationsError::from)
}

fn fetch_mr(cwd: &Path, iid: &str) -> Result<RawMr, IntegrationsError> {
    let endpoint = format!("projects/:id/merge_requests/{iid}");
    let stdout = run_glab(cwd, &["api", &endpoint])?;
    let value: Value =
        serde_json::from_str(&stdout).map_err(|err| format!("invalid glab MR JSON: {err}"))?;
    serde_json::from_value(value)
        .map_err(|err| format!("invalid glab MR JSON: {err}"))
        .map_err(IntegrationsError::from)
}

/// View a single merge request by IID, URL or source branch.
pub fn gitlab_pr_view(cwd: &Path, selector: &str) -> Result<PrStatus, IntegrationsError> {
    let iid = resolve_mr_iid(cwd, selector)?;
    Ok(PrStatus::from(fetch_mr(cwd, &iid)?))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawNote {
    #[serde(deserialize_with = "object")]
    author: RawAuthor,
    #[serde(deserialize_with = "text")]
    body: String,
    #[serde(rename = "created_at", deserialize_with = "text")]
    created_at: String,
    #[serde(deserialize_with = "lenient")]
    system: bool,
}

impl From<RawNote> for CommentItem {
    fn from(raw: RawNote) -> Self {
        Self {
            author: raw.author.display(),
            body: raw.body,
            created_at: raw.created_at,
            url: String::new(),
            reactions: Vec::new(),
        }
    }
}

/// Merge request summary, description, author and comments.
pub fn gitlab_pr_detail(cwd: &Path, selector: &str) -> Result<PrDetail, IntegrationsError> {
    let iid = resolve_mr_iid(cwd, selector)?;
    let raw = fetch_mr(cwd, &iid)?;
    let description = raw.description.clone();
    let author = raw.author.display();
    let draft = raw.draft || raw.work_in_progress;
    let merge_state = merge_state_word(&raw);
    let reviewers: Vec<Reviewer> = authors(&raw.reviewers)
        .into_iter()
        .map(|name| Reviewer {
            name,
            state: "REQUESTED".to_owned(),
        })
        .collect();
    let auto_merge = raw.merge_when_pipeline_succeeds.then(|| "merge".to_owned());
    let head_oid = raw.sha.clone();
    let pr = PrStatus::from(raw);
    let endpoint = format!(
        "projects/:id/merge_requests/{iid}/notes?per_page={PER_PAGE}&sort=asc&order_by=created_at"
    );
    let stdout = run_glab(cwd, &["api", &endpoint])?;
    let comments = objects::<RawNote>(array(&stdout))
        .into_iter()
        .filter(|note| !note.system && !note.body.is_empty())
        .map(CommentItem::from)
        .collect();
    Ok(PrDetail {
        pr,
        body: description,
        author,
        comments,
        draft,
        merge_state,
        review_decision: String::new(),
        auto_merge,
        reviewers,
        head_oid,
    })
}

/// Issue title, description, author and comments, in the merge request detail shape.
pub fn gitlab_issue_detail(cwd: &Path, selector: &str) -> Result<PrDetail, IntegrationsError> {
    let iid = non_empty_selector(selector)?
        .trim_start_matches('#')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_owned();
    if iid.is_empty() || !iid.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("not an issue number: '{selector}'").into());
    }
    let endpoint = format!("projects/:id/issues/{iid}");
    let stdout = run_glab(cwd, &["api", &endpoint])?;
    let value: Value =
        serde_json::from_str(&stdout).map_err(|err| format!("invalid glab issue JSON: {err}"))?;
    let raw: RawIssue =
        serde_json::from_value(value).map_err(|err| format!("invalid glab issue JSON: {err}"))?;
    let author = raw.author.display();
    let description = raw.description.clone();
    let item = IssueItem::from(raw);
    let notes_endpoint =
        format!("projects/:id/issues/{iid}/notes?per_page={PER_PAGE}&sort=asc&order_by=created_at");
    let notes = run_glab(cwd, &["api", &notes_endpoint])?;
    let comments = objects::<RawNote>(array(&notes))
        .into_iter()
        .filter(|note| !note.system && !note.body.is_empty())
        .map(CommentItem::from)
        .collect();
    Ok(PrDetail {
        pr: PrStatus {
            number: iid.parse().unwrap_or(0),
            title: item.title,
            state: item.state,
            url: item.url,
            ..PrStatus::default()
        },
        body: description,
        author,
        comments,
        ..PrDetail::default()
    })
}

/// Create a merge request with `glab mr create`.
pub fn gitlab_pr_create(
    cwd: &Path,
    title: &str,
    body: &str,
    base: Option<&str>,
) -> Result<CreatedItem, IntegrationsError> {
    if title.trim().is_empty() {
        return Err("merge request title is required".to_owned().into());
    }
    let mut args = vec![
        "mr",
        "create",
        "--title",
        title,
        "--description",
        body,
        "--yes",
    ];
    if let Some(base) = base.map(str::trim).filter(|base| !base.is_empty()) {
        args.extend(["--target-branch", base]);
    }
    Ok(created_from_output(title, &run_glab(cwd, &args)?))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawJob {
    #[serde(deserialize_with = "text")]
    name: String,
    #[serde(deserialize_with = "text")]
    status: String,
    #[serde(rename = "web_url", deserialize_with = "text")]
    web_url: String,
    #[serde(deserialize_with = "text")]
    url: String,
    #[serde(deserialize_with = "text")]
    stage: String,
}

fn gl_job_conclusion(status: &str) -> &'static str {
    match status.trim().to_ascii_lowercase().as_str() {
        "success" => "SUCCESS",
        "failed" => "FAILURE",
        "canceled" | "cancelled" => "CANCELLED",
        "skipped" => "SKIPPED",
        "manual" => "MANUAL",
        "running" => "IN_PROGRESS",
        "pending" => "PENDING",
        "created" | "preparing" | "waiting_for_resource" | "scheduled" => "QUEUED",
        _ => "PENDING",
    }
}

fn gl_job_phase(status: &str) -> &'static str {
    match status.trim().to_ascii_lowercase().as_str() {
        "success" | "failed" | "canceled" | "cancelled" | "skipped" | "manual" => "completed",
        "running" => "in_progress",
        _ => "pending",
    }
}

impl From<RawJob> for CheckItem {
    fn from(raw: RawJob) -> Self {
        let conclusion = gl_job_conclusion(&raw.status);
        let status = gl_job_phase(&raw.status);
        Self {
            name: if raw.stage.is_empty() {
                raw.name
            } else {
                format!("{} · {}", raw.stage, raw.name)
            },
            status: status.to_owned(),
            conclusion: conclusion.to_owned(),
            url: or_else_empty(raw.web_url, raw.url),
        }
    }
}

/// Pipeline jobs for a merge request; falls back to the recent pipeline list when no jobs exist.
pub fn gitlab_checks(cwd: &Path, selector: &str) -> Result<Vec<CheckItem>, IntegrationsError> {
    let iid = resolve_mr_iid(cwd, selector)?;
    let mr = fetch_mr(cwd, &iid)?;
    if let Some(pipeline_id) = mr.head_pipeline.id {
        let endpoint = format!("projects/:id/pipelines/{pipeline_id}/jobs?per_page={PER_PAGE}");
        let stdout = run_glab(cwd, &["api", &endpoint])?;
        let jobs: Vec<CheckItem> = objects::<RawJob>(array(&stdout))
            .into_iter()
            .map(CheckItem::from)
            .collect();
        if !jobs.is_empty() {
            return Ok(jobs);
        }
    }
    let endpoint = format!("projects/:id/merge_requests/{iid}/pipelines?per_page=5");
    let stdout = run_glab(cwd, &["api", &endpoint])?;
    Ok(objects::<RawPipeline>(array(&stdout))
        .into_iter()
        .map(|pipeline| {
            let status = gl_job_phase(&pipeline.status);
            let conclusion = gl_job_conclusion(&pipeline.status);
            CheckItem {
                name: pipeline
                    .id
                    .map_or_else(|| "pipeline".to_owned(), |id| format!("pipeline #{id}")),
                status: status.to_owned(),
                conclusion: conclusion.to_owned(),
                url: pipeline.url(),
            }
        })
        .collect())
}

/// Post a comment on a merge request with `glab mr note`.
pub fn gitlab_comment(cwd: &Path, selector: &str, body: &str) -> Result<(), IntegrationsError> {
    if body.trim().is_empty() {
        return Err("comment body is required".to_owned().into());
    }
    let iid = resolve_mr_iid(cwd, selector)?;
    run_glab(cwd, &["mr", "note", &iid, "-m", body])?;
    Ok(())
}

/// Merge a merge request with `glab mr merge`.
pub fn gitlab_merge(
    cwd: &Path,
    selector: &str,
    method: MergeMethod,
) -> Result<String, IntegrationsError> {
    if method == MergeMethod::Rebase {
        return Err(
            "GitLab merge uses the project's merge method; rebase merge is not available via glab"
                .to_owned()
                .into(),
        );
    }
    let iid = resolve_mr_iid(cwd, selector)?;
    let mut args = vec!["mr", "merge", iid.as_str(), "--yes"];
    if method == MergeMethod::Squash {
        args.push("--squash");
    }
    let stdout = run_glab(cwd, &args)?;
    let trimmed = stdout.trim();
    Ok(if trimmed.is_empty() {
        format!("Merged MR !{iid}")
    } else {
        trimmed.to_owned()
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawIssue {
    #[serde(deserialize_with = "number")]
    iid: Option<u64>,
    #[serde(deserialize_with = "number")]
    id: Option<u64>,
    #[serde(deserialize_with = "text")]
    title: String,
    #[serde(deserialize_with = "text")]
    state: String,
    #[serde(rename = "web_url", deserialize_with = "text")]
    web_url: String,
    #[serde(deserialize_with = "text")]
    url: String,
    #[serde(deserialize_with = "lenient")]
    labels: Vec<Value>,
    #[serde(deserialize_with = "object")]
    assignee: RawAuthor,
    #[serde(deserialize_with = "lenient")]
    assignees: Vec<Value>,
    #[serde(deserialize_with = "object")]
    author: RawAuthor,
    #[serde(rename = "updated_at", deserialize_with = "text")]
    updated_at: String,
    #[serde(deserialize_with = "text")]
    description: String,
}

impl From<RawIssue> for IssueItem {
    fn from(raw: RawIssue) -> Self {
        let state = match raw.state.trim().to_ascii_lowercase().as_str() {
            "opened" | "open" => "OPEN".to_owned(),
            "closed" => "CLOSED".to_owned(),
            other => other.to_ascii_uppercase(),
        };
        Self {
            id: raw
                .iid
                .or(raw.id)
                .map(|id| id.to_string())
                .unwrap_or_default(),
            title: raw.title,
            state,
            url: or_else_empty(raw.web_url, raw.url),
            labels: names(&raw.labels, "name"),
            assignees: {
                let list = authors(&raw.assignees);
                if list.is_empty() {
                    Some(raw.assignee.display())
                        .filter(|name| !name.is_empty())
                        .into_iter()
                        .collect()
                } else {
                    list
                }
            },
            assignee: raw.assignee.display(),
            source: "gitlab".to_owned(),
            author: raw.author.display(),
            updated_at: raw.updated_at,
        }
    }
}

/// List merge request / repository issues with a state filter and optional search.
pub fn gitlab_issues_filtered(
    cwd: &Path,
    limit: usize,
    state: &str,
    query: Option<&str>,
) -> Result<Vec<IssueItem>, IntegrationsError> {
    let per_page = clamp_limit(limit);
    let state = gl_state(state, false);
    let mut endpoint = format!("projects/:id/issues?state={state}&per_page={per_page}");
    if let Some(query) = query.map(str::trim).filter(|query| !query.is_empty()) {
        endpoint.push_str("&search=");
        endpoint.push_str(&percent_encode(query));
    }
    let stdout = run_glab(cwd, &["api", &endpoint])?;
    Ok(objects::<RawIssue>(array(&stdout))
        .into_iter()
        .map(IssueItem::from)
        .collect())
}

/// List repository issues (open only).
pub fn gitlab_issues(
    cwd: &Path,
    limit: usize,
    query: Option<&str>,
) -> Result<Vec<IssueItem>, IntegrationsError> {
    gitlab_issues_filtered(cwd, limit, "open", query)
}

/// Create a repository issue with `glab issue create`.
pub fn gitlab_issue_create(
    cwd: &Path,
    title: &str,
    body: &str,
    labels: &[String],
) -> Result<CreatedItem, IntegrationsError> {
    if title.trim().is_empty() {
        return Err("issue title is required".to_owned().into());
    }
    let mut args = vec![
        "issue",
        "create",
        "--title",
        title,
        "--description",
        body,
        "--yes",
    ];
    for label in labels
        .iter()
        .map(|label| label.trim())
        .filter(|label| !label.is_empty())
    {
        args.extend(["--label", label]);
    }
    Ok(created_from_output(title, &run_glab(cwd, &args)?))
}

/// GitLab forge backend using the `glab` CLI.
#[derive(Clone, Copy, Debug, Default)]
pub struct GitLabForge;

impl Forge for GitLabForge {
    fn pr_files(&self, cwd: &Path, number: u64) -> Result<Vec<PrFile>, String> {
        super::review_gitlab::gitlab_pr_files(cwd, number).map_err(String::from)
    }

    fn pr_threads(&self, cwd: &Path, number: u64) -> Result<PrThreads, String> {
        super::review_gitlab::gitlab_pr_threads(cwd, number).map_err(String::from)
    }

    fn pr_auto_merge(
        &self,
        cwd: &Path,
        number: u64,
        enable: bool,
        method: MergeMethod,
    ) -> Result<String, String> {
        super::review_gitlab::gitlab_pr_auto_merge(cwd, number, enable, method)
            .map_err(String::from)
    }

    fn pr_resolve_thread(
        &self,
        cwd: &Path,
        number: u64,
        thread_id: &str,
        resolved: bool,
    ) -> Result<(), String> {
        super::review_gitlab::gitlab_resolve_thread(cwd, number, thread_id, resolved)
            .map_err(String::from)
    }

    fn pr_thread_reply(
        &self,
        cwd: &Path,
        number: u64,
        thread_id: &str,
        body: &str,
    ) -> Result<(), String> {
        super::review_gitlab::gitlab_thread_reply(cwd, number, thread_id, body)
            .map_err(String::from)
    }

    fn pr_file_comment(
        &self,
        cwd: &Path,
        number: u64,
        head_oid: &str,
        path: &str,
        body: &str,
    ) -> Result<(), String> {
        super::review_gitlab::gitlab_file_comment(cwd, number, head_oid, path, body)
            .map_err(String::from)
    }

    fn kind(&self) -> ForgeKind {
        ForgeKind::GitLab
    }

    fn available(&self) -> bool {
        gitlab_available()
    }

    fn pr_list(
        &self,
        cwd: &Path,
        limit: usize,
        state: &str,
        query: Option<&str>,
    ) -> Result<Vec<PrStatus>, String> {
        gitlab_pr_list_filtered(cwd, limit, state, query).map_err(String::from)
    }

    fn pr_rows(
        &self,
        cwd: &Path,
        limit: usize,
        state: &str,
        query: Option<&str>,
    ) -> Result<Vec<PrRow>, String> {
        gitlab_pr_rows(cwd, limit, state, query).map_err(String::from)
    }

    fn pr_detail(&self, cwd: &Path, selector: &str) -> Result<PrDetail, String> {
        gitlab_pr_detail(cwd, selector).map_err(String::from)
    }

    fn issue_detail(&self, cwd: &Path, selector: &str) -> Result<PrDetail, String> {
        gitlab_issue_detail(cwd, selector).map_err(String::from)
    }

    fn pr_create(
        &self,
        cwd: &Path,
        title: &str,
        body: &str,
        base: Option<&str>,
    ) -> Result<CreatedItem, String> {
        gitlab_pr_create(cwd, title, body, base).map_err(String::from)
    }

    fn checks(&self, cwd: &Path, selector: &str) -> Result<Vec<CheckItem>, String> {
        gitlab_checks(cwd, selector).map_err(String::from)
    }

    fn comment(&self, cwd: &Path, selector: &str, body: &str) -> Result<(), String> {
        gitlab_comment(cwd, selector, body).map_err(String::from)
    }

    fn merge(&self, cwd: &Path, selector: &str, method: MergeMethod) -> Result<String, String> {
        gitlab_merge(cwd, selector, method).map_err(String::from)
    }

    fn issues(
        &self,
        cwd: &Path,
        limit: usize,
        state: &str,
        query: Option<&str>,
    ) -> Result<Vec<IssueItem>, String> {
        gitlab_issues_filtered(cwd, limit, state, query).map_err(String::from)
    }

    fn issue_create(
        &self,
        cwd: &Path,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<CreatedItem, String> {
        gitlab_issue_create(cwd, title, body, labels).map_err(String::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_gitlab_pr_rows_reads_people_labels_and_merge_state() {
        let rows = parse_gitlab_pr_rows(
            &json!([{
                "iid": 9, "title": "Retry", "state": "opened", "web_url": "u",
                "author": {"username": "mira"},
                "assignees": [{"username": "jun"}],
                "reviewers": [{"username": "ana"}, {"name": "Bo"}],
                "labels": ["bug"],
                "updated_at": "2026-12-19T10:00:00Z",
                "draft": false, "work_in_progress": true,
                "detailed_merge_status": "ci_must_pass",
                "head_pipeline": {"status": "failed"}
            }])
            .to_string(),
        );
        let row = &rows[0];
        assert_eq!(row.pr.number, 9);
        assert_eq!(row.author, "mira");
        assert_eq!(row.assignees, vec!["jun"]);
        assert_eq!(row.reviewers, vec!["ana", "Bo"]);
        assert_eq!(row.labels, vec!["bug"]);
        assert!(row.draft);
        assert_eq!(row.merge_state, "BLOCKED");
        assert_eq!(row.pr.checks, "1 failed");
        assert_eq!(row.updated_at, "2026-12-19T10:00:00Z");
    }

    #[test]
    fn parses_gitlab_merge_requests_defensively() {
        let parsed = parse_gitlab_pr_list(
            r#"[
                {
                    "iid": 12,
                    "title": "GitLab MRs",
                    "state": "opened",
                    "web_url": "https://gitlab.com/acme/lumen/-/merge_requests/12",
                    "source_branch": "feat/gitlab",
                    "target_branch": "main",
                    "detailed_merge_status": "mergeable",
                    "head_pipeline": {"id": 7, "status": "success", "web_url": "https://gitlab.com/p/7"}
                },
                {
                    "iid": 13,
                    "title": "WIP",
                    "state": "closed",
                    "merge_status": "cannot_be_merged",
                    "head_pipeline": null
                },
                {"title": "No iid"},
                null,
                "junk"
            ]"#,
        );
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].number, 12);
        assert_eq!(parsed[0].title, "GitLab MRs");
        assert_eq!(parsed[0].state, "OPEN");
        assert_eq!(parsed[0].head_ref, "feat/gitlab");
        assert_eq!(parsed[0].base_ref, "main");
        assert_eq!(parsed[0].mergeable, "MERGEABLE");
        assert_eq!(parsed[0].checks, "1 passed");
        assert_eq!(parsed[1].number, 13);
        assert_eq!(parsed[1].state, "CLOSED");
        assert_eq!(parsed[1].mergeable, "CONFLICT");
        assert_eq!(parsed[1].checks, "none");
        assert_eq!(parsed[2].number, 0);
    }

    #[test]
    fn maps_gitlab_jobs_and_issues() {
        let job: RawJob = serde_json::from_value(json!({
            "name": "test",
            "stage": "verify",
            "status": "failed",
            "web_url": "https://gitlab.com/j/1"
        }))
        .unwrap_or_default();
        let check = CheckItem::from(job);
        assert_eq!(check.name, "verify · test");
        assert_eq!(check.status, "completed");
        assert_eq!(check.conclusion, "FAILURE");
        assert_eq!(check.url, "https://gitlab.com/j/1");

        let running = CheckItem::from(RawJob {
            name: "lint".into(),
            status: "running".into(),
            ..RawJob::default()
        });
        assert_eq!(running.status, "in_progress");
        assert_eq!(running.conclusion, "IN_PROGRESS");

        let issue = IssueItem::from(RawIssue {
            iid: Some(4),
            title: "Crash".into(),
            state: "opened".into(),
            web_url: "https://gitlab.com/i/4".into(),
            labels: vec![json!("bug"), json!({"name": "ui"})],
            assignee: RawAuthor {
                username: "alice".into(),
                name: "Alice".into(),
                ..RawAuthor::default()
            },
            ..RawIssue::default()
        });
        assert_eq!(issue.id, "4");
        assert_eq!(issue.state, "OPEN");
        assert_eq!(issue.labels, vec!["bug".to_string(), "ui".to_string()]);
        assert_eq!(issue.assignee, "Alice");
        assert_eq!(issue.source, "gitlab");
    }

    #[test]
    fn glab_commands_reject_bad_input_and_missing_directory() {
        let missing = Path::new("/definitely/not/a/dir/lumen");
        let err = gitlab_pr_list(missing, 5)
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert_eq!(
            err,
            "working directory not found: /definitely/not/a/dir/lumen"
        );
        assert!(gitlab_pr_create(missing, " ", "", None).is_err());
        assert!(gitlab_pr_view(missing, "").is_err());
        assert!(gitlab_comment(missing, "-bad", "hi").is_err());
        assert!(gitlab_merge(missing, "1", MergeMethod::Rebase).is_err());
        assert!(gitlab_merge(missing, "1", MergeMethod::Merge).is_err());
    }

    #[cfg(unix)]
    const STUB_GLAB: &str = r#"#!/bin/sh
case "$1" in
  --version) echo "glab 1.0";;
  api)
    case "$2" in
      *merge_requests/12/notes*)
        echo '[{"author":{"name":"Bob"},"body":"Looks good","created_at":"2026-01-01T00:00:00Z","system":false},{"author":{"name":"bot"},"body":"changed","system":true}]';;
      *merge_requests/12*)
        echo '{"iid":12,"title":"GitLab MRs","state":"opened","web_url":"https://gitlab.com/acme/lumen/-/merge_requests/12","source_branch":"feat/glab","target_branch":"main","detailed_merge_status":"mergeable","description":"Adds glab support","author":{"name":"Alice","username":"alice"},"head_pipeline":{"id":9,"status":"success","web_url":"https://gitlab.com/p/9"}}';;
      *pipelines/9/jobs*)
        echo '[{"name":"test","stage":"verify","status":"success","web_url":"https://gitlab.com/j/1"}]';;
      *merge_requests*)
        echo '[{"iid":12,"title":"GitLab MRs","state":"opened","web_url":"https://gitlab.com/acme/lumen/-/merge_requests/12","source_branch":"feat/glab","target_branch":"main","detailed_merge_status":"mergeable","head_pipeline":{"id":9,"status":"success"}}]';;
      *issues*)
        echo '[{"iid":4,"title":"Crash","state":"opened","web_url":"https://gitlab.com/i/4","labels":["bug"],"assignee":{"name":"Alice"}}]';;
      *) echo "unexpected api endpoint: $2" >&2; exit 1;;
    esac;;
  mr)
    case "$2" in
      merge) echo "Merged MR !12";;
      note) echo "ok";;
      create) echo "https://gitlab.com/acme/lumen/-/merge_requests/13";;
      *) echo "unexpected mr command: $2" >&2; exit 1;;
    esac;;
  issue)
    case "$2" in
      create) echo "https://gitlab.com/acme/lumen/-/issues/5";;
      *) echo "unexpected issue command: $2" >&2; exit 1;;
    esac;;
  *) echo "unexpected glab args: $*" >&2; exit 1;;
esac
"#;

    #[cfg(unix)]
    fn git(dir: &Path, args: &[&str]) -> bool {
        std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    #[cfg(unix)]
    #[test]
    fn stub_glab_cli_on_path_flows() {
        if let Some(dir) = std::env::var_os("LUMEN_STUB_GLAB_DIR") {
            stub_glab_child(Path::new(&dir));
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("lumen-glab-stub-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bin = dir.join("bin");
        let repo = dir.join("repo");
        assert!(std::fs::create_dir_all(&bin).is_ok());
        assert!(std::fs::create_dir_all(&repo).is_ok());
        let glab = bin.join("glab");
        assert!(std::fs::write(&glab, STUB_GLAB).is_ok());
        let _ = std::fs::set_permissions(&glab, std::fs::Permissions::from_mode(0o755));
        assert!(git(&repo, &["init", "-q"]));
        assert!(git(
            &repo,
            &[
                "remote",
                "add",
                "origin",
                "https://gitlab.com/acme/lumen.git"
            ]
        ));
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut joined = std::ffi::OsString::from(&bin);
        joined.push(":");
        joined.push(&path);
        let exe = std::env::current_exe().unwrap_or_default();
        let output = std::process::Command::new(exe)
            .arg("--exact")
            .arg("forge::gitlab::tests::stub_glab_cli_on_path_flows")
            .arg("--nocapture")
            .env("PATH", joined)
            .env("LUMEN_STUB_GLAB_DIR", &dir)
            .output();
        let _ = std::fs::remove_dir_all(&dir);
        match output {
            Ok(output) => assert!(
                output.status.success(),
                "stub child failed:\n{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
            Err(err) => panic!("failed to spawn stub test process: {err}"),
        }
    }

    #[cfg(unix)]
    fn stub_glab_child(dir: &Path) {
        let repo = dir.join("repo");
        let cwd = repo.as_path();
        assert!(gitlab_available());
        let prs = gitlab_pr_list(cwd, 5).unwrap_or_default();
        assert_eq!(prs.len(), 1);
        assert_eq!(prs[0].number, 12);
        assert_eq!(prs[0].mergeable, "MERGEABLE");
        assert_eq!(prs[0].checks, "1 passed");

        let detail = gitlab_pr_detail(cwd, "12").unwrap_or_default();
        assert_eq!(detail.body, "Adds glab support");
        assert_eq!(detail.author, "Alice");
        assert_eq!(detail.comments.len(), 1);
        assert_eq!(detail.comments[0].author, "Bob");
        assert_eq!(detail.comments[0].body, "Looks good");

        let checks = gitlab_checks(cwd, "12").unwrap_or_default();
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].name, "verify · test");
        assert_eq!(checks[0].conclusion, "SUCCESS");

        assert!(gitlab_comment(cwd, "12", "hello").is_ok());
        let merged = gitlab_merge(cwd, "12", MergeMethod::Squash).unwrap_or_default();
        assert!(merged.contains("Merged"), "{merged}");
        assert!(gitlab_merge(cwd, "12", MergeMethod::Rebase).is_err());

        let created = gitlab_pr_create(cwd, "New MR", "body", Some("main")).unwrap_or_default();
        assert_eq!(created.id, "13");
        assert!(created.url.ends_with("/13"));

        let issues = gitlab_issues(cwd, 5, Some("crash")).unwrap_or_default();
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].id, "4");
        assert_eq!(issues[0].labels, vec!["bug".to_string()]);
        let issue =
            gitlab_issue_create(cwd, "New issue", "body", &["bug".into()]).unwrap_or_default();
        assert_eq!(issue.id, "5");

        let forge = GitLabForge;
        assert_eq!(forge.kind(), ForgeKind::GitLab);
        assert_eq!(
            forge
                .pr_list(cwd, 5, "open", None)
                .unwrap_or_default()
                .len(),
            1
        );
        assert_eq!(forge.checks(cwd, "12").unwrap_or_default().len(), 1);
        assert_eq!(
            forge.issues(cwd, 5, "open", None).unwrap_or_default().len(),
            1
        );
    }

    #[test]
    fn normalizes_mergeable_and_pipeline_summaries() {
        assert_eq!(pipeline_summary("failed"), "1 failed");
        assert_eq!(pipeline_summary("running"), "1 pending");
        assert_eq!(pipeline_summary(""), "none");
        assert_eq!(gl_job_conclusion("skipped"), "SKIPPED");
        assert_eq!(gl_job_phase("manual"), "completed");
        assert_eq!(gl_state("merged", true), "merged");
        assert_eq!(gl_state("merged", false), "closed");
        assert_eq!(normalize_pr_state("merged"), "MERGED");
    }
}
