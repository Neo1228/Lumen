//! Lifecycle commands of a pull/merge request or issue: close and reopen, draft and ready,
//! update from the base branch and re-run failed checks. GitHub drives `gh`, GitLab `glab`.

use std::path::Path;

use super::github::non_empty_selector as gh_selector;
use super::gitlab::{non_empty_selector as gl_selector, resolve_mr_iid, run_glab};
use super::{CheckItem, TaskKind};

fn run_gh(cwd: &Path, args: &[&str]) -> Result<String, String> {
    super::process::run_cli(
        "gh",
        args,
        Some(cwd),
        super::CLI_TIMEOUT,
        super::CLI_OUTPUT_CAP,
    )
    .map_err(String::from)
}

fn said(stdout: &str, fallback: String) -> String {
    let line = stdout.lines().map(str::trim).find(|l| !l.is_empty());
    line.map_or(fallback, str::to_owned)
}

/// Close or reopen a GitHub pull request or issue.
pub(super) fn github_set_open(
    cwd: &Path,
    selector: &str,
    kind: TaskKind,
    open: bool,
) -> Result<String, String> {
    let selector = gh_selector(selector).map_err(String::from)?;
    let noun = if kind == TaskKind::PullRequest {
        "pr"
    } else {
        "issue"
    };
    let verb = if open { "reopen" } else { "close" };
    let out = run_gh(cwd, &[noun, verb, selector])?;
    Ok(said(&out, format!("{verb} {selector}")))
}

/// Mark a GitHub pull request ready for review, or back to draft.
pub(super) fn github_set_draft(cwd: &Path, selector: &str, draft: bool) -> Result<String, String> {
    let selector = gh_selector(selector).map_err(String::from)?;
    let mut args = vec!["pr", "ready", selector];
    if draft {
        args.push("--undo");
    }
    let out = run_gh(cwd, &args)?;
    Ok(said(&out, format!("updated {selector}")))
}

/// Merge the base branch into a GitHub pull request branch.
pub(super) fn github_update_branch(cwd: &Path, selector: &str) -> Result<String, String> {
    let selector = gh_selector(selector).map_err(String::from)?;
    let out = run_gh(cwd, &["pr", "update-branch", selector])?;
    Ok(said(&out, format!("updated the branch of {selector}")))
}

/// Whether a check ended badly enough that re-running it makes sense.
fn failed(check: &CheckItem) -> bool {
    check.is_rerunnable()
}

impl CheckItem {
    /// Whether the check ended badly enough that re-running it makes sense.
    #[must_use]
    pub fn is_rerunnable(&self) -> bool {
        matches!(
            self.conclusion.to_ascii_uppercase().as_str(),
            "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "STARTUP_FAILURE" | "ACTION_REQUIRED"
        )
    }
}

/// The id after `marker` in a check URL (`.../actions/runs/<id>/job/<n>`, `.../-/jobs/<id>`).
fn id_after(url: &str, marker: &str) -> Option<String> {
    let tail = url.split_once(marker)?.1;
    let id: String = tail.chars().take_while(char::is_ascii_digit).collect();
    (!id.is_empty()).then_some(id)
}

