//! GitHub through the `gh` CLI.

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use super::PrRow;
use super::json::{array, lenient, names, number, object, objects, text};
use super::process::run_cli;
use super::{
    CLI_OUTPUT_CAP, CLI_PROBE_TIMEOUT, CLI_TIMEOUT, CheckItem, CommentItem, CreatedItem, Forge,
    ForgeKind, IssueItem, MergeMethod, PrDetail, PrStatus, Reviewer, clamp_limit, or_else_empty,
};
use crate::error::IntegrationsError;

const PR_JSON_FIELDS: &str =
    "number,title,state,url,headRefName,baseRefName,mergeable,statusCheckRollup";
/// Extra `gh pr list` columns for the Tasks page.
const PR_ROW_EXTRA_FIELDS: &str = "author,assignees,labels,reviewRequests,latestReviews,reviewDecision,isDraft,updatedAt,mergeStateStatus";
/// Extra `gh pr view` columns of the page: merge state, reviewers and auto-merge.
const PR_DETAIL_EXTRA_FIELDS: &str = "isDraft,mergeStateStatus,reviewDecision,autoMergeRequest,reviewRequests,latestReviews,headRefOid";
const ISSUE_JSON_FIELDS: &str = "number,title,state,url,labels,assignees,author,updatedAt";

fn run_gh(cwd: &Path, args: &[&str]) -> Result<String, IntegrationsError> {
    run_cli("gh", args, Some(cwd), CLI_TIMEOUT, CLI_OUTPUT_CAP)
}

/// Whether the `gh` CLI is installed and runnable.
pub fn github_available() -> bool {
    run_cli(
        "gh",
        &["--version"],
        None,
        CLI_PROBE_TIMEOUT,
        CLI_OUTPUT_CAP,
    )
    .is_ok()
}

/// Login of the authenticated GitHub viewer (`gh api user`), used to resolve `@me` filters.
pub fn github_viewer_login() -> Result<String, IntegrationsError> {
    let stdout = run_cli("gh", &["api", "user"], None, CLI_TIMEOUT, CLI_OUTPUT_CAP)?;
    let value: Value =
        serde_json::from_str(&stdout).map_err(|err| format!("invalid gh api user JSON: {err}"))?;
    Ok(value
        .get("login")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned())
}

/// Discriminants index the `[passed, failed, pending]` counters in
/// [`summarize_checks`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Passed,
    Failed,
    Pending,
}

/// Classify a check conclusion/state (upper case, as `gh` reports it).
fn classify(raw: &str) -> Outcome {
    match raw {
        "SUCCESS" | "NEUTRAL" | "SKIPPED" => Outcome::Passed,
        "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE"
        | "STALE" => Outcome::Failed,
        _ => Outcome::Pending,
    }
}

/// One `statusCheckRollup` entry.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RollupEntry {
    #[serde(deserialize_with = "text")]
    conclusion: String,
    #[serde(deserialize_with = "text")]
    state: String,
}

