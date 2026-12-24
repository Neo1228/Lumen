//! The review-host contract shared by Bitbucket, Gitea/Forgejo and Azure DevOps: auth status, branch to
//! pull request lookup, checks summary and pull request creation, plus the [`Forge`] adapter that makes
//! such a client usable wherever GitHub and GitLab are.

use std::path::Path;
use std::time::Duration;

use super::process::run_bounded;
use super::{
    CheckItem, CommentItem, CreatedItem, Forge, ForgeCaps, ForgeKind, IssueItem, MergeMethod,
    PrCreate, PrDetail, PrEdit, PrFile, PrStatus, PrThreads, TaskKind,
};
use crate::rest::RateLimit;

/// Result of an authentication probe.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthStatus {
    /// The credential was accepted.
    pub connected: bool,
    /// Signed-in user (login or display name) when known.
    pub user: String,
    /// Scopes the token carries, when the host reports them.
    pub scopes: Vec<String>,
    /// Latest rate-limit figures, when the host reports them.
    pub rate_limit: Option<RateLimit>,
    /// API version the client settled on (Azure DevOps), when negotiated.
    pub api_version: String,
}

/// A pull request found for a branch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BranchReview {
    /// Number, title, state, URL and branches.
    pub pr: PrStatus,
    /// Opened as a draft.
    pub draft: bool,
    /// Who opened it.
    pub author: String,
    /// Commit the source branch points at (needed for the checks lookup).
    pub head_sha: String,
}

/// Aggregated checks of one pull request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChecksSummary {
    /// Each status or check.
    pub items: Vec<CheckItem>,
    /// Some statuses could not be read (paging bound hit); the summary must not read as green.
    pub incomplete: bool,
}

impl ChecksSummary {
    /// Count of `(passed, failed, pending)`.
    #[must_use]
    pub fn counts(&self) -> (usize, usize, usize) {
        let mut counts = (0, 0, 0);
        for item in &self.items {
            match item.conclusion.as_str() {
                "success" | "neutral" | "skipped" => counts.0 += 1,
                "failure" | "cancelled" | "timed_out" | "error" => counts.1 += 1,
                _ => counts.2 += 1,
            }
        }
        counts
    }

    /// Text in the same shape as the other forges: `3 passed, 1 failed, 2 pending` (empty when none).
    #[must_use]
    pub fn text(&self) -> String {
        let (passed, failed, mut pending) = self.counts();
        if self.incomplete {
            pending += 1;
        }
        let parts: Vec<String> = [("passed", passed), ("failed", failed), ("pending", pending)]
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .map(|(word, n)| format!("{n} {word}"))
            .collect();
        parts.join(", ")
    }
}

/// What a new pull request needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewReview {
    /// Title.
    pub title: String,
    /// Description (markdown).
    pub body: String,
    /// Source branch.
    pub head: String,
    /// Target branch; `None` asks the host for the repository default.
    pub base: Option<String>,
    /// Open as a draft where the host supports it.
    pub draft: bool,
    /// Logins asked to review, where the host takes them at creation (Gitea).
    pub reviewers: Vec<String>,
}

/// The answer for an action a host has no API for.
pub(super) fn unsupported(host: &str, what: &str) -> String {
    format!("{host} has no API to {what}")
}

/// How a reviewer votes on a pull request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewVerdict {
    /// Approve the changes.
    Approve,
    /// Ask for changes.
    RequestChanges,
    /// Leave a review comment without a vote.
    Comment,
}

/// One issue with its body and conversation comments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IssueDetail {
    /// Summary row fields (id, title, state, url, labels, assignee, author).
    pub item: IssueItem,
    /// Description (markdown or plain text).
    pub body: String,
    /// Conversation comments.
    pub comments: Vec<CommentItem>,
}