/// Workflow run ids of the failed checks, each once.
fn github_run_ids(checks: &[CheckItem]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in checks
        .iter()
        .filter(|c| failed(c))
        .filter_map(|c| id_after(&c.url, "/actions/runs/"))
    {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// Re-run the failed jobs of every workflow run that has a failed check.
pub(super) fn github_rerun_checks(cwd: &Path, checks: &[CheckItem]) -> Result<String, String> {
    let ids = github_run_ids(checks);
    if ids.is_empty() {
        return Err("no failed workflow run to re-run".to_owned());
    }
    for id in &ids {
        run_gh(cwd, &["run", "rerun", id, "--failed"])?;
    }
    Ok(format!("Re-running {} workflow run(s)", ids.len()))
}

/// Close or reopen a GitLab merge request or issue.
pub(super) fn gitlab_set_open(
    cwd: &Path,
    selector: &str,
    kind: TaskKind,
    open: bool,
) -> Result<String, String> {
    let verb = if open { "reopen" } else { "close" };
    let (noun, iid) = if kind == TaskKind::PullRequest {
        ("mr", resolve_mr_iid(cwd, selector).map_err(String::from)?)
    } else {
        let selector = gl_selector(selector).map_err(String::from)?;
        let iid = selector
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or(selector)
            .to_owned();
        ("issue", iid)
    };
    let out = run_glab(cwd, &[noun, verb, &iid]).map_err(String::from)?;
    Ok(said(&out, format!("{verb} {iid}")))
}

/// Mark a GitLab merge request ready, or back to draft.
pub(super) fn gitlab_set_draft(cwd: &Path, selector: &str, draft: bool) -> Result<String, String> {
    let iid = resolve_mr_iid(cwd, selector).map_err(String::from)?;
    let flag = if draft { "--draft" } else { "--ready" };
    let out = run_glab(cwd, &["mr", "update", &iid, flag]).map_err(String::from)?;
    Ok(said(&out, format!("updated !{iid}")))
}

/// Rebase a GitLab merge request onto its target branch.
pub(super) fn gitlab_update_branch(cwd: &Path, selector: &str) -> Result<String, String> {
    let iid = resolve_mr_iid(cwd, selector).map_err(String::from)?;
    let endpoint = format!("projects/:id/merge_requests/{iid}/rebase");
    run_glab(cwd, &["api", "--method", "PUT", &endpoint]).map_err(String::from)?;
    Ok(format!("Rebasing !{iid} onto its target branch"))
}

/// Retry every failed job of a GitLab pipeline.
pub(super) fn gitlab_rerun_checks(cwd: &Path, checks: &[CheckItem]) -> Result<String, String> {
    let mut ids: Vec<String> = Vec::new();
    for id in checks
        .iter()
        .filter(|c| failed(c))
        .filter_map(|c| id_after(&c.url, "/-/jobs/"))
    {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return Err("no failed job to retry".to_owned());
    }
    for id in &ids {
        run_glab(cwd, &["ci", "retry", id]).map_err(String::from)?;
    }
    Ok(format!("Retrying {} job(s)", ids.len()))
}

/// Tail of the log of the GitHub Actions job behind a check's web address.
///
/// # Errors
/// The address names no workflow job or `gh` failed.
pub(super) fn github_check_log(cwd: &Path, url: &str) -> Result<String, String> {
    let out = if let Some(job) = id_after(url, "/job/") {
        run_gh(cwd, &["run", "view", "--job", &job, "--log"])?
    } else if let Some(run) = id_after(url, "/actions/runs/") {
        run_gh(cwd, &["run", "view", &run, "--log-failed"])?
    } else {
        return Err("this check has no GitHub Actions log".to_owned());
    };
    Ok(super::hosted::tail_lines(&out, super::hosted::LOG_LINES))
}

/// Tail of the trace of the GitLab CI job behind a check's web address.
///
/// # Errors
/// The address names no job or `glab` failed.
pub(super) fn gitlab_check_log(cwd: &Path, url: &str) -> Result<String, String> {
    let job = id_after(url, "/-/jobs/").ok_or("this check has no GitLab job log")?;
    let endpoint = format!("projects/:id/jobs/{job}/trace");
    let out = run_glab(cwd, &["api", &endpoint]).map_err(String::from)?;
    Ok(super::hosted::tail_lines(&out, super::hosted::LOG_LINES))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(conclusion: &str, url: &str) -> CheckItem {
        CheckItem {
            name: "x".to_owned(),
            status: "completed".to_owned(),
            conclusion: conclusion.to_owned(),
            url: url.to_owned(),
        }
    }

    #[test]
    fn only_failed_checks_give_their_run_once() {
        let checks = [
            check("FAILURE", "https://github.com/o/r/actions/runs/11/job/1"),
            check("FAILURE", "https://github.com/o/r/actions/runs/11/job/2"),
            check("SUCCESS", "https://github.com/o/r/actions/runs/12/job/3"),
            check("CANCELLED", "https://github.com/o/r/actions/runs/13/job/4"),
            check("FAILURE", "https://ci.internal/build/9"),
        ];
        assert_eq!(github_run_ids(&checks), ["11", "13"]);
        assert_eq!(
            id_after("https://gitlab.com/g/r/-/jobs/77", "/-/jobs/").as_deref(),
            Some("77")
        );
    }
}