fn summarize_checks(rollup: Option<Vec<Value>>) -> String {
    let mut counts = [0usize; 3];
    for entry in objects::<RollupEntry>(rollup.unwrap_or_default()) {
        let raw = or_else_empty(entry.conclusion, entry.state);
        counts[classify(&raw.to_ascii_uppercase()) as usize] += 1;
    }
    let parts: Vec<String> = ["passed", "failed", "pending"]
        .iter()
        .zip(counts)
        .filter(|(_, count)| *count > 0)
        .map(|(label, count)| format!("{count} {label}"))
        .collect();
    if parts.is_empty() {
        "none".to_owned()
    } else {
        parts.join(", ")
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawPr {
    #[serde(deserialize_with = "number")]
    number: Option<u64>,
    #[serde(deserialize_with = "text")]
    title: String,
    #[serde(deserialize_with = "text")]
    state: String,
    #[serde(deserialize_with = "text")]
    url: String,
    #[serde(rename = "headRefName", deserialize_with = "text")]
    head_ref_name: String,
    #[serde(deserialize_with = "text")]
    head_ref: String,
    #[serde(rename = "baseRefName", deserialize_with = "text")]
    base_ref_name: String,
    #[serde(deserialize_with = "text")]
    base_ref: String,
    #[serde(deserialize_with = "text")]
    mergeable: String,
    #[serde(rename = "statusCheckRollup", deserialize_with = "lenient")]
    rollup: Option<Vec<Value>>,
}

impl From<RawPr> for PrStatus {
    fn from(raw: RawPr) -> Self {
        Self {
            number: raw.number.unwrap_or(0),
            title: raw.title,
            state: raw.state,
            url: raw.url,
            head_ref: or_else_empty(raw.head_ref_name, raw.head_ref),
            base_ref: or_else_empty(raw.base_ref_name, raw.base_ref),
            mergeable: or_else_empty(raw.mergeable, "UNKNOWN".to_owned()),
            checks: summarize_checks(raw.rollup),
        }
    }
}

/// Parse a `gh pr list --json ...` JSON array defensively.
pub fn parse_pr_list(json: &str) -> Vec<PrStatus> {
    objects::<RawPr>(array(json))
        .into_iter()
        .map(PrStatus::from)
        .collect()
}

/// The Tasks-page columns of one `gh pr list` entry.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawPrExtra {
    #[serde(deserialize_with = "object")]
    author: RawAuthorLogin,
    #[serde(deserialize_with = "lenient")]
    assignees: Vec<Value>,
    #[serde(deserialize_with = "lenient")]
    labels: Vec<Value>,
    #[serde(rename = "reviewRequests", deserialize_with = "lenient")]
    review_requests: Vec<Value>,
    #[serde(rename = "latestReviews", deserialize_with = "lenient")]
    latest_reviews: Vec<Value>,
    #[serde(rename = "reviewDecision", deserialize_with = "text")]
    review_decision: String,
    #[serde(rename = "isDraft", deserialize_with = "lenient")]
    is_draft: bool,
    #[serde(rename = "updatedAt", deserialize_with = "text")]
    updated_at: String,
    #[serde(rename = "mergeStateStatus", deserialize_with = "text")]
    merge_state: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawAuthorLogin {
    #[serde(deserialize_with = "text")]
    login: String,
}

/// Requested reviewers (users by login, teams by slug) followed by those who already reviewed,
/// each name once.
fn reviewer_names(requests: &[Value], reviews: &[Value]) -> Vec<String> {
    let mut out = names(requests, "login");
    for team in requests
        .iter()
        .filter_map(|entry| entry.get("slug")?.as_str())
    {
        out.push(team.to_owned());
    }
    for review in reviews {
        if let Some(login) = review
            .get("author")
            .and_then(|author| author.get("login"))
            .and_then(Value::as_str)
        {
            out.push(login.to_owned());
        }
    }
    let mut seen = Vec::new();
    out.retain(|name| {
        let fresh = !name.trim().is_empty() && !seen.contains(name);
        if fresh {
            seen.push(name.clone());
        }
        fresh
    });
    out
}

/// Parse a `gh pr list --json ...` array with the Tasks-page columns.
pub fn parse_pr_rows(json: &str) -> Vec<PrRow> {
    array(json)
        .into_iter()
        .filter(Value::is_object)
        .filter_map(|entry| {
            let raw: RawPr = serde_json::from_value(entry.clone()).ok()?;
            let extra: RawPrExtra = serde_json::from_value(entry).unwrap_or_default();
            Some(PrRow {
                pr: PrStatus::from(raw),
                author: extra.author.login,
                assignees: names(&extra.assignees, "login"),
                labels: names(&extra.labels, "name"),
                reviewers: reviewer_names(&extra.review_requests, &extra.latest_reviews),
                review_decision: extra.review_decision,
                draft: extra.is_draft,
                updated_at: extra.updated_at,
                merge_state: extra.merge_state,
            })
        })
        .collect()
}

/// List pull requests with the Tasks-page columns.
pub fn github_pr_rows(
    cwd: &Path,
    limit: usize,
    state: &str,
    query: Option<&str>,
) -> Result<Vec<PrRow>, IntegrationsError> {
    let limit = clamp_limit(limit).to_string();
    let state = gh_state(state, true);
    let fields = format!("{PR_JSON_FIELDS},{PR_ROW_EXTRA_FIELDS}");
    let mut args = vec![
        "pr", "list", "--json", &fields, "-L", &limit, "--state", state,
    ];
    if let Some(query) = query.map(str::trim).filter(|query| !query.is_empty()) {
        args.extend(["--search", query]);
    }
    Ok(parse_pr_rows(&run_gh(cwd, &args)?))
}

/// List pull requests for the repository at `cwd`.
pub fn github_pr_list(cwd: &Path, limit: usize) -> Result<Vec<PrStatus>, IntegrationsError> {
    github_pr_list_filtered(cwd, limit, "open", None)
}

/// `gh` state flag (`open`, `closed`, `merged`, `all`).
fn gh_state(state: &str, allow_merged: bool) -> &'static str {
    match state.trim().to_ascii_lowercase().as_str() {
        "closed" => "closed",
        "merged" if allow_merged => "merged",
        "merged" => "closed",
        "all" => "all",
        _ => "open",
    }
}

/// List pull requests with a state filter and optional search query.
pub fn github_pr_list_filtered(
    cwd: &Path,
    limit: usize,
    state: &str,
    query: Option<&str>,
) -> Result<Vec<PrStatus>, IntegrationsError> {
    let limit = clamp_limit(limit).to_string();
    let state = gh_state(state, true);
    let mut args = vec![
        "pr",
        "list",
        "--json",
        PR_JSON_FIELDS,
        "-L",
        &limit,
        "--state",
        state,
    ];
    if let Some(query) = query.map(str::trim).filter(|query| !query.is_empty()) {
        args.extend(["--search", query]);
    }
    let stdout = run_gh(cwd, &args)?;
    Ok(parse_pr_list(&stdout))
}

fn non_empty_selector(selector: &str) -> Result<&str, IntegrationsError> {
    let trimmed = selector.trim();
    if trimmed.is_empty() {
        Err("pull request selector is required".to_owned().into())
    } else if trimmed.starts_with('-') || trimmed.chars().any(char::is_control) {
        Err("pull request selector must not start with '-'"
            .to_owned()
            .into())
    } else {
        Ok(trimmed)
    }
}

/// View a single pull request by number, URL, or branch selector.
pub fn github_pr_view(cwd: &Path, selector: &str) -> Result<PrStatus, IntegrationsError> {
    let selector = non_empty_selector(selector)?;
    let stdout = run_gh(cwd, &["pr", "view", selector, "--json", PR_JSON_FIELDS])?;
    let value: Value =
        serde_json::from_str(&stdout).map_err(|err| format!("invalid gh pr view JSON: {err}"))?;
    objects::<RawPr>(vec![value])
        .pop()
        .map(PrStatus::from)
        .ok_or_else(|| "unexpected gh pr view JSON".to_owned())
        .map_err(IntegrationsError::from)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawAuthor {
    #[serde(deserialize_with = "text")]
    login: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawComment {
    #[serde(deserialize_with = "object")]
    author: RawAuthor,
    #[serde(deserialize_with = "text")]
    body: String,
    #[serde(rename = "createdAt", deserialize_with = "text")]
    created_at: String,
    #[serde(deserialize_with = "text")]
    url: String,
}

impl From<RawComment> for CommentItem {
    fn from(raw: RawComment) -> Self {
        Self {
            author: raw.author.login,
            body: raw.body,
            created_at: raw.created_at,
            url: raw.url,
            reactions: Vec::new(),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawPrDetailExtra {
    #[serde(deserialize_with = "text")]
    body: String,
    #[serde(deserialize_with = "object")]
    author: RawAuthor,
    #[serde(deserialize_with = "lenient")]
    comments: Option<Vec<Value>>,
}

/// Pull request summary, description, author and comments.
pub fn github_pr_detail(cwd: &Path, selector: &str) -> Result<PrDetail, IntegrationsError> {
    let selector = non_empty_selector(selector)?;
    let fields = format!("{PR_JSON_FIELDS},body,author,comments,{PR_DETAIL_EXTRA_FIELDS}");
    let stdout = run_gh(cwd, &["pr", "view", selector, "--json", &fields])?;
    let value: Value =
        serde_json::from_str(&stdout).map_err(|err| format!("invalid gh pr view JSON: {err}"))?;
    if !value.is_object() {
        return Err("unexpected gh pr view JSON".to_owned().into());
    }
    let raw: RawPr = serde_json::from_value(value.clone())
        .map_err(|err| format!("invalid gh pr view JSON: {err}"))?;
    let merge: RawPrExtra = serde_json::from_value(value.clone()).unwrap_or_default();
    let extra: RawPrDetailExtra = serde_json::from_value(value.clone())
        .map_err(|err| format!("invalid gh pr view JSON: {err}"))?;
    let comments = objects::<RawComment>(extra.comments.unwrap_or_default())
        .into_iter()
        .filter(|comment| !comment.body.is_empty())
        .map(CommentItem::from)
        .collect();
    let auto_merge = value
        .get("autoMergeRequest")
        .filter(|request| request.is_object())
        .map(|request| {
            request
                .get("mergeMethod")
                .and_then(Value::as_str)
                .map_or_else(|| "merge".to_owned(), |method| method.to_ascii_lowercase())
        })
        .map(|method| {
            if method == "merge" || method == "squash" || method == "rebase" {
                method
            } else {
                "merge".to_owned()
            }
        });
    Ok(PrDetail {
        pr: PrStatus::from(raw),
        body: extra.body,
        author: extra.author.login,
        comments,
        draft: merge.is_draft,
        merge_state: merge.merge_state,
        review_decision: merge.review_decision,
        auto_merge,
        reviewers: reviewers_with_state(&merge.review_requests, &merge.latest_reviews),
        head_oid: value
            .get("headRefOid")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    })
}

/// Requested reviewers first (a re-requested reviewer shows as requested), then those who
/// reviewed with the state of their latest review.
fn reviewers_with_state(requests: &[Value], reviews: &[Value]) -> Vec<Reviewer> {
    let mut out: Vec<Reviewer> = Vec::new();
    let mut push = |name: &str, state: &str| {
        let name = name.trim();
        if !name.is_empty() && !out.iter().any(|existing| existing.name == name) {
            out.push(Reviewer {
                name: name.to_owned(),
                state: state.to_owned(),
            });
        }
    };
    for login in names(requests, "login") {
        push(&login, "REQUESTED");
    }
    for team in requests
        .iter()
        .filter_map(|entry| entry.get("slug")?.as_str())
    {
        push(team, "REQUESTED");
    }
    for review in reviews {
        let login = review
            .pointer("/author/login")
            .and_then(Value::as_str)
            .unwrap_or("");
        let state = review
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("COMMENTED");
        push(login, state);
    }
    out
}

/// Issue title, description, author and comments, in the pull request detail shape.
pub fn github_issue_detail(cwd: &Path, selector: &str) -> Result<PrDetail, IntegrationsError> {
    let selector = non_empty_selector(selector)?;
    let stdout = run_gh(
        cwd,
        &[
            "issue",
            "view",
            selector,
            "--json",
            "number,title,state,url,body,author,comments",
        ],
    )?;
    let value: Value = serde_json::from_str(&stdout)
        .map_err(|err| format!("invalid gh issue view JSON: {err}"))?;
    if !value.is_object() {
        return Err("unexpected gh issue view JSON".to_owned().into());
    }
    let raw: RawPr = serde_json::from_value(value.clone())
        .map_err(|err| format!("invalid gh issue view JSON: {err}"))?;
    let extra: RawPrDetailExtra = serde_json::from_value(value)
        .map_err(|err| format!("invalid gh issue view JSON: {err}"))?;
    let comments = objects::<RawComment>(extra.comments.unwrap_or_default())
        .into_iter()
        .filter(|comment| !comment.body.is_empty())
        .map(CommentItem::from)
        .collect();
    Ok(PrDetail {
        pr: PrStatus::from(raw),
        body: extra.body,
        author: extra.author.login,
        comments,
        ..PrDetail::default()
    })
}

/// Post a comment on a pull request.
pub fn github_comment(cwd: &Path, selector: &str, body: &str) -> Result<(), IntegrationsError> {
    let selector = non_empty_selector(selector)?;
    if body.trim().is_empty() {
        return Err("comment body is required".to_owned().into());
    }
    run_gh(cwd, &["pr", "comment", selector, "--body", body])?;
    Ok(())
}

/// Merge a pull request with the chosen merge strategy.
pub fn github_merge(
    cwd: &Path,
    selector: &str,
    method: MergeMethod,
) -> Result<String, IntegrationsError> {
    let selector = non_empty_selector(selector)?;
    let flag = format!("--{}", method.flag());
    let stdout = run_gh(cwd, &["pr", "merge", selector, &flag])?;
    let trimmed = stdout.trim();
    Ok(if trimmed.is_empty() {
        format!("Merged PR {selector}")
    } else {
        trimmed.to_owned()
    })
}

fn extract_url(stdout: &str) -> String {
    stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| line.starts_with("http://") || line.starts_with("https://"))
        .unwrap_or_else(|| stdout.trim())
        .to_owned()
}

pub(super) fn created_from_output(title: &str, stdout: &str) -> CreatedItem {
    let url = extract_url(stdout);
    let id = url
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .map(str::trim)
        .filter(|tail| !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()))
        .map_or_else(|| url.clone(), str::to_owned);
    CreatedItem {
        id,
        title: title.to_owned(),
        url,
    }
}

/// Create a pull request with `gh pr create`.
pub fn github_pr_create(
    cwd: &Path,
    title: &str,
    body: &str,
    base: Option<&str>,
) -> Result<CreatedItem, IntegrationsError> {
    if title.trim().is_empty() {
        return Err("pull request title is required".to_owned().into());
    }
    let mut args = vec!["pr", "create", "--title", title, "--body", body];
    if let Some(base) = base.map(str::trim).filter(|base| !base.is_empty()) {
        args.extend(["--base", base]);
    }
    Ok(created_from_output(title, &run_gh(cwd, &args)?))
}

/// One `gh pr checks --json name,state,link` entry.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawCheck {
    #[serde(deserialize_with = "text")]
    name: String,
    #[serde(deserialize_with = "text")]
    state: String,
    #[serde(deserialize_with = "text")]
    conclusion: String,
    #[serde(deserialize_with = "text")]
    link: String,
    #[serde(deserialize_with = "text")]
    url: String,
}

impl From<RawCheck> for CheckItem {
    fn from(raw: RawCheck) -> Self {
        let conclusion = or_else_empty(raw.conclusion, raw.state.clone());
        let status = if classify(&conclusion.to_ascii_uppercase()) != Outcome::Pending {
            "completed".to_owned()
        } else if raw.state.is_empty() {
            "pending".to_owned()
        } else {
            raw.state.to_ascii_lowercase()
        };
        Self {
            name: raw.name,
            status,
            conclusion,
            url: or_else_empty(raw.link, raw.url),
        }
    }
}

/// List checks for a pull request via `gh pr checks`.
pub fn github_checks(cwd: &Path, selector: &str) -> Result<Vec<CheckItem>, IntegrationsError> {
    let selector = non_empty_selector(selector)?;
    let stdout = run_gh(
        cwd,
        &["pr", "checks", selector, "--json", "name,state,link"],
    )?;
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let value: Value =
        serde_json::from_str(trimmed).map_err(|err| format!("invalid gh pr checks JSON: {err}"))?;
    let Value::Array(entries) = value else {
        return Err("unexpected gh pr checks JSON".to_owned().into());
    };
    Ok(objects::<RawCheck>(entries)
        .into_iter()
        .map(CheckItem::from)
        .collect())
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawIssue {
    #[serde(deserialize_with = "number")]
    number: Option<u64>,
    #[serde(deserialize_with = "text")]
    id: String,
    #[serde(deserialize_with = "text")]
    title: String,
    #[serde(deserialize_with = "text")]
    state: String,
    #[serde(deserialize_with = "text")]
    url: String,
    #[serde(deserialize_with = "lenient")]
    labels: Vec<Value>,
    #[serde(deserialize_with = "lenient")]
    assignees: Vec<Value>,
    #[serde(deserialize_with = "object")]
    author: RawAuthor,
    #[serde(rename = "updatedAt", deserialize_with = "text")]
    updated_at: String,
}

impl From<RawIssue> for IssueItem {
    fn from(raw: RawIssue) -> Self {
        Self {
            id: raw
                .number
                .filter(|&number| number != 0)
                .map_or(raw.id, |number| number.to_string()),
            title: raw.title,
            state: raw.state,
            url: raw.url,
            labels: names(&raw.labels, "name"),
            assignee: names(&raw.assignees, "login").join(", "),
            source: "github".to_owned(),
            author: raw.author.login,
            assignees: names(&raw.assignees, "login"),
            updated_at: raw.updated_at,
        }
    }
}

fn parse_gh_issues(json: &str) -> Vec<IssueItem> {
    objects::<RawIssue>(array(json))
        .into_iter()
        .map(IssueItem::from)
        .collect()
}

/// List repository issues, optionally filtered by a search query.
pub fn github_issues(
    cwd: &Path,
    limit: usize,
    query: Option<&str>,
) -> Result<Vec<IssueItem>, IntegrationsError> {
    github_issues_filtered(cwd, limit, "open", query)
}

/// List repository issues with a state filter (`open`, `closed`, `all`) and optional search.
pub fn github_issues_filtered(
    cwd: &Path,
    limit: usize,
    state: &str,
    query: Option<&str>,
) -> Result<Vec<IssueItem>, IntegrationsError> {
    let limit = clamp_limit(limit).to_string();
    let state = gh_state(state, false);
    let mut args = vec![
        "issue",
        "list",
        "--json",
        ISSUE_JSON_FIELDS,
        "-L",
        &limit,
        "--state",
        state,
    ];
    if let Some(query) = query.map(str::trim).filter(|query| !query.is_empty()) {
        args.extend(["--search", query]);
    }
    Ok(parse_gh_issues(&run_gh(cwd, &args)?))
}

/// Create a repository issue with optional labels.
pub fn github_issue_create(
    cwd: &Path,
    title: &str,
    body: &str,
    labels: &[String],
) -> Result<CreatedItem, IntegrationsError> {
    if title.trim().is_empty() {
        return Err("issue title is required".to_owned().into());
    }
    let mut args = vec!["issue", "create", "--title", title, "--body", body];
    for label in labels
        .iter()
        .map(|label| label.trim())
        .filter(|label| !label.is_empty())
    {
        args.extend(["--label", label]);
    }
    Ok(created_from_output(title, &run_gh(cwd, &args)?))
}

/// GitHub forge backend using the `gh` CLI.
#[derive(Clone, Copy, Debug, Default)]
pub struct GitHubForge;

impl Forge for GitHubForge {
    fn pr_files(&self, cwd: &Path, number: u64) -> Result<Vec<super::PrFile>, String> {
        super::review::github_pr_files(cwd, number).map_err(String::from)
    }

    fn pr_threads(&self, cwd: &Path, number: u64) -> Result<super::PrThreads, String> {
        super::review::github_pr_threads(cwd, number).map_err(String::from)
    }

    fn pr_auto_merge(
        &self,
        cwd: &Path,
        number: u64,
        enable: bool,
        method: MergeMethod,
    ) -> Result<String, String> {
        super::review::github_pr_auto_merge(cwd, number, enable, method).map_err(String::from)
    }

    fn pr_resolve_thread(
        &self,
        cwd: &Path,
        _number: u64,
        thread_id: &str,
        resolved: bool,
    ) -> Result<(), String> {
        super::review::github_resolve_thread(cwd, thread_id, resolved).map_err(String::from)
    }

    fn pr_thread_reply(
        &self,
        cwd: &Path,
        _number: u64,
        thread_id: &str,
        body: &str,
    ) -> Result<(), String> {
        super::review::github_thread_reply(cwd, thread_id, body).map_err(String::from)
    }

    fn pr_file_comment(
        &self,
        cwd: &Path,
        number: u64,
        head_oid: &str,
        path: &str,
        body: &str,
    ) -> Result<(), String> {
        super::review::github_file_comment(cwd, number, head_oid, path, body).map_err(String::from)
    }

    fn kind(&self) -> ForgeKind {
        ForgeKind::GitHub
    }

    fn available(&self) -> bool {
        github_available()
    }

    fn pr_list(
        &self,
        cwd: &Path,
        limit: usize,
        state: &str,
        query: Option<&str>,
    ) -> Result<Vec<PrStatus>, String> {
        github_pr_list_filtered(cwd, limit, state, query).map_err(String::from)
    }

    fn pr_rows(
        &self,
        cwd: &Path,
        limit: usize,
        state: &str,
        query: Option<&str>,
    ) -> Result<Vec<PrRow>, String> {
        github_pr_rows(cwd, limit, state, query).map_err(String::from)
    }

    fn pr_detail(&self, cwd: &Path, selector: &str) -> Result<PrDetail, String> {
        github_pr_detail(cwd, selector).map_err(String::from)
    }

    fn issue_detail(&self, cwd: &Path, selector: &str) -> Result<PrDetail, String> {
        github_issue_detail(cwd, selector).map_err(String::from)
    }

    fn pr_create(
        &self,
        cwd: &Path,
        title: &str,
        body: &str,
        base: Option<&str>,
    ) -> Result<CreatedItem, String> {
        github_pr_create(cwd, title, body, base).map_err(String::from)
    }

    fn checks(&self, cwd: &Path, selector: &str) -> Result<Vec<CheckItem>, String> {
        github_checks(cwd, selector).map_err(String::from)
    }

    fn comment(&self, cwd: &Path, selector: &str, body: &str) -> Result<(), String> {
        github_comment(cwd, selector, body).map_err(String::from)
    }

    fn merge(&self, cwd: &Path, selector: &str, method: MergeMethod) -> Result<String, String> {
        github_merge(cwd, selector, method).map_err(String::from)
    }

    fn issues(
        &self,
        cwd: &Path,
        limit: usize,
        state: &str,
        query: Option<&str>,
    ) -> Result<Vec<IssueItem>, String> {
        github_issues_filtered(cwd, limit, state, query).map_err(String::from)
    }

    fn issue_create(
        &self,
        cwd: &Path,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<CreatedItem, String> {
        github_issue_create(cwd, title, body, labels).map_err(String::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_pr_rows_reads_the_task_page_columns() {
        let rows = parse_pr_rows(
            &json!([{
                "number": 7, "title": "Add retry", "state": "OPEN", "url": "u",
                "headRefName": "retry", "baseRefName": "main", "mergeable": "MERGEABLE",
                "statusCheckRollup": [{"conclusion": "SUCCESS"}, {"state": "PENDING"}],
                "author": {"login": "mira"},
                "assignees": [{"login": "jun"}],
                "labels": [{"name": "bug"}, {"name": "ui"}],
                "reviewRequests": [{"login": "ana"}, {"__typename": "Team", "slug": "core"}],
                "latestReviews": [{"author": {"login": "ana"}, "state": "APPROVED"}, {"author": {"login": "bo"}}],
                "reviewDecision": "APPROVED", "isDraft": true,
                "updatedAt": "2026-12-19T10:00:00Z", "mergeStateStatus": "CLEAN"
            }, "junk"])
            .to_string(),
        );
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.pr.number, 7);
        assert_eq!(row.pr.checks, "1 passed, 1 pending");
        assert_eq!(row.author, "mira");
        assert_eq!(row.assignees, vec!["jun"]);
        assert_eq!(row.labels, vec!["bug", "ui"]);
        // Requested users, then teams, then reviewers not already listed; no duplicates.
        assert_eq!(row.reviewers, vec!["ana", "core", "bo"]);
        assert_eq!(row.review_decision, "APPROVED");
        assert!(row.draft);
        assert_eq!(row.updated_at, "2026-12-19T10:00:00Z");
        assert_eq!(row.merge_state, "CLEAN");
    }

    #[test]
    fn parse_pr_rows_survives_missing_columns() {
        let rows = parse_pr_rows(r#"[{"number": 3, "title": "t"}]"#);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].author.is_empty() && rows[0].reviewers.is_empty() && !rows[0].draft);
        assert!(parse_pr_rows("not json").is_empty());
    }

    #[test]
    fn issues_carry_author_assignees_and_update_time() {
        let items = parse_gh_issues(
            &json!([{
                "number": 4, "title": "x", "state": "OPEN", "url": "u",
                "author": {"login": "mira"}, "updatedAt": "2026-12-01T00:00:00Z",
                "assignees": [{"login": "a"}, {"login": "b"}]
            }])
            .to_string(),
        );
        assert_eq!(items[0].author, "mira");
        assert_eq!(items[0].assignees, vec!["a", "b"]);
        assert_eq!(items[0].assignee, "a, b");
        assert_eq!(items[0].updated_at, "2026-12-01T00:00:00Z");
    }

    #[test]
    fn parse_pr_list_handles_nulls_missing_and_rollup_entries() {
        let json = r#"[
            {
                "number": 42,
                "title": "Add forge view",
                "state": "OPEN",
                "url": "https://github.com/acme/lumen/pull/42",
                "headRefName": "feat/forge",
                "baseRefName": "main",
                "mergeable": "MERGEABLE",
                "statusCheckRollup": [
                    {"__typename": "CheckRun", "name": "ci", "status": "COMPLETED", "conclusion": "SUCCESS", "state": "SUCCESS"},
                    {"__typename": "CheckRun", "name": "lint", "conclusion": "FAILURE", "state": "FAILURE"},
                    {"__typename": "StatusContext", "name": "deploy", "state": "PENDING", "conclusion": null},
                    {"__typename": "CheckRun", "name": "weird", "conclusion": null, "state": null},
                    null,
                    "not-an-object"
                ]
            },
            {
                "number": 7,
                "title": "Legacy PR",
                "state": null,
                "url": null,
                "headRefName": null,
                "baseRefName": null,
                "mergeable": null,
                "statusCheckRollup": null
            },
            {
                "number": 9,
                "title": "Missing fields",
                "statusCheckRollup": []
            },
            null,
            {"title": "No number"}
        ]"#;
        let parsed = parse_pr_list(json);
        assert_eq!(parsed.len(), 4);
        let first = &parsed[0];
        assert_eq!(first.number, 42);
        assert_eq!(first.title, "Add forge view");
        assert_eq!(first.state, "OPEN");
        assert_eq!(first.url, "https://github.com/acme/lumen/pull/42");
        assert_eq!(first.head_ref, "feat/forge");
        assert_eq!(first.base_ref, "main");
        assert_eq!(first.mergeable, "MERGEABLE");
        assert_eq!(first.checks, "1 passed, 1 failed, 2 pending");

        let second = &parsed[1];
        assert_eq!(second.number, 7);
        assert_eq!(second.state, "");
        assert_eq!(second.url, "");
        assert_eq!(second.mergeable, "UNKNOWN");
        assert_eq!(second.checks, "none");

        let third = &parsed[2];
        assert_eq!(third.number, 9);
        assert_eq!(third.checks, "none");
        assert_eq!(third.mergeable, "UNKNOWN");

        let fourth = &parsed[3];
        assert_eq!(fourth.number, 0);
        assert_eq!(fourth.title, "No number");
        assert_eq!(fourth.checks, "none");
    }

    #[test]
    fn parse_pr_list_tolerates_invalid_json_and_non_arrays() {
        assert!(parse_pr_list("not json").is_empty());
        assert!(parse_pr_list("{}").is_empty());
        assert!(parse_pr_list("[]").is_empty());
        assert!(parse_pr_list("null").is_empty());
    }

    #[test]
    fn parse_pr_list_reads_legacy_ref_names_and_loose_types() {
        let json = r##"[{
            "number": "#12", "title": "  padded  ", "state": 3,
            "head_ref": "old-head", "base_ref": "old-base",
            "headRefName": "", "mergeable": "  ",
            "statusCheckRollup": {"not": "an array"}
        }]"##;
        let parsed = parse_pr_list(json);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].number, 12);
        assert_eq!(parsed[0].title, "padded");
        assert_eq!(parsed[0].state, "");
        assert_eq!(parsed[0].head_ref, "old-head");
        assert_eq!(parsed[0].base_ref, "old-base");
        assert_eq!(parsed[0].mergeable, "UNKNOWN");
        assert_eq!(parsed[0].checks, "none");
    }

    #[test]
    fn summarize_checks_counts_success_neutral_skipped_and_failures() {
        let rollup = json!([
            {"conclusion": "NEUTRAL", "state": "NEUTRAL"},
            {"conclusion": "SKIPPED", "state": "SKIPPED"},
            {"conclusion": "TIMED_OUT", "state": "TIMED_OUT"},
            {"conclusion": "ACTION_REQUIRED", "state": "ACTION_REQUIRED"},
            {"conclusion": "", "state": "IN_PROGRESS"},
            {"conclusion": "success"}
        ]);
        let Value::Array(entries) = rollup else {
            panic!("array literal");
        };
        assert_eq!(
            summarize_checks(Some(entries)),
            "3 passed, 2 failed, 1 pending"
        );
        assert_eq!(summarize_checks(None), "none");
        assert_eq!(summarize_checks(Some(vec![json!(null)])), "none");
    }

    #[test]
    fn selector_rejects_option_like_values() {
        assert!(non_empty_selector("--web").is_err());
        assert!(non_empty_selector(" 42 ").is_ok());
        assert_eq!(non_empty_selector(" 42 "), Ok("42"));
        assert!(non_empty_selector("  ").is_err());
        assert!(non_empty_selector("a\nb").is_err());
    }

    #[test]
    fn extracts_url_and_id_from_create_output() {
        let created = created_from_output(
            "Title",
            "Creating pull request...\nhttps://github.com/acme/lumen/pull/123\n",
        );
        assert_eq!(created.id, "123");
        assert_eq!(created.title, "Title");
        assert_eq!(created.url, "https://github.com/acme/lumen/pull/123");

        let fallback = created_from_output("Title", "");
        assert_eq!(fallback.id, "");
        assert_eq!(fallback.url, "");

        // No URL line: the trimmed output stands in for both url and id.
        let plain = created_from_output("T", "  done  \n");
        assert_eq!((plain.id.as_str(), plain.url.as_str()), ("done", "done"));
        let trailing = created_from_output("T", "https://x.test/issues/7/\n");
        assert_eq!(trailing.id, "7");
    }

    #[test]
    fn parse_checks_and_issues_from_gh_json() {
        let checks_json = json!([
            {"name": "ci", "state": "SUCCESS", "link": "https://checks.internal/ci"},
            {"name": "lint", "state": "FAILURE", "link": null},
            {"name": "e2e", "state": "IN_PROGRESS", "link": ""},
            null
        ]);
        let Value::Array(entries) = checks_json else {
            panic!("array literal");
        };
        let checks: Vec<CheckItem> = objects::<RawCheck>(entries)
            .into_iter()
            .map(CheckItem::from)
            .collect();
        assert_eq!(checks.len(), 3);
        assert_eq!(checks[0].status, "completed");
        assert_eq!(checks[0].conclusion, "SUCCESS");
        assert_eq!(checks[0].url, "https://checks.internal/ci");
        assert_eq!(checks[1].status, "completed");
        assert_eq!(checks[1].conclusion, "FAILURE");
        assert_eq!(checks[1].url, "");
        assert_eq!(checks[2].status, "in_progress");
        assert_eq!(checks[2].conclusion, "IN_PROGRESS");

        let issues_json = r#"[
            {
                "number": 3,
                "title": "Crash",
                "state": "OPEN",
                "url": "https://github.com/acme/lumen/issues/3",
                "labels": [{"name": "bug"}, "urgent", {"name": ""}, null],
                "assignees": [{"login": "alice"}, {"login": "bob"}, null]
            },
            {"title": "No number", "labels": null, "assignees": null},
            "junk"
        ]"#;
        let issues = parse_gh_issues(issues_json);
        assert_eq!(issues.len(), 2);
        assert_eq!(issues[0].id, "3");
        assert_eq!(
            issues[0].labels,
            vec!["bug".to_string(), "urgent".to_string()]
        );
        assert_eq!(issues[0].assignee, "alice, bob");
        assert_eq!(issues[0].source, "github");
        assert_eq!(issues[1].id, "");
        assert!(issues[1].labels.is_empty());
        assert_eq!(issues[1].assignee, "");
    }

    #[test]
    fn check_without_state_is_pending_and_issue_id_falls_back() {
        let pending = CheckItem::from(RawCheck::default());
        assert_eq!(pending.status, "pending");
        assert_eq!(pending.conclusion, "");
        let explicit = CheckItem::from(RawCheck {
            state: "QUEUED".into(),
            conclusion: "cancelled".into(),
            url: "u".into(),
            ..RawCheck::default()
        });
        assert_eq!(explicit.status, "completed");
        assert_eq!(explicit.conclusion, "cancelled");
        assert_eq!(explicit.url, "u");
        let issues =
            parse_gh_issues(r#"[{"number": 0, "id": "node-1"}, {"number": 5, "id": "x"}]"#);
        assert_eq!(issues[0].id, "node-1");
        assert_eq!(issues[1].id, "5");
    }

    #[test]
    fn gh_commands_reject_a_missing_working_directory() {
        let missing = Path::new("/definitely/not/a/dir/lumen");
        let err = github_pr_list(missing, 5)
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert_eq!(
            err,
            "working directory not found: /definitely/not/a/dir/lumen"
        );
        assert!(github_pr_create(missing, " ", "", None).is_err());
        assert!(github_issue_create(missing, "", "", &[]).is_err());
        assert!(github_pr_view(missing, "").is_err());
    }

    #[cfg(unix)]
    const STUB_GH: &str = r#"#!/bin/sh
case "$1" in
  --version) echo "gh 2.0";;
  pr)
    case "$2" in
      list) echo '[{"number":7,"title":"GitHub PR","state":"OPEN","url":"https://github.com/acme/lumen/pull/7","headRefName":"feat","baseRefName":"main","mergeable":"MERGEABLE","statusCheckRollup":[{"conclusion":"SUCCESS","state":"SUCCESS"}]}]';;
      view) echo '{"number":7,"title":"GitHub PR","state":"OPEN","url":"https://github.com/acme/lumen/pull/7","headRefName":"feat","baseRefName":"main","mergeable":"MERGEABLE","statusCheckRollup":[],"body":"PR body","author":{"login":"alice"},"comments":[{"author":{"login":"bob"},"body":"Nice","createdAt":"2026-01-01","url":""}]}';;
      checks) echo '[{"name":"ci","state":"SUCCESS","link":"https://github.com/acme/lumen/runs/1"}]';;
      comment) echo "commented";;
      merge) echo "Merged pull request #7";;
      create) echo "https://github.com/acme/lumen/pull/8";;
      *) echo "unexpected pr command: $2" >&2; exit 1;;
    esac;;
  issue)
    case "$2" in
      list) echo '[{"number":3,"title":"Crash","state":"OPEN","url":"https://github.com/acme/lumen/issues/3","labels":[{"name":"bug"}],"assignees":[{"login":"alice"}]}]';;
      create) echo "https://github.com/acme/lumen/issues/9";;
      *) echo "unexpected issue command: $2" >&2; exit 1;;
    esac;;
  *) echo "unexpected gh args: $*" >&2; exit 1;;
