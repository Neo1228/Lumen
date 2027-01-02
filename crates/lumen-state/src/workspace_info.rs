//! Footer facts under the composer: the machine
//! name and the workspace's git branch (or `Commit <sha> (not a branch)` when detached).
//!
//! Both are read on a [`Job`], never on the UI thread, and cached: the branch is re-read when the
//! workspace changes and every [`BRANCH_RECHECK`] while the app runs (a checkout in the terminal
//! shows up without a restart).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};

use crate::State;

/// How often the branch is re-read while the app is open.
const BRANCH_RECHECK: Duration = Duration::from_secs(3);

/// Machine and branch used when the app runs on seed data, so scenes are reproducible.
const SEED_HOST: &str = "workstation";
const SEED_BRANCH: &str = "main";

#[derive(Default)]
pub(crate) struct WorkspaceInfo {
    branch: Option<String>,
    branch_root: Option<PathBuf>,
    branch_checked: Option<Instant>,
    branch_job: Option<(PathBuf, Job<Option<String>>)>,
    host: Option<String>,
    host_job: Option<Job<String>>,
    /// When the name was last asked for; `None` for a seeded one, which stays.
    host_checked: Option<Instant>,
}

/// `HEAD` and a `.git` pointer file are tiny; a large one is not a repository description.
const MAX_HEAD_BYTES: u64 = 4 * 1024;
const MAX_GIT_POINTER_BYTES: u64 = 64 * 1024;

fn read_small(path: &Path, cap: u64) -> Option<String> {
    crate::persist::read_capped_at(path, cap).ok()
}

/// Short text for the HEAD of the repository containing `start`: the branch name, or the first
/// 7 hex digits of a detached commit. `None` outside a repository.
pub(crate) fn read_head(start: &Path) -> Option<String> {
    let mut dir = Some(start);
    while let Some(current) = dir {
        let dot_git = current.join(".git");
        if dot_git.is_dir() {
            return parse_head(&read_small(&dot_git.join("HEAD"), MAX_HEAD_BYTES)?);
        }
        if dot_git.is_file() {
            // A linked worktree or submodule: `.git` is a file `gitdir: <path>`.
            let text = read_small(&dot_git, MAX_GIT_POINTER_BYTES)?;
            let target = text.trim().strip_prefix("gitdir:")?.trim();
            let git_dir = if Path::new(target).is_absolute() {
                PathBuf::from(target)
            } else {
                current.join(target)
            };
            return parse_head(&read_small(&git_dir.join("HEAD"), MAX_HEAD_BYTES)?);
        }
        dir = current.parent();
    }
    None
}

fn parse_head(head: &str) -> Option<String> {
    let head = head.trim();
    if let Some(reference) = head.strip_prefix("ref:") {
        let reference = reference.trim();
        return Some(
            reference
                .strip_prefix("refs/heads/")
                .unwrap_or(reference)
                .to_owned(),
        );
    }
    (head.len() >= 7 && head.bytes().all(|b| b.is_ascii_hexdigit())).then(|| head[..7].to_owned())
}

/// True when `read_head` returned a detached short sha rather than a branch name.
pub fn is_detached_head(label: &str) -> bool {
    label.len() == 7 && label.bytes().all(|b| b.is_ascii_hexdigit())
}

/// How long the computer's name is believed: nothing says when it changes.
const NAME_FRESH: Duration = Duration::from_secs(5 * 60);

/// The name of the computer, asked of the system once for the process and again after
/// [`NAME_FRESH`].
fn machine_name() -> String {
    static KNOWN: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    remembered(&mut known, Instant::now(), read_machine_name)
}

fn remembered(
    known: &mut Option<(Instant, String)>,
    now: Instant,
    read: impl FnOnce() -> String,
) -> String {
    if let Some((at, name)) = known
        && now.saturating_duration_since(*at) < NAME_FRESH
    {
        return name.clone();
    }
    let name = read();
    *known = Some((now, name.clone()));
    name
}

fn read_machine_name() -> String {
    #[cfg(target_os = "macos")]
    if let Ok(out) = lumen_common::proc::command("scutil")
        .args(["--get", "ComputerName"])
        .output()
    {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !name.is_empty() {
            return name;
        }
    }
    if let Ok(out) = lumen_common::proc::command("hostname").output() {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let name = name.strip_suffix(".local").unwrap_or(&name).to_owned();
        if !name.is_empty() {
            return name;
        }
    }
    lumen_common::proc::login_env::var(lumen_core::env::HOSTNAME)
        .ok()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "this computer".to_owned())
}

