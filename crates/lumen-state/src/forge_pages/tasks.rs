//! Git-host and issue-tracker task fetching across known repositories (runs on a worker thread).

use std::path::{Path, PathBuf};

use lumen_integrations::forge::{
    Forge, ForgeKind, ForgeTask, GitHubForge, GitLabForge, detect_remote, github_available,
    github_viewer_login, gitlab_available, jira_configured, jira_issues, linear_configured,
    linear_issues, tasks_from_issues, tasks_from_pr_rows,
};

use super::model::TaskRepo;
use crate::State;

/// Most rows requested per repository and source.
const ROW_LIMIT: usize = 36;
/// Most rows kept across every repository of one source (the cross-repo display cap).
const CROSS_REPO_LIMIT: usize = 100;

/// Result of one source's fetch across repositories.
#[derive(Clone, Debug, Default)]
pub(super) struct TaskFetch {
    pub items: Vec<ForgeTask>,
    /// Per-repository failures: (repository label, error).
    pub failed: Vec<(String, String)>,
    /// Whole-source failure (CLI missing, Linear/Jira not configured).
    pub error: Option<String>,
    pub viewer_login: Option<String>,
}

fn repo_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn repo_web_url(path: &Path) -> String {
    detect_remote(path)
        .map(|remote| {
            if remote.owner.is_empty() {
                format!("https://{}/{}", remote.host, remote.repo)
            } else {
                format!("https://{}/{}/{}", remote.host, remote.owner, remote.repo)
            }
        })
        .unwrap_or_default()
}

fn has_git_dir(path: &Path) -> bool {
    path.join(".git").exists()
}

impl State {
    /// Every repository the Tasks page can read: the active workspace, the scanned workspace
    /// repositories, project members and recent workspaces, deduplicated by canonical path.
    pub fn task_repos(&self) -> Vec<TaskRepo> {
        let mut paths: Vec<PathBuf> = Vec::new();
        paths.push(self.cwd.clone());
        if let Some(active) = &self.projects.active
            && let Some(project) = self.projects.projects.iter().find(|p| &p.id == active)
        {
            for member in &project.members {
                paths.push(PathBuf::from(&member.path));
            }
            if !project.task_root.is_empty() {
                let root = PathBuf::from(&project.task_root);
                if has_git_dir(&root) {
                    paths.push(root);
                }
            }
        }
        for project in &self.projects.projects {
            for member in &project.members {
                paths.push(PathBuf::from(&member.path));
            }
        }
        for root in self.scanned_repo_roots() {
            paths.push(root);
        }
        for recent in &self.recent_workspaces {
            paths.push(PathBuf::from(recent));
        }
        let cwd_canon = std::fs::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone());
        let mut seen: Vec<PathBuf> = Vec::new();
        let mut out: Vec<TaskRepo> = Vec::new();
        for path in paths {
            if !path.is_dir() {
                continue;
            }
            let is_cwd = std::fs::canonicalize(&path)
                .map(|canon| canon == cwd_canon)
                .unwrap_or(false);
            if !is_cwd && !has_git_dir(&path) {
                continue;
            }
            let canon = std::fs::canonicalize(&path).unwrap_or(path);
            if seen.iter().any(|known| known == &canon) {
                continue;
            }
            seen.push(canon.clone());
            out.push(TaskRepo {
                path: canon.to_string_lossy().into_owned(),
                label: repo_label(&canon),
                web_url: repo_web_url(&canon),
            });
            if out.len() >= 12 {
                break;
            }
        }
        // The active repository first, then alphabetical by label.
        out.sort_by(|a, b| {
            let active_a = Path::new(&a.path) == cwd_canon;
            let active_b = Path::new(&b.path) == cwd_canon;
            active_b
                .cmp(&active_a)
                .then(a.label.to_lowercase().cmp(&b.label.to_lowercase()))
        });
        out
    }

    /// The repositories selected by the Tasks scope selector.
    pub fn task_selected_repos(&self) -> Vec<TaskRepo> {
        let all = self.task_repos();
        match &self.forge.tasks.repo_filter {
            None => all,
            Some(selected) => all
                .into_iter()
                .filter(|repo| selected.iter().any(|path| path == &repo.path))
                .collect(),
        }
    }
}

fn tag_repo(tasks: &mut [ForgeTask], label: &str) {
    for task in tasks {
        if task.repo.is_empty() {
            task.repo = label.to_owned();
        }
    }
}

fn sort_and_cap(tasks: &mut Vec<ForgeTask>) {
    tasks.sort_by(|a, b| {
        let left = super::task_page::parse_iso8601(&a.updated_at).unwrap_or(0);
        let right = super::task_page::parse_iso8601(&b.updated_at).unwrap_or(0);
        right.cmp(&left)
    });
    tasks.truncate(CROSS_REPO_LIMIT);
}

