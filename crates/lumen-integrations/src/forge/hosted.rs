//! The review-host contract shared by Bitbucket, Gitea/Forgejo and Azure DevOps: auth status, branch to
//! pull request lookup, checks summary and pull request creation, plus the [`Forge`] adapter that makes
//! such a client usable wherever GitHub and GitLab are.

use std::path::Path;
use std::time::Duration;

use super::process::run_bounded;
use super::{
    CheckItem, CommentItem, CreatedItem, Forge, ForgeKind, IssueItem, MergeMethod, PrDetail,
    PrStatus,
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
    selector
        .trim()
        .trim_start_matches('#')
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .parse()
        .map_err(|_| format!("'{selector}' is not a pull request number"))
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
        let head = current_branch(cwd)?;
        self.client.create(&NewReview {
            title: title.to_owned(),
            body: body.to_owned(),
            head,
            base: base.map(str::to_owned),
            draft: false,
        })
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
    }
}