/// A review host client bound to one repository and one credential.
pub trait HostedReview: Send + Sync {
    /// Which forge this is.
    fn kind(&self) -> ForgeKind;
    /// Whether a credential is configured.
    fn configured(&self) -> bool;
    /// Verify the credential.
    ///
    /// # Errors
    /// The host was unreachable or answered with a failure that is not a plain rejection.
    fn auth_status(&self) -> Result<AuthStatus, String>;
    /// Pull requests, newest first. `state` is `open`, `closed`, `merged` or `all`.
    ///
    /// # Errors
    /// The request failed.
    fn list(&self, state: &str, limit: usize) -> Result<Vec<BranchReview>, String>;
    /// The open pull request whose source is `branch`, if any.
    ///
    /// # Errors
    /// The request failed.
    fn pr_for_branch(&self, branch: &str) -> Result<Option<BranchReview>, String>;
    /// One pull request by number.
    ///
    /// # Errors
    /// The request failed or it does not exist.
    fn pr_by_number(&self, number: u64) -> Result<(BranchReview, String), String>;
    /// Checks of pull request `number`.
    ///
    /// # Errors
    /// The request failed.
    fn checks(&self, number: u64) -> Result<ChecksSummary, String>;
    /// Open a pull request.
    ///
    /// # Errors
    /// The request failed or the host rejected it.
    fn create(&self, new: &NewReview) -> Result<CreatedItem, String>;
    /// Conversation comments of pull request `number`.
    ///
    /// # Errors
    /// The request failed.
    fn pr_comments(&self, number: u64) -> Result<Vec<CommentItem>, String>;
    /// Post a conversation comment on pull request `number`.
    ///
    /// # Errors
    /// The request failed or the host rejected it.
    fn comment(&self, number: u64, body: &str) -> Result<(), String>;
    /// Merge pull request `number`.
    ///
    /// # Errors
    /// The request failed or the host rejected the merge.
    fn merge(&self, number: u64, method: MergeMethod) -> Result<String, String>;
    /// Submit a review verdict on pull request `number`, optionally with a body comment.
    ///
    /// # Errors
    /// The request failed or the host rejected the review.
    fn review(&self, number: u64, verdict: ReviewVerdict, body: &str) -> Result<(), String>;
    /// List issues. `state` is `open`, `closed` or `all`.
    ///
    /// # Errors
    /// The request failed.
    fn issues(
        &self,
        state: &str,
        limit: usize,
        query: Option<&str>,
    ) -> Result<Vec<IssueItem>, String>;
    /// One issue with body and comments.
    ///
    /// # Errors
    /// The request failed or the issue does not exist.
    fn issue(&self, number: u64) -> Result<IssueDetail, String>;
    /// Post a comment on issue `number`.
    ///
    /// # Errors
    /// The request failed or the host rejected it.
    fn issue_comment(&self, number: u64, body: &str) -> Result<(), String>;
    /// Create an issue.
    ///
    /// # Errors
    /// The request failed or the host rejected it.
    fn issue_create(
        &self,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<CreatedItem, String>;

    /// Which lifecycle and review actions this host's API offers.
    fn capabilities(&self) -> ForgeCaps {
        ForgeCaps::default()
    }
    /// Close (`open == false`) or reopen pull request `number`.
    ///
    /// # Errors
    /// The host has no such API or rejected the request.
    fn set_open(&self, number: u64, open: bool) -> Result<String, String> {
        let _ = (number, open);
        Err(unsupported("this host", "close or reopen a pull request"))
    }
    /// Turn pull request `number` into a draft or mark it ready for review.
    ///
    /// # Errors
    /// The host has no such API or rejected the request.
    fn set_draft(&self, number: u64, draft: bool) -> Result<String, String> {
        let _ = (number, draft);
        Err(unsupported("this host", "change the draft state"))
    }
    /// Bring the source branch of `number` up to date with its target.
    ///
    /// # Errors
    /// The host has no such API or rejected the request.
    fn update_branch(&self, number: u64) -> Result<String, String> {
        let _ = number;
        Err(unsupported("this host", "update a pull request branch"))
    }
    /// Re-run the failed CI jobs of pull request `number`.
    ///
    /// # Errors
    /// The host has no such API or rejected the request.
    fn rerun_checks(&self, number: u64) -> Result<String, String> {
        let _ = number;
        Err(unsupported("this host", "re-run checks"))
    }
    /// Changed files of `number` with patches.
    ///
    /// # Errors
    /// The host has no such API or the request failed.
    fn pr_files(&self, number: u64) -> Result<Vec<PrFile>, String> {
        let _ = number;
        Err(unsupported("this host", "list changed files"))
    }
    /// Inline review threads of `number`.
    ///
    /// # Errors
    /// The host has no such API or the request failed.
    fn pr_threads(&self, number: u64) -> Result<PrThreads, String> {
        let _ = number;
        Err(unsupported("this host", "read review threads"))
    }
    /// Resolve or reopen one review thread.
    ///
    /// # Errors
    /// The host has no such API or rejected the request.
    fn resolve_thread(&self, number: u64, thread: &str, resolved: bool) -> Result<(), String> {
        let _ = (number, thread, resolved);
        Err(unsupported("this host", "resolve review threads"))
    }
    /// Reply inside one review thread.
    ///
    /// # Errors
    /// The host has no such API or rejected the request.
    fn thread_reply(&self, number: u64, thread: &str, body: &str) -> Result<(), String> {
        let _ = (number, thread, body);
        Err(unsupported("this host", "reply to review threads"))
    }
    /// Comment on a whole file of `number`.
    ///
    /// # Errors
    /// The host has no such API or rejected the request.
    fn file_comment(
        &self,
        number: u64,
        head_oid: &str,
        path: &str,
        body: &str,
    ) -> Result<(), String> {
        let _ = (number, head_oid, path, body);
        Err(unsupported("this host", "comment on a file"))
    }
    /// Change the title, description or people of `number`.
    ///
    /// # Errors
    /// The host has no such API or rejected the request.
    fn edit(&self, number: u64, edit: &PrEdit) -> Result<String, String> {
        let _ = (number, edit);
        Err(unsupported("this host", "edit a pull request"))
    }
    /// Tail of the CI log behind a check's web address.
    ///
    /// # Errors
    /// The log is not readable through the host's API or the request failed.
    fn check_log(&self, url: &str) -> Result<String, String> {
        let _ = url;
        Err(unsupported("this host", "read CI logs"))
    }
}

/// Lines of a CI log kept for the viewer.
pub(super) const LOG_LINES: usize = 400;

/// Last `max_lines` lines of `text` (and a marker when earlier lines were cut).
pub(super) fn tail_lines(text: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= max_lines {
        return text.trim_end().to_owned();
    }
    let skipped = lines.len() - max_lines;
    format!(
        "… {skipped} earlier lines hidden\n{}",
        lines[skipped..].join("\n")
    )
}

/// Current branch of the repository at `cwd`.
fn current_branch(cwd: &Path) -> Result<String, String> {
    let out = run_bounded(
        "git",
        &["rev-parse", "--abbrev-ref", "HEAD"],
        Some(cwd),
        Duration::from_secs(5),
        4096,
    )
    .map_err(|err| err.to_string())?;
    let branch = out.stdout.trim().to_owned();
    if !out.success || branch.is_empty() || branch == "HEAD" {
        return Err("no branch is checked out".to_owned());
    }
    Ok(branch)
}

/// Adapter: a [`HostedReview`] client as a [`Forge`]. Operations the three hosts do not support
/// (comments, merge, issues) answer with a clear message.
pub(super) struct HostedForge {
    pub(super) client: Box<dyn HostedReview>,
}

fn parse_number(selector: &str) -> Result<u64, String> {
    let trimmed = selector.trim();
    // Only a web address ends in the number: `feature/12` is a branch.
    let tail = if trimmed.contains("://") {
        trimmed.rsplit('/').next().unwrap_or_default()
    } else {
        trimmed.trim_start_matches('#')
    };
    tail.parse()
        .map_err(|_| format!("'{selector}' is not a pull request number"))
}

impl HostedForge {
    /// Patches the host's file listing lacks, read from the local clone when it holds both
    /// commits (`git diff origin/<base>...<head>`). A failed read leaves the patches empty.
    fn fill_patches(&self, cwd: &Path, number: u64, files: &mut [PrFile]) {
        let Ok((review, _)) = self.client.pr_by_number(number) else {
            return;
        };
        if review.head_sha.is_empty() || review.pr.base_ref.is_empty() {
            return;
        }
        let range = format!("origin/{}...{}", review.pr.base_ref, review.head_sha);
        let Ok(out) = run_bounded(
            "git",
            &["diff", "--no-color", &range],
            Some(cwd),
            Duration::from_secs(20),
            2 * 1024 * 1024,
        ) else {
            return;
        };
        if !out.success {
            return;
        }
        let sections = super::review::parse_diff_sections(&out.stdout);
        for file in files.iter_mut().filter(|f| f.patch.is_empty()) {
            if let Some((_, patch)) = sections.iter().find(|(path, _)| *path == file.path) {
                file.patch.clone_from(patch);
                for line in patch.lines() {
                    if line.starts_with('+') && !line.starts_with("+++") {
                        file.additions += 1;
                    } else if line.starts_with('-') && !line.starts_with("---") {
                        file.deletions += 1;
                    }
                }
            }
        }
    }

