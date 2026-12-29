//! Pull-request badges for workspace cards: the open PR (or MR) whose head branch matches a
//! worktree branch, fetched per repository off the UI thread through the forge layer and cached
//! until it ages out. A branch with no known open PR simply has no badge.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};
use lumen_integrations::forge::{
    ForgeKind, PrStatus, detect_remote, github_pr_list, gitlab_pr_list,
};

use crate::State;

/// How long a repository's open-PR list stays fresh before another fetch is allowed.
const PR_TTL: Duration = Duration::from_secs(300);
/// Most open pull requests requested per repository.
const PR_LIMIT: usize = 50;

/// The badge data one workspace card draws: the open request on its branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePr {
    pub number: u64,
    /// Lower-case state (`open`, `draft`, `merged`, `closed`).
    pub state: String,
    pub url: String,
    /// Check status reported by the forge (`passing`, `failing`, `pending`, ...); may be empty.
    pub checks: String,
}

impl WorkspacePr {
    fn from_status(status: &PrStatus) -> Self {
        Self {
            number: status.number,
            state: status.state.to_ascii_lowercase(),
            url: status.url.clone(),
            checks: status.checks.to_ascii_lowercase(),
        }
    }

    /// Short CI summary (`checks passing`, `checks failing`, ...); empty when the forge has none.
    #[must_use]
    pub fn ci_label(&self) -> String {
        let checks = self.checks.trim();
        if checks.is_empty() {
            String::new()
        } else {
            checks_text(checks)
        }
    }

    /// The review state in the interface language.
    #[must_use]
    pub fn state_text(&self) -> String {
        crate::i18n::tr(match self.state_label() {
            "draft" => "shell.workspaces.state_draft",
            "merged" => "shell.workspaces.state_merged",
            "closed" => "shell.workspaces.state_closed",
            _ => "shell.workspaces.state_open",
        })
    }

    /// Short badge text (`#42`) and whether it is a draft (muted).
    pub fn label(&self) -> String {
        format!("#{}", self.number)
    }

    pub fn is_draft(&self) -> bool {
        self.state == "draft"
    }

    /// Normalized review state: `open`, `draft`, `merged` or `closed`.
    #[must_use]
    pub fn state_label(&self) -> &'static str {
        match self.state.as_str() {
            "draft" => "draft",
            "merged" => "merged",
            "closed" => "closed",
            _ => "open",
        }
    }

    /// Coarse CI tone from the forge's check summary: `success`, `failure`, `pending` or
    /// `cancelled`; `None` when the forge reports no checks (`none`, empty or unknown wording).
    #[must_use]
    pub fn checks_tone(&self) -> Option<&'static str> {
        let checks = self.checks.trim().to_ascii_lowercase();
        if checks.is_empty() || checks == "none" {
            return None;
        }
        if checks.contains("fail") {
            return Some("failure");
        }
        if checks.contains("cancel") {
            return Some("cancelled");
        }
        if checks.contains("pending") || checks.contains("running") || checks.contains("queued") {
            return Some("pending");
        }
        if checks.contains("pass") || checks.contains("success") {
            return Some("success");
        }
        None
    }
}

type RepoBranches = HashMap<String, WorkspacePr>;

/// One scan: each repository path with the pull requests found for its branches.
type PrScan = Vec<(PathBuf, Vec<PrStatus>)>;

#[derive(Debug, Default)]
pub(crate) struct PrCache {
    /// Open requests per repository root, keyed by head branch.
    repos: HashMap<String, RepoBranches>,
    /// When each repository was last requested (successful or not), so failures wait a full TTL.
    attempted: HashMap<String, Instant>,
    job: Option<Job<PrScan>>,
    /// Requests whose checks just finished: repository, head branch and the new badge.
    finished: Vec<(PathBuf, String, WorkspacePr)>,
}

/// Fetch the open requests of one repository; a missing remote, unsupported forge or missing CLI
/// gives an empty list, never an error the UI would show.
fn fetch_repo(root: &Path) -> Vec<PrStatus> {
    let Some(remote) = detect_remote(root) else {
        return Vec::new();
    };
    match remote.kind {
        ForgeKind::GitHub => github_pr_list(root, PR_LIMIT).unwrap_or_default(),
        ForgeKind::GitLab => gitlab_pr_list(root, PR_LIMIT).unwrap_or_default(),
        _ => Vec::new(),
    }
}