impl State {
    /// Pin the footer/header branch and host name for tests and scenes (no repository read).
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_workspace_info(&mut self, branch: &str, host: &str) {
        self.ws.info.branch = Some(branch.to_owned());
        self.ws.info.host = Some(host.to_owned());
        self.ws.info.host_checked = None;
    }

    /// Git branch (or detached short sha) of the active workspace; `None` outside a repository
    /// or until the first background read lands. Cached; see the module docs.
    pub fn workspace_branch(&self) -> Option<String> {
        if self.host.sample_data {
            return Some(SEED_BRANCH.to_owned());
        }
        self.ws.info.branch.clone()
    }

    /// Scenes: a fixed host name instead of the machine's.
    pub(crate) fn seed_scene_host(&mut self) {
        self.ws.info.host = Some(SEED_HOST.to_owned());
        self.ws.info.host_job = None;
        self.ws.info.host_checked = None;
    }

    /// Drop the cached branch (workspace switched): the next tick re-reads it.
    pub(crate) fn invalidate_workspace_branch(&mut self) {
        self.ws.info.branch = None;
        self.ws.info.branch_root = None;
        self.ws.info.branch_checked = None;
        self.ws.info.branch_job = None;
    }

    /// True while a host-name or branch read is running or about to start: only a poll notices
    /// when it finishes.
    pub(crate) fn info_reads_pending(&self) -> bool {
        !self.host.headless
            && (self.ws.info.host.is_none()
                || self.ws.info.host_job.is_some()
                || self.ws.info.branch_job.is_some())
    }

    /// True while a host-name or branch read worker is running.
    pub(crate) fn info_jobs_pending(&self) -> bool {
        self.ws.info.host_job.is_some() || self.ws.info.branch_job.is_some()
    }

    /// Advance the background reads; true when something the footer shows changed.
    pub(crate) fn poll_workspace_info(&mut self) -> bool {
        if self.host.headless {
            return false;
        }
        let mut changed = false;
        let old_name = self
            .ws
            .info
            .host_checked
            .is_some_and(|at| at.elapsed() >= NAME_FRESH);
        if (self.ws.info.host.is_none() || old_name) && self.ws.info.host_job.is_none() {
            self.ws.info.host_checked = Some(Instant::now());
            self.ws.info.host_job = Some(Job::spawn(machine_name));
        }
        if let Some(job) = &self.ws.info.host_job {
            match job.poll() {
                JobPoll::Pending => {}
                JobPoll::Done(name) => {
                    changed = self.ws.info.host.as_ref() != Some(&name);
                    self.ws.info.host = Some(name);
                    self.ws.info.host_job = None;
                }
                JobPoll::Lost => {
                    self.ws.info.host = Some("this computer".into());
                    self.ws.info.host_job = None;
                }
            }
        }
        if let Some((root, job)) = &self.ws.info.branch_job {
            match job.poll() {
                JobPoll::Pending => {}
                result => {
                    let root = root.clone();
                    let value = match result {
                        JobPoll::Done(value) => value,
                        _ => None,
                    };
                    self.ws.info.branch_job = None;
                    // Ignore an answer for a workspace the user already left.
                    if root == self.ws.cwd {
                        changed = self.ws.info.branch != value;
                        self.ws.info.branch = value;
                        self.ws.info.branch_root = Some(root);
                    }
                }
            }
        }
        let stale = self.ws.info.branch_root.as_deref() != Some(self.ws.cwd.as_path())
            || self
                .ws
                .info
                .branch_checked
                .is_none_or(|at| at.elapsed() >= BRANCH_RECHECK);
        if stale && self.ws.info.branch_job.is_none() {
            let root = self.ws.cwd.clone();
            let work_root = root.clone();
            self.ws.info.branch_checked = Some(Instant::now());
            self.ws.info.branch_job = Some((root, Job::spawn(move || read_head(&work_root))));
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_read_again_only_after_some_minutes() {
        let start = Instant::now();
        let mut known = None;
        let read = |name: &str| {
            let name = name.to_owned();
            move || name
        };
        assert_eq!(remembered(&mut known, start, read("one")), "one");
        let soon = start + NAME_FRESH - Duration::from_secs(1);
        assert_eq!(remembered(&mut known, soon, read("two")), "one");
        let later = start + NAME_FRESH;
        assert_eq!(remembered(&mut known, later, read("two")), "two");
    }
}