    /// Pull request number of `selector`: a number, a web address, a branch or (empty) the
    /// current branch.
    fn number_of(&self, cwd: &Path, selector: &str) -> Result<u64, String> {
        if let Ok(number) = parse_number(selector) {
            return Ok(number);
        }
        let branch = if selector.trim().is_empty() {
            current_branch(cwd)?
        } else {
            selector.trim().to_owned()
        };
        self.client
            .pr_for_branch(&branch)?
            .map(|review| review.pr.number)
            .ok_or_else(|| format!("no pull request for branch '{branch}'"))
    }
}

impl Forge for HostedForge {
    fn kind(&self) -> ForgeKind {
        self.client.kind()
    }

    fn available(&self) -> bool {
        self.client.configured()
    }

    fn pr_list(
        &self,
        _cwd: &Path,
        limit: usize,
        state: &str,
        query: Option<&str>,
    ) -> Result<Vec<PrStatus>, String> {
        let mut prs: Vec<PrStatus> = self
            .client
            .list(state, super::clamp_limit(limit))?
            .into_iter()
            .map(|review| review.pr)
            .collect();
        if let Some(query) = query.map(str::trim).filter(|q| !q.is_empty()) {
            let needle = query.to_lowercase();
            prs.retain(|pr| pr.title.to_lowercase().contains(&needle) || pr.head_ref == query);
        }
        Ok(prs)
    }