esac
"#;

    #[cfg(unix)]
    #[test]
    fn stub_gh_cli_on_path_flows() {
        if let Some(dir) = std::env::var_os("LUMEN_STUB_GH_DIR") {
            let cwd = Path::new(&dir).join("repo");
            let cwd = cwd.as_path();
            assert!(github_available());
            let prs = github_pr_list(cwd, 5).unwrap_or_default();
            assert_eq!(prs.len(), 1);
            assert_eq!(prs[0].number, 7);
            assert_eq!(prs[0].checks, "1 passed");
            let detail = github_pr_detail(cwd, "7").unwrap_or_default();
            assert_eq!(detail.body, "PR body");
            assert_eq!(detail.author, "alice");
            assert_eq!(detail.comments.len(), 1);
            assert_eq!(detail.comments[0].author, "bob");
            let checks = github_checks(cwd, "7").unwrap_or_default();
            assert_eq!(checks.len(), 1);
            assert_eq!(checks[0].conclusion, "SUCCESS");
            assert!(github_comment(cwd, "7", "hi").is_ok());
            let merged = github_merge(cwd, "7", MergeMethod::Squash).unwrap_or_default();
            assert!(merged.contains("Merged"), "{merged}");
            let created = github_pr_create(cwd, "New PR", "body", Some("main")).unwrap_or_default();
            assert_eq!(created.id, "8");
            let issues = github_issues(cwd, 5, None).unwrap_or_default();
            assert_eq!(issues.len(), 1);
            assert_eq!(issues[0].id, "3");
            assert_eq!(issues[0].assignee, "alice");
            let issue =
                github_issue_create(cwd, "New issue", "body", &["bug".into()]).unwrap_or_default();
            assert_eq!(issue.id, "9");
            let forge = GitHubForge;
            assert_eq!(forge.kind(), ForgeKind::GitHub);
            assert_eq!(
                forge
                    .pr_list(cwd, 5, "open", None)
                    .unwrap_or_default()
                    .len(),
                1
            );
            assert_eq!(forge.checks(cwd, "7").unwrap_or_default().len(), 1);
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("lumen-gh-stub-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bin = dir.join("bin");
        let repo = dir.join("repo");
        assert!(std::fs::create_dir_all(&bin).is_ok());
        assert!(std::fs::create_dir_all(&repo).is_ok());
        let gh = bin.join("gh");
        assert!(std::fs::write(&gh, STUB_GH).is_ok());
        let _ = std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755));
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut joined = std::ffi::OsString::from(&bin);
        joined.push(":");
        joined.push(&path);
        let exe = std::env::current_exe().unwrap_or_default();
        let output = std::process::Command::new(exe)
            .arg("--exact")
            .arg("forge::github::tests::stub_gh_cli_on_path_flows")
            .arg("--nocapture")
            .env("PATH", joined)
            .env("LUMEN_STUB_GH_DIR", &dir)
            .output();
        let _ = std::fs::remove_dir_all(&dir);
        match output {
            Ok(output) => assert!(
                output.status.success(),
                "gh stub child failed:\n{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
            Err(err) => panic!("failed to spawn gh stub test process: {err}"),
        }
    }
}