impl PrCache {
    /// The open request whose head branch is `branch` in the repo at `root`.
    pub(crate) fn badge_for(&self, root: &Path, branch: &str) -> Option<WorkspacePr> {
        if branch.is_empty() {
            return None;
        }
        self.repos
            .get(&root.to_string_lossy().into_owned())?
            .get(branch)
            .cloned()
    }

    /// Scenes: store one repository's open requests without asking the forge CLI.
    pub(crate) fn seed(&mut self, root: &Path, prs: &[PrStatus]) {
        let _ = self.store_repo(root, prs);
    }

    /// Store a repository's open requests; true when the cached badges changed.
    fn store_repo(&mut self, root: &Path, prs: &[PrStatus]) -> bool {
        let branches: RepoBranches = prs
            .iter()
            .filter(|pr| !pr.head_ref.is_empty())
            .map(|pr| (pr.head_ref.clone(), WorkspacePr::from_status(pr)))
            .collect();
        let key = root.to_string_lossy().into_owned();
        if self.repos.get(&key) == Some(&branches) {
            return false;
        }
        if let Some(before) = self.repos.get(&key) {
            for (branch, pr) in &branches {
                let tone = pr.checks_tone();
                if matches!(tone, Some("success" | "failure"))
                    && before
                        .get(branch)
                        .is_some_and(|old| old.checks_tone() != tone)
                {
                    self.finished
                        .push((root.to_path_buf(), branch.clone(), pr.clone()));
                }
            }
        }
        self.repos.insert(key, branches);
        true
    }

    /// Poll the in-flight fetch and start another for any repository whose cache is stale.
    pub(crate) fn poll(
        &mut self,
        roots: &[PathBuf],
        live: bool,
        refresh: Option<Duration>,
    ) -> bool {
        let mut changed = false;
        if let Some(job) = self.job.take() {
            match job.poll() {
                JobPoll::Pending => self.job = Some(job),
                JobPoll::Done(results) => {
                    for (root, prs) in results {
                        changed |= self.store_repo(&root, &prs);
                    }
                }
                JobPoll::Lost => {}
            }
        }
        let keys: HashSet<String> = roots
            .iter()
            .map(|root| root.to_string_lossy().into_owned())
            .collect();
        self.repos.retain(|key, _| keys.contains(key));
        self.attempted.retain(|key, _| keys.contains(key));
        if !live || self.job.is_some() {
            return changed;
        }
        let now = Instant::now();
        let due: Vec<PathBuf> = roots
            .iter()
            .filter(|root| {
                let key = root.to_string_lossy().into_owned();
                self.attempted
                    .get(&key)
                    .is_none_or(|at| refresh.is_some_and(|ttl| now.duration_since(*at) >= ttl))
            })
            .cloned()
            .collect();
        if due.is_empty() {
            return changed;
        }
        for root in &due {
            self.attempted
                .insert(root.to_string_lossy().into_owned(), now);
        }
        self.job = Some(Job::spawn(crate::i18n::inherit(move || {
            due.into_iter()
                .map(|root| {
                    let prs = fetch_repo(&root);
                    (root, prs)
                })
                .collect()
        })));
        changed
    }

    pub(crate) fn pending(&self) -> bool {
        self.job.is_some()
    }
}

impl State {
    /// Poll the cached workspace PR badges; true when a fetch landed new data.
    pub(super) fn poll_prs(&mut self) -> bool {
        let roots: Vec<PathBuf> = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .map(|repo| repo.root.clone())
            .collect();
        // "Manual" reads each repository once; "Less often" waits three times as long.
        let refresh = match self.settings_ui().workflow().pr_auto_refresh.as_str() {
            "off" => None,
            "reduced" => Some(PR_TTL * 3),
            _ => Some(PR_TTL),
        };
        let changed = self.ws.nav.pr.poll(&roots, self.ws.nav.live, refresh);
        if changed {
            let vanished = self.note_workspace_prs();
            self.check_vanished_prs(vanished);
            self.announce_finished_checks();
        }
        changed
    }