    fn pr_detail(&self, cwd: &Path, selector: &str) -> Result<PrDetail, String> {
        let number = match parse_number(selector) {
            Ok(number) => number,
            Err(_) => {
                let branch = if selector.trim().is_empty() {
                    current_branch(cwd)?
                } else {
                    selector.trim().to_owned()
                };
                self.client
                    .pr_for_branch(&branch)?
                    .map(|review| review.pr.number)
                    .ok_or_else(|| format!("no pull request for branch '{branch}'"))?
            }
        };
        let (review, body) = self.client.pr_by_number(number)?;
        let mut pr = review.pr;
        if let Ok(checks) = self.client.checks(number) {
            pr.checks = checks.text();
        }
        Ok(PrDetail {
            pr,
            body,
            author: review.author,
            comments: self.client.pr_comments(number).unwrap_or_default(),
            draft: review.draft,
            head_oid: review.head_sha,
            ..PrDetail::default()
        })
    }

    fn issue_detail(&self, _cwd: &Path, selector: &str) -> Result<PrDetail, String> {
        let number = parse_number(selector)?;
        let detail = self.client.issue(number)?;
        Ok(PrDetail {
            pr: PrStatus {
                number,
                title: detail.item.title,
                state: detail.item.state,
                url: detail.item.url,
                ..PrStatus::default()
            },
            body: detail.body,
            author: detail.item.author,
            comments: detail.comments,
            ..PrDetail::default()
        })
    }