/// Fetch one source across `repos`.
pub(super) fn fetch_tasks(repos: &[TaskRepo], source: &str, state: &str) -> TaskFetch {
    match source {
        "github" => {
            let mut result = TaskFetch::default();
            if !github_available() {
                result.error = Some("gh is not installed or not on PATH".to_owned());
                return result;
            }
            if let Ok(login) = github_viewer_login()
                && !login.is_empty()
            {
                result.viewer_login = Some(login);
            }
            let forge = GitHubForge;
            for repo in repos {
                let cwd = PathBuf::from(&repo.path);
                let remote = detect_remote(&cwd);
                if let Some(remote) = &remote
                    && remote.kind != ForgeKind::GitHub
                {
                    continue;
                }
                let outcome = (|| -> Result<Vec<ForgeTask>, String> {
                    let issues = forge.issues(&cwd, ROW_LIMIT, state, None)?;
                    let prs = forge.pr_rows(&cwd, ROW_LIMIT, state, None)?;
                    let mut out = tasks_from_issues(&issues);
                    out.extend(tasks_from_pr_rows("github", &prs));
                    Ok(out)
                })();
                match outcome {
                    Ok(mut items) => {
                        tag_repo(&mut items, &repo.label);
                        result.items.extend(items);
                    }
                    Err(err) => result.failed.push((repo.label.clone(), err)),
                }
            }
            sort_and_cap(&mut result.items);
            result
        }
        "gitlab" => {
            let mut result = TaskFetch::default();
            if !gitlab_available() {
                result.error = Some("glab is not installed or not on PATH".to_owned());
                return result;
            }
            let forge = GitLabForge;
            for repo in repos {
                let cwd = PathBuf::from(&repo.path);
                let remote = detect_remote(&cwd);
                if remote.as_ref().map(|remote| remote.kind) != Some(ForgeKind::GitLab) {
                    continue;
                }
                let outcome = (|| -> Result<Vec<ForgeTask>, String> {
                    let issues = forge.issues(&cwd, ROW_LIMIT, state, None)?;
                    let prs = forge.pr_rows(&cwd, ROW_LIMIT, state, None)?;
                    let mut out = tasks_from_issues(&issues);
                    out.extend(tasks_from_pr_rows("gitlab", &prs));
                    Ok(out)
                })();
                match outcome {
                    Ok(mut items) => {
                        tag_repo(&mut items, &repo.label);
                        result.items.extend(items);
                    }
                    Err(err) => result.failed.push((repo.label.clone(), err)),
                }
            }
            sort_and_cap(&mut result.items);
            result
        }
        "linear" => {
            let mut result = TaskFetch::default();
            if !linear_configured() {
                result.error = Some("not configured: set LINEAR_API_KEY".to_owned());
                return result;
            }
            match linear_issues("", ROW_LIMIT) {
                Ok(issues) => result.items = tasks_from_issues(&issues),
                Err(err) => result.error = Some(err),
            }
            result
        }
        _ => {
            let mut result = TaskFetch::default();
            if !jira_configured() {
                result.error = Some(
                    "not configured: set JIRA_BASE_URL, JIRA_EMAIL, and JIRA_API_TOKEN (or JIRA_TOKEN)"
                        .to_owned(),
                );
                return result;
            }
            match jira_issues("", ROW_LIMIT) {
                Ok(issues) => result.items = tasks_from_issues(&issues),
                Err(err) => result.error = Some(err),
            }
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_labels_come_from_the_path_name() {
        assert_eq!(repo_label(Path::new("/tmp/alpha")), "alpha");
        assert_eq!(repo_label(Path::new("/tmp/beta/")), "beta");
    }

    #[test]
    fn tagging_only_fills_empty_repo_names() {
        let mut tasks = vec![
            ForgeTask {
                repo: String::new(),
                ..ForgeTask::default()
            },
            ForgeTask {
                repo: "keep".into(),
                ..ForgeTask::default()
            },
        ];
        tag_repo(&mut tasks, "alpha");
        assert_eq!(tasks[0].repo, "alpha");
        assert_eq!(tasks[1].repo, "keep");
    }

    #[test]
    fn cross_repo_sort_and_cap_orders_newest_first() {
        let task = |id: &str, updated: &str| ForgeTask {
            id: id.into(),
            updated_at: updated.into(),
            ..ForgeTask::default()
        };
        let mut tasks = vec![
            task("old", "2026-01-01T00:00:00Z"),
            task("new", "2026-12-01T00:00:00Z"),
            task("mid", "2026-06-01T00:00:00Z"),
        ];
        sort_and_cap(&mut tasks);
        assert_eq!(tasks[0].id, "new");
        assert_eq!(tasks[2].id, "old");
    }
}