    /// One toast, inbox entry and banner per request whose checks passed or failed.
    pub(crate) fn announce_finished_checks(&mut self) {
        for (root, branch, pr) in std::mem::take(&mut self.ws.nav.pr.finished) {
            let folder = self
                .ws
                .nav
                .list
                .repos
                .iter()
                .find(|repo| repo.root == root)
                .and_then(|repo| {
                    repo.items
                        .iter()
                        .find(|item| item.entry.branch.as_deref() == Some(branch.as_str()))
                })
                .map_or_else(|| root.clone(), |item| item.entry.path.clone());
            let number = pr.number.to_string();
            let title = crate::i18n::tr_args(
                if pr.checks_tone() == Some("failure") {
                    "state.msg.checks_failed_on_pr"
                } else {
                    "state.msg.checks_passed_on_pr"
                },
                &[("n", crate::i18n::Arg::Str(&number))],
            );
            let failed = pr.checks_tone() == Some("failure");
            let target = crate::pr_notice::pr_target(&folder.to_string_lossy(), pr.number, failed);
            let repo = root
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let body = format!("{repo} · {branch}");
            self.record_job_at(&target, &folder, &title, &body);
        }
    }

    pub(super) fn prs_pending(&self) -> bool {
        self.ws.nav.pr.pending()
    }
}

/// `CI <summary>` in the interface language. The forges report `none`, one word, or counts such
/// as `3 passed, 1 failed`; wording this does not know is shown as sent.
fn checks_text(checks: &str) -> String {
    match checks {
        "passing" => return crate::i18n::tr("korean.pr.ci_passing"),
        "failing" => return crate::i18n::tr("korean.pr.ci_failing"),
        "pending" => return crate::i18n::tr("korean.pr.ci_pending"),
        "none" => return crate::i18n::tr("korean.pr.ci_none"),
        _ => {}
    }
    let parts: Vec<String> = checks
        .split(", ")
        .map(|part| {
            let id = match part.split_once(' ') {
                Some((_, "passed")) => "korean.pr.passed",
                Some((_, "failed")) => "chat_agents.tool.failed_count",
                Some((_, "pending")) => "korean.pr.pending",
                _ => return part.to_owned(),
            };
            let n = part.split(' ').next().unwrap_or_default();
            crate::i18n::tr_with(id, &[("n", &n)])
        })
        .collect();
    crate::i18n::tr_with("korean.pr.ci", &[("checks", &parts.join(", "))])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(number: u64, branch: &str, state: &str) -> PrStatus {
        PrStatus {
            number,
            title: "Change".into(),
            state: state.into(),
            url: format!("https://pr.internal/pull/{number}"),
            head_ref: branch.into(),
            base_ref: "main".into(),
            mergeable: "MERGEABLE".into(),
            checks: String::new(),
        }
    }

    #[test]
    fn checks_finishing_are_reported_once() {
        let mut cache = PrCache::default();
        let root = Path::new("repo");
        let mut request = pr(7, "topic", "OPEN");
        request.checks = "pending".into();
        cache.seed(root, std::slice::from_ref(&request));
        request.checks = "failing".into();
        cache.seed(root, std::slice::from_ref(&request));
        cache.seed(root, std::slice::from_ref(&request));
        assert_eq!(cache.finished.len(), 1);
    }

    #[test]
    fn cache_matches_branch_and_hides_unknown_branches() {
        let mut cache = PrCache::default();
        let root = Path::new("/work/atlas");
        cache.seed(
            root,
            &[
                pr(42, "wt/feature-login", "OPEN"),
                pr(7, "draft/x", "DRAFT"),
            ],
        );
        let open = cache.badge_for(root, "wt/feature-login").expect("open pr");
        assert_eq!(
            (open.number, open.label().as_str(), open.state.as_str()),
            (42, "#42", "open")
        );
        assert!(!open.is_draft());
        let draft = cache.badge_for(root, "draft/x").expect("draft pr");
        assert!(draft.is_draft());
        assert_eq!(cache.badge_for(root, "wt/unknown"), None);
        assert_eq!(cache.badge_for(root, ""), None);
        assert_eq!(
            cache.badge_for(Path::new("/work/other"), "wt/feature-login"),
            None
        );
    }

    #[test]
    fn repositories_that_left_the_workspace_list_are_forgotten() {
        let mut cache = PrCache::default();
        let atlas = Path::new("/work/atlas");
        let other = Path::new("/work/other");
        cache.seed(atlas, &[pr(1, "main", "OPEN")]);
        cache.seed(other, &[pr(2, "main", "OPEN")]);
        assert!(cache.badge_for(atlas, "main").is_some());
        assert!(cache.badge_for(other, "main").is_some());
        cache.poll(&[atlas.to_path_buf()], false, None);
        assert!(cache.badge_for(atlas, "main").is_some());
        assert!(cache.badge_for(other, "main").is_none());
        assert!(!cache.repos.contains_key("/work/other"));
        cache.poll(&[], false, None);
        assert!(cache.repos.is_empty());
    }
}