    fn pr_create(
        &self,
        cwd: &Path,
        title: &str,
        body: &str,
        base: Option<&str>,
    ) -> Result<CreatedItem, String> {
        self.pr_create_with(
            cwd,
            &PrCreate {
                title: title.to_owned(),
                body: body.to_owned(),
                base: base.map(str::to_owned),
                ..PrCreate::default()
            },
        )
    }

    fn pr_create_with(&self, cwd: &Path, new: &PrCreate) -> Result<CreatedItem, String> {
        let head = current_branch(cwd)?;
        self.client.create(&NewReview {
            title: new.title.clone(),
            body: new.body.clone(),
            head,
            base: new.base.clone().filter(|b| !b.trim().is_empty()),
            draft: new.draft,
            reviewers: new.reviewers.clone(),
        })
    }

    fn capabilities(&self) -> ForgeCaps {
        self.client.capabilities()
    }

    fn set_open(
        &self,
        cwd: &Path,
        selector: &str,
        kind: TaskKind,
        open: bool,
    ) -> Result<String, String> {
        if kind == TaskKind::Issue {
            return Err(unsupported(
                self.client.kind().label(),
                "close or reopen an issue",
            ));
        }
        self.client.set_open(self.number_of(cwd, selector)?, open)
    }

    fn set_draft(&self, cwd: &Path, selector: &str, draft: bool) -> Result<String, String> {
        self.client.set_draft(self.number_of(cwd, selector)?, draft)
    }

    fn update_branch(&self, cwd: &Path, selector: &str) -> Result<String, String> {
        self.client.update_branch(self.number_of(cwd, selector)?)
    }

    fn rerun_checks(&self, cwd: &Path, selector: &str) -> Result<String, String> {
        self.client.rerun_checks(self.number_of(cwd, selector)?)
    }

    fn pr_files(&self, cwd: &Path, number: u64) -> Result<Vec<PrFile>, String> {
        let mut files = self.client.pr_files(number)?;
        if files.iter().any(|f| f.patch.is_empty()) {
            self.fill_patches(cwd, number, &mut files);
        }
        Ok(files)
    }

    fn pr_threads(&self, _cwd: &Path, number: u64) -> Result<PrThreads, String> {
        self.client.pr_threads(number)
    }

    fn pr_resolve_thread(
        &self,
        _cwd: &Path,
        number: u64,
        thread_id: &str,
        resolved: bool,
    ) -> Result<(), String> {
        self.client.resolve_thread(number, thread_id, resolved)
    }

    fn pr_thread_reply(
        &self,
        _cwd: &Path,
        number: u64,
        thread_id: &str,
        body: &str,
    ) -> Result<(), String> {
        self.client.thread_reply(number, thread_id, body)
    }

    fn pr_file_comment(
        &self,
        _cwd: &Path,
        number: u64,
        head_oid: &str,
        path: &str,
        body: &str,
    ) -> Result<(), String> {
        self.client.file_comment(number, head_oid, path, body)
    }

    fn edit(
        &self,
        cwd: &Path,
        selector: &str,
        kind: TaskKind,
        edit: &PrEdit,
    ) -> Result<String, String> {
        if kind == TaskKind::Issue {
            return Err(unsupported(self.client.kind().label(), "edit an issue"));
        }
        self.client.edit(self.number_of(cwd, selector)?, edit)
    }

    fn check_log(&self, _cwd: &Path, url: &str) -> Result<String, String> {
        self.client.check_log(url)
    }

    fn checks(&self, cwd: &Path, selector: &str) -> Result<Vec<CheckItem>, String> {
        let number = match parse_number(selector) {
            Ok(number) => number,
            Err(_) => {
                let branch = if selector.trim().is_empty() {
                    current_branch(cwd)?
                } else {
                    selector.trim().to_owned()
                };
                self.client
                    .pr_for_branch(&branch)?
                    .map(|review| review.pr.number)
                    .ok_or_else(|| format!("no pull request for branch '{branch}'"))?
            }
        };
        Ok(self.client.checks(number)?.items)
    }

    fn comment(&self, _cwd: &Path, selector: &str, body: &str) -> Result<(), String> {
        self.client.comment(parse_number(selector)?, body)
    }

