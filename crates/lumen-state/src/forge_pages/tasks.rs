//! Git-host and issue-tracker task fetching (runs on a worker thread).

use lumen_integrations::forge::{
    Forge, ForgeTask, GitHubForge, GitLabForge, detect_remote, github_available, gitlab_available,
    jira_configured, jira_issues, linear_configured, linear_issues, tasks_from_issues,
    tasks_from_prs,
};

pub(super) fn fetch_tasks(
    cwd: &std::path::Path,
    source: &str,
    state: &str,
) -> Result<Vec<ForgeTask>, String> {
    match source {
        "github" => {
            let remote = detect_remote(cwd);
            let kind = remote.as_ref().map(|remote| remote.kind);
            if kind.is_some() && kind != Some(lumen_integrations::forge::ForgeKind::GitHub) {
                return Ok(Vec::new());
            }
            if !github_available() {
                return Err("gh is not installed or not on PATH".to_owned());
            }
            let forge = GitHubForge;
            let issues = forge.issues(cwd, 20, state, None)?;
            let prs = forge.pr_list(cwd, 20, state, None)?;
            let mut out = tasks_from_issues(&issues);
            out.extend(tasks_from_prs("github", &prs));
            Ok(out)
        }
        "gitlab" => {
            let remote = detect_remote(cwd);
            if remote.as_ref().map(|remote| remote.kind)
                != Some(lumen_integrations::forge::ForgeKind::GitLab)
            {
                return Ok(Vec::new());
            }
            if !gitlab_available() {
                return Err("glab is not installed or not on PATH".to_owned());
            }
            let forge = GitLabForge;
            let issues = forge.issues(cwd, 20, state, None)?;
            let prs = forge.pr_list(cwd, 20, state, None)?;
            let mut out = tasks_from_issues(&issues);
            out.extend(tasks_from_prs("gitlab", &prs));
            Ok(out)
        }
        "linear" => {
            if !linear_configured() {
                return Err("not configured: set LINEAR_API_KEY".to_owned());
            }
            let issues = linear_issues("", 20)?;
            Ok(tasks_from_issues(&issues))
        }
        _ => {
            if !jira_configured() {
                return Err(
                    "not configured: set JIRA_BASE_URL, JIRA_EMAIL, and JIRA_API_TOKEN (or JIRA_TOKEN)"
                        .to_owned(),
                );
            }
            let issues = jira_issues("", 20)?;
            Ok(tasks_from_issues(&issues))
        }
    }
}