    fn issue_comment(&self, _cwd: &Path, selector: &str, body: &str) -> Result<(), String> {
        self.client.issue_comment(parse_number(selector)?, body)
    }

    fn merge(&self, _cwd: &Path, selector: &str, method: MergeMethod) -> Result<String, String> {
        self.client.merge(parse_number(selector)?, method)
    }

    fn pr_review(
        &self,
        _cwd: &Path,
        number: u64,
        verdict: ReviewVerdict,
        body: &str,
    ) -> Result<(), String> {
        self.client.review(number, verdict, body)
    }

    fn issues(
        &self,
        _cwd: &Path,
        limit: usize,
        state: &str,
        query: Option<&str>,
    ) -> Result<Vec<IssueItem>, String> {
        self.client.issues(state, super::clamp_limit(limit), query)
    }

    fn issue_create(
        &self,
        _cwd: &Path,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<CreatedItem, String> {
        self.client.issue_create(title, body, labels)
    }
}

/// `Authorization: Basic base64(user:secret)`.
pub(super) fn basic_header(user: &str, secret: &str) -> String {
    format!(
        "Basic {}",
        crate::codec::base64_encode(format!("{user}:{secret}").as_bytes())
    )
}

/// Whether `url` has the same scheme, host and port as `base` (credentials only follow such links).
pub(super) fn same_origin(base: &str, url: &str) -> bool {
    let origin = |value: &str| {
        let (scheme, rest) = value.split_once("://")?;
        let authority = rest.split(['/', '?', '#']).next()?;
        Some((scheme.to_ascii_lowercase(), authority.to_ascii_lowercase()))
    };
    matches!((origin(base), origin(url)), (Some(a), Some(b)) if a == b)
}

/// A 2xx reply, or the classified failure text.
pub(super) fn ensure_ok(
    provider: &str,
    reply: crate::rest::Reply,
) -> Result<crate::rest::Reply, String> {
    if reply.ok() {
        Ok(reply)
    } else {
        Err(crate::rest::failure(provider, &reply, lumen_core::timeutil::now_secs()).to_string())
    }
}

/// `value[key]` as an owned string (empty when absent or not a string).
pub(super) fn str_at(value: &serde_json::Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// Percent-encode a path or query component.
pub(super) fn enc(text: &str) -> String {
    crate::codec::percent_encode(text)
}

/// Current Unix time in seconds.
pub(super) fn now() -> u64 {
    lumen_core::timeutil::now_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(conclusion: &str) -> CheckItem {
        CheckItem {
            name: "c".into(),
            status: "completed".into(),
            conclusion: conclusion.into(),
            url: String::new(),
        }
    }

    #[test]
    fn summary_text_counts_and_marks_incomplete_as_pending() {
        let mut summary = ChecksSummary {
            items: vec![
                item("success"),
                item("success"),
                item("failure"),
                item("pending"),
            ],
            incomplete: false,
        };
        assert_eq!(summary.text(), "2 passed, 1 failed, 1 pending");
        summary.items = vec![item("success")];
        assert_eq!(summary.text(), "1 passed");
        summary.incomplete = true;
        assert_eq!(
            summary.text(),
            "1 passed, 1 pending",
            "an unread page must not look green"
        );
        assert_eq!(ChecksSummary::default().text(), "");
    }

    #[test]
    fn credentials_only_follow_same_origin_links() {
        assert!(same_origin(
            "https://api.x.test/2.0",
            "https://api.x.test/2.0/next?page=2"
        ));
        assert!(!same_origin(
            "https://api.x.test/2.0",
            "https://evil.test/2.0"
        ));
        assert!(!same_origin("https://api.x.test", "http://api.x.test"));
        assert!(!same_origin(
            "https://api.x.test",
            "https://api.x.test:444/"
        ));
    }

    #[test]
    fn selectors_parse_numbers_and_urls() {
        assert_eq!(parse_number("#12").unwrap(), 12);
        assert_eq!(parse_number("https://git.test/o/r/pulls/7").unwrap(), 7);
        assert!(parse_number("feature/x").is_err());
        assert!(parse_number("feature/12").is_err());
    }
}
