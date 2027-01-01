//! Reading and changing a repository's linked worktrees: the list the sidebar shows, the evidence
//! the cleanup dialog weighs (clean, merged, ahead/behind) and the create/remove calls behind the
//! "new workspace" dialog. Every call is one bounded `git -C <path>` child, safe to run on a worker.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use crate::error::WorkspaceError;
use lumen_core::proc::{self, CaptureLimits, WaitOutcome};
#[cfg(test)]
mod deadline_tests;
mod exclude;
mod held;
mod run;
use exclude::exclude_folder;
pub use run::cancellable;
pub mod apply;
pub mod snapshot;
use self::run::{git, quiet_git_ok};
pub use run::fetch_base;
mod ignored;
pub use ignored::ignored_losses;

/// Longest one git child runs.
const GIT_TIMEOUT: Duration = Duration::from_secs(10);
/// Output kept per stream.
const MAX_GIT_BYTES: usize = 512 * 1024;
const GIT_GRACE: Duration = Duration::from_millis(500);
/// Most worktrees and branches read from one repository.
const MAX_ENTRIES: usize = 200;

/// One entry of `git worktree list --porcelain`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreeEntry {
    pub path: PathBuf,
    /// Full commit id of `HEAD`; empty for a bare entry.
    pub head: String,
    /// Short branch name; `None` while `HEAD` is detached or the entry is bare.
    pub branch: Option<String>,
    pub detached: bool,
    pub bare: bool,
    pub locked: bool,
    pub prunable: bool,
}

/// What the cleanup dialog knows about one worktree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Evidence {
    /// Tracked changes plus untracked files.
    pub dirty: usize,
    /// Commits the branch has that its upstream lacks (`None` without an upstream).
    pub ahead: Option<usize>,
    /// Commits the upstream has that the branch lacks (`None` without an upstream).
    pub behind: Option<usize>,
    /// `HEAD` is on the base branch, or its changes are (rebased, cherry-picked or squashed).
    pub merged: bool,
    /// How `HEAD` reached the base branch (`None` while it has not).
    pub merge: MergeKind,
    /// Whether a remote still has the branch.
    pub remote: RemoteBranch,
    /// Unix seconds of the newest commit.
    pub last_commit: Option<u64>,
    /// The branch has no commit of its own since it was created, so "merged" proves nothing.
    pub no_commits: bool,
    /// Git-ignored files only this worktree holds ([`ignored_losses`]).
    pub ignored: Vec<String>,
    /// The ignored files could not be listed, so the worktree may hold some.
    pub ignored_unknown: bool,
}

/// How a branch's work got into the base branch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MergeKind {
    /// Not merged.
    #[default]
    None,
    /// `HEAD` is reachable from the base (merge commit or fast-forward).
    Ancestor,
    /// Every commit of the branch has an equal patch on the base (`git cherry`): a rebase merge.
    Cherry,
    /// The branch's whole diff matches one commit of the base (`git patch-id`): a squash merge.
    Squash,
}

/// Whether a remote still has a worktree's branch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RemoteBranch {
    /// No remote, or a detached `HEAD`: nothing to compare.
    #[default]
    Unknown,
    Present,
    /// The repository has remotes and none of them has the branch (deleted after the merge).
    Missing,
}

/// Where a new worktree comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreateSpec {
    /// Directory suffix: the worktree lives at `<repo>-<name>`.
    pub name: String,
    pub branch: String,
    /// Branch or ref the new branch starts from.
    pub base: String,
    /// Fetch the base ref from the repository's remote before branching.
    pub fetch: bool,
    /// Repository paths for a sparse checkout; empty checks out everything.
    pub sparse: Vec<String>,
    /// Extra include globs copied into the worktree (from the repository settings).
    pub include_globs: Vec<String>,
    /// Where the worktree goes (Settings > General > Workspace folder); beside the repository by default.
    pub placement: crate::placement::Placement,
    /// Home directory `~` in the placement expands to.
    pub home: Option<PathBuf>,
}

impl CreateSpec {
    /// Where this spec's worktree goes for the repository at `root`.
    #[must_use]
    pub fn destination(&self, root: &Path) -> Option<PathBuf> {
        self.placement
            .destination(root, &self.name, self.home.as_deref())
    }
}

/// What a new worktree gets beyond the checkout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupSummary {
    /// Entries listed in `.worktreeinclude` (files and directories copied into the worktree).
    pub include_entries: usize,
    /// Hooks of the repository's `on_worktree_created` event (run only when its hook file is trusted).
    pub hook_commands: usize,
    /// Include globs from the repository settings.
    pub include_globs: usize,
    /// Sparse-checkout presets the repository settings offer.
    pub sparse_presets: usize,
    /// The repository settings carry a setup script.
    pub setup_script: bool,
}

/// Stdout of a git call that must exit 0; otherwise git's reason from stderr.
fn git_ok(path: &Path, args: &[&str]) -> Result<String, WorkspaceError> {
    let (code, out, err) = git(path, args)?;
    if code == Some(0) {
        return Ok(out);
    }
    Err(WorkspaceError::Message(failure_reason(&err).to_owned()))
}

/// The line of git's stderr that says why it failed. Progress notes such as
/// `Preparing worktree` come first, so the first line alone would hide the cause.
fn failure_reason(stderr: &str) -> &str {
    let lines = || {
        stderr
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
    };
    lines()
        .find(|line| line.starts_with("fatal:") || line.starts_with("error:"))
        .or_else(|| lines().next())
        .unwrap_or("git failed")
}

/// Parse `git worktree list --porcelain`.
#[must_use]
pub(crate) fn parse_porcelain(text: &str) -> Vec<WorktreeEntry> {
    let mut out = Vec::new();
    let mut current: Option<WorktreeEntry> = None;
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            if let Some(done) = current.take() {
                out.push(done);
            }
            current = Some(WorktreeEntry {
                path: PathBuf::from(path),
                ..WorktreeEntry::default()
            });
            continue;
        }
        let Some(entry) = current.as_mut() else {
            continue;
        };
        if let Some(head) = line.strip_prefix("HEAD ") {
            entry.head = head.trim().to_owned();
        } else if let Some(branch) = line.strip_prefix("branch ") {
            let branch = branch.trim();
            entry.branch = Some(
                branch
                    .strip_prefix("refs/heads/")
                    .unwrap_or(branch)
                    .to_owned(),
            );
        } else if line == "detached" {
            entry.detached = true;
        } else if line == "bare" {
            entry.bare = true;
        } else if line == "locked" || line.starts_with("locked ") {
            entry.locked = true;
        } else if line == "prunable" || line.starts_with("prunable ") {
            entry.prunable = true;
        }
    }
    if let Some(done) = current {
        out.push(done);
    }
    out.truncate(MAX_ENTRIES);
    out
}

/// Top level of the repository containing `path`, resolved to its canonical form.
///
/// # Errors
///
/// Returns the reason when `path` is not inside a git work tree.
pub fn repo_root(path: &Path) -> Result<PathBuf, WorkspaceError> {
    let text = git_ok(path, lumen_core::git::REV_PARSE_TOPLEVEL)?;
    let root = PathBuf::from(text.trim());
    Ok(lumen_common::paths::canonicalize(&root).unwrap_or(root))
}

/// The main checkout of the repository `path` belongs to (the first worktree git lists), so every
/// linked worktree of one repository groups under the same root.
///
/// # Errors
///
/// Returns the reason when `path` is not inside a git repository.
pub fn main_checkout(path: &Path) -> Result<PathBuf, WorkspaceError> {
    let entries = list(path)?;
    let first = entries
        .into_iter()
        .next()
        .map(|entry| entry.path)
        .ok_or_else(|| "no worktrees listed".to_owned())?;
    Ok(lumen_common::paths::canonicalize(&first).unwrap_or(first))
}

/// Every worktree of the repository containing `path`, main checkout first.
///
/// # Errors
///
/// Returns the reason when `path` is not inside a git repository.
pub fn list(path: &Path) -> Result<Vec<WorktreeEntry>, WorkspaceError> {
    git_ok(path, lumen_core::git::WORKTREE_LIST_PORCELAIN).map(|text| parse_porcelain(&text))
}

/// The branch new worktrees start from by default: the remote's default branch, else a local
/// `main` or `master`, else `HEAD`.
#[must_use]
pub fn default_base(root: &Path) -> String {
    if let Ok(text) = git_ok(
        root,
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ],
    ) {
        let name = text.trim();
        if !name.is_empty() {
            return name.to_owned();
        }
    }
    for candidate in ["main", "master"] {
        let reference = format!("refs/heads/{candidate}");
        if git_ok(root, &["rev-parse", "--verify", "--quiet", &reference]).is_ok() {
            return candidate.to_owned();
        }
    }
    "HEAD".to_owned()
}

/// Whether the repository at `root` has a remote to fetch from.
#[must_use]
pub fn has_remote(root: &Path) -> bool {
    git_ok(root, &["remote"]).is_ok_and(|text| !text.trim().is_empty())
}

/// Local branches behind their remote-tracking branch, as of the last fetch, with how many
/// commits each is missing.
#[must_use]
pub fn behind_counts(root: &Path) -> BTreeMap<String, usize> {
    let Ok(text) = git_ok(
        root,
        &[
            "for-each-ref",
            "--format=%(refname:short)%09%(upstream:track,nobracket)",
            "refs/heads",
        ],
    ) else {
        return BTreeMap::new();
    };
    text.lines()
        .filter_map(|line| {
            let (name, track) = line.split_once('\t')?;
            // `ahead 1, behind 2`, `behind 2`, `gone` or nothing.
            let behind = track
                .split(", ")
                .find_map(|part| part.strip_prefix("behind "))?;
            Some((name.to_owned(), behind.trim().parse().ok()?))
        })
        .collect()
}

/// Local and remote branch names (remote `HEAD` aliases dropped), local ones first.
#[must_use]
pub fn branches(root: &Path) -> Vec<String> {
    let mut local = Vec::new();
    let mut remote = Vec::new();
    for (prefix, bucket) in [("refs/heads", &mut local), ("refs/remotes", &mut remote)] {
        let Ok(text) = git_ok(
            root,
            &[
                "for-each-ref",
                "--format=%(refname:short)",
                "--sort=-committerdate",
                prefix,
            ],
        ) else {
            continue;
        };
        bucket.extend(
            text.lines()
                .map(str::trim)
                .filter(|name| !name.is_empty() && !name.ends_with("/HEAD") && *name != "origin")
                .map(str::to_owned),
        );
    }
    local.extend(remote);
    local.truncate(MAX_ENTRIES);
    local
}

/// Read dirtiness, ahead/behind, merge state and age of the worktree at `path` against `base`.
#[must_use]
pub fn evidence(path: &Path, base: &str) -> Evidence {
    let mut found = Evidence::default();
    if let Ok(text) = git_ok(path, &["status", "--porcelain=v2", "--branch"]) {
        for line in text.lines() {
            if let Some(ab) = line.strip_prefix("# branch.ab ") {
                let mut parts = ab.split_whitespace();
                found.ahead = parts
                    .next()
                    .and_then(|part| part.trim_start_matches('+').parse().ok());
                found.behind = parts
                    .next()
                    .and_then(|part| part.trim_start_matches('-').parse().ok());
            } else if !line.starts_with('#') && !line.is_empty() {
                found.dirty += 1;
            }
        }
    }
    match ignored_losses(path) {
        Ok(found_files) => found.ignored = found_files,
        Err(_) => found.ignored_unknown = true,
    }
    let ancestor = git(path, &["merge-base", "--is-ancestor", "HEAD", base])
        .is_ok_and(|(code, _, _)| code == Some(0));
    found.merge = if ancestor {
        MergeKind::Ancestor
    } else {
        equivalent_merge(path, base)
    };
    found.merged = found.merge != MergeKind::None;
    found.no_commits = found.merged && never_committed(path);
    if found.no_commits {
        found.merged = false;
        found.merge = MergeKind::None;
    }
    found.remote = remote_branch(path);
    found.last_commit = git_ok(path, &["log", "-1", "--format=%ct"])
        .ok()
        .and_then(|text| text.trim().parse().ok());
    found
}

/// Whether the checked-out branch's history holds nothing but its creation.
fn never_committed(path: &Path) -> bool {
    let Ok(branch) = git_ok(path, &["symbolic-ref", "--quiet", "--short", "HEAD"]) else {
        return false;
    };
    let Ok(log) = git_ok(
        path,
        &["reflog", "show", "--format=%gs", branch.trim(), "--"],
    ) else {
        return false;
    };
    !log.trim().is_empty() && log.lines().all(|line| line.starts_with("branch:"))
}

/// Stdout of `git -C path args` fed `input` on stdin; `None` when git fails.
fn git_with_input(path: &Path, args: &[&str], input: &str) -> Option<String> {
    use std::io::Write;
    let mut child = proc::git_in(path, args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let bytes = input.as_bytes().to_vec();
    // A writer thread keeps a large patch from filling the pipe while git is still reading.
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&bytes);
    });
    let output = child.wait_with_output().ok()?;
    let _ = writer.join();
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Commits of the base read when looking for a squash commit.
const SQUASH_SEARCH_COMMITS: &str = "200";

/// Merge proof for a branch that is not an ancestor of `base`: `git cherry` finds a rebase merge
/// (every commit has an equal patch upstream), a patch-id of the whole branch diff finds a squash
/// merge (one base commit carries the same patch).
fn equivalent_merge(path: &Path, base: &str) -> MergeKind {
    if let Ok(text) = git_ok(path, &["cherry", base, "HEAD"]) {
        let marks: Vec<&str> = text
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        if !marks.is_empty() && marks.iter().all(|mark| *mark == "-") {
            return MergeKind::Cherry;
        }
    }
    let Ok(fork) = git_ok(path, &["merge-base", base, "HEAD"]) else {
        return MergeKind::None;
    };
    let fork = fork.trim();
    let Ok(diff) = git_ok(path, &["diff", "--no-ext-diff", fork, "HEAD"]) else {
        return MergeKind::None;
    };
    if diff.trim().is_empty() {
        return MergeKind::None;
    }
    let Some(branch_id) = git_with_input(path, &["patch-id", "--stable"], &diff)
        .and_then(|text| text.split_whitespace().next().map(str::to_owned))
    else {
        return MergeKind::None;
    };
    let range = format!("{fork}..{base}");
    let Ok(log) = git_ok(
        path,
        &[
            "log",
            "--no-merges",
            "--no-ext-diff",
            "-p",
            "-n",
            SQUASH_SEARCH_COMMITS,
            &range,
        ],
    ) else {
        return MergeKind::None;
    };
    let Some(ids) = git_with_input(path, &["patch-id", "--stable"], &log) else {
        return MergeKind::None;
    };
    if ids
        .lines()
        .any(|line| line.split_whitespace().next() == Some(branch_id.as_str()))
    {
        MergeKind::Squash
    } else {
        MergeKind::None
    }
}

/// `Missing` when the repository has remotes and none of them has the checked-out branch.
fn remote_branch(path: &Path) -> RemoteBranch {
    let Ok(branch) = git_ok(path, &["symbolic-ref", "--quiet", "--short", "HEAD"]) else {
        return RemoteBranch::Unknown;
    };
    let branch = branch.trim();
    let Ok(remotes) = git_ok(path, &["remote"]) else {
        return RemoteBranch::Unknown;
    };
    let remotes: Vec<&str> = remotes
        .lines()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .collect();
    if remotes.is_empty() || branch.is_empty() {
        return RemoteBranch::Unknown;
    }
    let Ok(refs) = git_ok(
        path,
        &["for-each-ref", "--format=%(refname:short)", "refs/remotes"],
    ) else {
        return RemoteBranch::Unknown;
    };
    let present = refs.lines().map(str::trim).any(|name| {
        remotes.iter().any(|remote| {
            name.strip_prefix(*remote)
                .and_then(|rest| rest.strip_prefix('/'))
                == Some(branch)
        })
    });
    if present {
        RemoteBranch::Present
    } else {
        RemoteBranch::Missing
    }
}

/// `.worktreeinclude` entries and trusted-hook count a new worktree of `root` would get.
#[must_use]
pub fn setup_summary(root: &Path, hook_commands: usize) -> SetupSummary {
    let include_entries = fs::read_to_string(root.join(lumen_core::paths::WORKTREE_INCLUDE_FILE))
        .map_or(0, |text| {
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
                .count()
        });
    let settings = crate::repo_config::load(root);
    SetupSummary {
        include_entries,
        hook_commands,
        include_globs: settings.include_globs.len(),
        sparse_presets: settings.sparse_presets.len(),
        setup_script: !settings.setup_script.trim().is_empty(),
    }
}

/// Why `spec` cannot be created, as a short sentence; `None` when it can.
#[must_use]
pub fn validate_spec(root: &Path, spec: &CreateSpec) -> Option<String> {
    if spec.name.is_empty() {
        return Some("Name is required".to_owned());
    }
    if !spec
        .name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        || spec.name.starts_with('.')
    {
        return Some("Name may only contain letters, digits, - _ and .".to_owned());
    }
    if let Err(reason) = crate::worktree::validate_branch_name(&spec.branch) {
        return Some(reason.to_owned());
    }
    if !spec.base.trim().is_empty() && !valid_base_ref(spec.base.trim()) {
        return Some("Base branch is not a valid git ref".to_owned());
    }
    if spec.sparse.len() > crate::repo_config::MAX_PRESET_PATHS {
        return Some("Too many sparse-checkout paths".to_owned());
    }
    for path in &spec.sparse {
        if let Err(reason) = crate::repo_config::validates_sparse_path(path) {
            return Some(format!("Sparse checkout: {reason}"));
        }
    }
    match spec.destination(root) {
        Some(dest) if dest.exists() => Some(format!("{} already exists", dest.display())),
        Some(_) => None,
        None if spec.placement.is_sibling() => {
            Some("Cannot place a worktree next to this repository".to_owned())
        }
        None => Some("Cannot place a worktree in the workspace folder".to_owned()),
    }
}

fn valid_base_ref(base: &str) -> bool {
    if base.is_empty() || base.len() > 200 {
        return false;
    }
    if base.starts_with('-') {
        return false;
    }
    if base.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return false;
    }
    if base.chars().any(|ch| "~^:?*[\\".contains(ch)) {
        return false;
    }
    !base.contains("..") && !base.contains("@{") && !base.contains("//")
}

/// Fetch `base` from the repository's remote and return the ref to branch from (`<remote>/<branch>`
/// when a remote-tracking branch exists, else `FETCH_HEAD`).
///
/// # Errors
///
/// Returns a message when there is no remote, the ref is invalid, or `git fetch` fails.
fn fetch_base_with(root: &Path, base: &str, run: GitOk) -> Result<String, WorkspaceError> {
    let base = base.trim();
    if base.is_empty() || base == "HEAD" {
        return Err("fetching the base needs a branch or ref name".into());
    }
    if !valid_base_ref(base) {
        return Err("Base branch is not a valid git ref".into());
    }
    let remotes_text = git_ok(root, &["remote"])?;
    let remotes: Vec<&str> = remotes_text
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    if remotes.is_empty() {
        return Err("No remote is configured to fetch from".into());
    }
    let default_remote = if remotes.contains(&"origin") {
        "origin"
    } else {
        remotes[0]
    };
    let (remote, branch) = match base.split_once('/') {
        Some((first, rest)) if remotes.contains(&first) && !rest.is_empty() => (first, rest),
        _ => (default_remote, base),
    };
    run(root, &["fetch", "--no-tags", "--quiet", remote, branch])
        .map_err(|reason| format!("fetching {remote} {branch} failed: {reason}"))?;
    let tracking = format!("refs/remotes/{remote}/{branch}");
    if git_ok(root, &["rev-parse", "--verify", "--quiet", &tracking]).is_ok() {
        Ok(format!("{remote}/{branch}"))
    } else {
        Ok("FETCH_HEAD".to_owned())
    }
}

/// Whether every entry of `status` is a file that was read without its filter: then it may not
/// be changed at all.
fn only_unfiltered(dir: &Path, status: &str) -> bool {
    status.split_terminator('\0').all(|entry| {
        let on_disk = entry.strip_prefix(" M ");
        on_disk.is_some_and(|path| proc::is_read_unfiltered(dir, path))
    })
}

/// Fetch `base` and fast-forward the local branch of the same name. A branch with local-only
/// commits, or checked out with uncommitted changes, is left alone.
///
/// # Errors
///
/// Returns git's reason when the fetch or the fast-forward fails.
pub fn update_local_base(root: &Path, base: &str) -> Result<(), WorkspaceError> {
    let base = if base.trim().is_empty() {
        default_base(root)
    } else {
        base.trim().to_owned()
    };
    let fetched = fetch_base(root, &base)?;
    // `origin/main` updates `main`; a plain `main` is already the local name.
    let local = match fetched.split_once('/') {
        Some((remote, branch)) if base.starts_with(&format!("{remote}/")) => branch.to_owned(),
        _ => base,
    };
    let reference = format!("refs/heads/{local}");
    let Ok(old) = git_ok(root, &["rev-parse", "--verify", "--quiet", &reference]) else {
        return Ok(());
    };
    let old = old.trim();
    if git_ok(root, &["merge-base", "--is-ancestor", old, &fetched]).is_err() {
        return Ok(());
    }
    let checkout = list(root)?
        .into_iter()
        .find(|entry| entry.branch.as_deref() == Some(local.as_str()));
    match checkout {
        Some(entry) => {
            let status = git_ok(&entry.path, &["status", "--porcelain", "-z"])?;
            let forward = ["merge", "--ff-only", "--quiet", &fetched];
            if status.is_empty() {
                git_ok(&entry.path, &forward)?;
            } else if only_unfiltered(&entry.path, &status) {
                // Git refuses this when it would have to write one of the files.
                let _ = git_ok(&entry.path, &forward);
            }
        }
        None => {
            let new = git_ok(root, &["rev-parse", "--verify", &fetched])?;
            git_ok(root, &["update-ref", &reference, new.trim(), old])?;
        }
    }
    Ok(())
}

/// Apply a cone-mode sparse checkout to the worktree at `dest`.
fn apply_sparse(dest: &Path, sparse: &[String], run: GitOk) -> Result<(), WorkspaceError> {
    if sparse.is_empty() {
        return Ok(());
    }
    for path in sparse {
        crate::repo_config::validates_sparse_path(path)
            .map_err(|reason| format!("Sparse checkout: {reason}"))?;
    }
    run(dest, &["sparse-checkout", "init", "--cone"])
        .map_err(|reason| format!("git sparse-checkout init failed: {reason}"))?;
    let mut args = vec!["sparse-checkout", "set"];
    args.extend(sparse.iter().map(String::as_str));
    run(dest, &args).map_err(|reason| format!("git sparse-checkout set failed: {reason}"))?;
    Ok(())
}

/// Create the worktree for `spec` next to `root` and copy the `.worktreeinclude` files into it.
/// A branch that already exists is checked out instead of created. With `spec.fetch`, the base
/// ref is fetched from the remote first; with `spec.sparse`, only the listed paths are checked out;
/// files matched by `spec.include_globs` are copied beside the `.worktreeinclude` entries.
///
/// # Errors
///
/// Returns the validation message or git's own reason.
pub fn create(root: &Path, spec: &CreateSpec) -> Result<PathBuf, WorkspaceError> {
    // A worktree the user asks for is theirs: the repository's hooks set it up.
    create_with(root, spec, git_ok)
}

/// [`create`] for a worktree the engine makes for a run: no Git hook runs.
pub fn create_for_run(root: &Path, spec: &CreateSpec) -> Result<PathBuf, WorkspaceError> {
    create_with(root, spec, quiet_git_ok)
}

/// How a call that changes worktrees runs Git: with or without hooks.
type GitOk = fn(&Path, &[&str]) -> Result<String, WorkspaceError>;

fn create_with(root: &Path, spec: &CreateSpec, run: GitOk) -> Result<PathBuf, WorkspaceError> {
    // git cannot create a directory from a verbatim `\\?\` path.
    let root = lumen_common::paths::simplified(root);
    if let Some(problem) = validate_spec(root, spec) {
        return Err(WorkspaceError::Message(problem));
    }
    let dest = spec
        .destination(root)
        .ok_or_else(|| "Cannot place a worktree next to this repository".to_owned())?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Cannot create {}: {err}", parent.display()))?;
    }
    let dest_text = dest.to_string_lossy().into_owned();
    let base_ref = if spec.fetch {
        let wanted = if spec.base.trim().is_empty() {
            default_base(root)
        } else {
            spec.base.trim().to_owned()
        };
        fetch_base_with(root, &wanted, run)?
    } else {
        spec.base.trim().to_owned()
    };
    let reference = format!("refs/heads/{}", spec.branch);
    let query = |name: &str| git(root, &["rev-parse", "--verify", "--quiet", name]);
    let exists = run::commit_of(query(&reference))?.is_some();
    // What `add -b` gives the new branch.
    let start = match base_ref.as_str() {
        "" => "HEAD",
        base => base,
    };
    let creates = if exists {
        None
    } else {
        run::commit_of(query(&format!("{start}^{{commit}}")))?
    };
    let args: Vec<&str> = if exists {
        vec!["worktree", "add", &dest_text, &spec.branch]
    } else if base_ref.is_empty() {
        vec!["worktree", "add", "-b", &spec.branch, &dest_text]
    } else {
        vec!["worktree", "add", "-b", &spec.branch, &dest_text, &base_ref]
    };
    run::all_or_nothing(root, &dest, &spec.branch, creates.as_deref(), run, || {
        run(root, &args).map_err(|reason| format!("git worktree add failed: {reason}"))?;
        apply_sparse(&dest, &spec.sparse, run)
    })?;
    if spec.placement.is_relative(spec.home.as_deref()) {
        exclude_folder(root, spec.placement.dir.trim());
    }
    crate::worktree::prepare(root, &dest, &spec.include_globs);
    Ok(lumen_common::paths::canonicalize(&dest).unwrap_or(dest))
}

/// Remove the worktree at `path`; a branch that is fully merged goes with it.
///
/// # Errors
///
/// Returns git's reason (a dirty worktree is refused unless `force`).
pub fn remove(
    root: &Path,
    path: &Path,
    branch: Option<&str>,
    force: bool,
) -> Result<(), WorkspaceError> {
    remove_with_branch(root, path, branch, force, true)
}

/// Remove the worktree at `path`, and delete its merged branch when `delete_branch` is true.
pub fn remove_with_branch(
    root: &Path,
    path: &Path,
    branch: Option<&str>,
    force: bool,
    delete_branch: bool,
) -> Result<(), WorkspaceError> {
    remove_in(git_ok, root, path, branch, force, delete_branch)
}

/// Remove a run's own clean worktree, keeping its branch: no Git hook runs.
pub fn remove_for_run(root: &Path, path: &Path) -> Result<(), WorkspaceError> {
    remove_in(quiet_git_ok, root, path, None, false, false)
}

fn remove_in(
    run: GitOk,
    root: &Path,
    path: &Path,
    branch: Option<&str>,
    force: bool,
    delete_branch: bool,
) -> Result<(), WorkspaceError> {
    if !path.exists() {
        // The directory is already gone: forget the registration instead.
        return Ok(run(root, &["worktree", "prune"])
            .map(|_| ())
            .map_err(|reason| format!("git worktree prune failed: {reason}"))?);
    }
    let path_text = path.to_string_lossy().into_owned();
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(&path_text);
    held::wait_until_free(path);
    if let Err(reason) = run(root, &args)
        && !held::removed_when_free(path)
    {
        return Err(format!("git worktree remove failed: {reason}").into());
    }
    if delete_branch && let Some(branch) = branch {
        // `-d` refuses an unmerged branch, which is exactly the safety wanted here.
        let _ = run(root, &["branch", "-d", branch]);
    }
    Ok(())
}

/// The branch `HEAD` of `path` points at, with the blame of line `line` (1-based) of `file`:
/// `author`, unix seconds and subject.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blame {
    pub author: String,
    pub time: u64,
    pub summary: String,
    /// Short commit id; empty for an uncommitted line.
    pub commit: String,
}

/// Who last changed line `line` (1-based) of `file`; `None` for an untracked file or a failure.
#[must_use]
pub fn blame_line(root: &Path, file: &Path, line: usize) -> Option<Blame> {
    let range = format!("{line},{line}");
    let file_text = file.to_string_lossy().into_owned();
    let (code, out, _) = git(
        root,
        &["blame", "--porcelain", "-L", &range, "--", &file_text],
    )
    .ok()?;
    if code != Some(0) {
        return None;
    }
    parse_blame(&out)
}

/// Bytes of `file` (workspace-relative) at `HEAD`; `None` for an untracked file or a failure.
#[must_use]
pub fn head_file_bytes(root: &Path, file: &str) -> Option<Vec<u8>> {
    let mut command = proc::git_in(root, &["show", &format!("HEAD:{file}")]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = proc::spawn_group(&mut command).ok()?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: GIT_TIMEOUT,
            max_bytes: 16 * 1024 * 1024,
            grace: GIT_GRACE,
            timeout_grace: GIT_GRACE,
        },
    );
    match captured.outcome {
        WaitOutcome::Exited(status) if status.success() => Some(captured.stdout),
        _ => None,
    }
}

/// Parse `git blame --porcelain` for one line.
#[must_use]
pub(crate) fn parse_blame(text: &str) -> Option<Blame> {
    let first = text.lines().next()?;
    let sha = first.split_whitespace().next()?;
    let mut blame = Blame {
        author: String::new(),
        time: 0,
        summary: String::new(),
        commit: sha.chars().take(7).collect(),
    };
    for line in text.lines().skip(1) {
        if let Some(author) = line.strip_prefix("author ") {
            author.clone_into(&mut blame.author);
        } else if let Some(time) = line.strip_prefix("author-time ") {
            blame.time = time.trim().parse().unwrap_or(0);
        } else if let Some(summary) = line.strip_prefix("summary ") {
            summary.clone_into(&mut blame.summary);
        }
    }
    if sha.chars().all(|c| c == '0') {
        blame.commit.clear();
        "Not committed yet".clone_into(&mut blame.summary);
        "You".clone_into(&mut blame.author);
    }
    Some(blame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_git_call_reports_the_cause_not_the_progress_note() {
        let stderr = "Preparing worktree (new branch 'x')\nfatal: could not create directory\n";
        assert_eq!(failure_reason(stderr), "fatal: could not create directory");
        assert_eq!(failure_reason("\n  usage: git\n"), "usage: git");
        assert_eq!(failure_reason(""), "git failed");
    }

    #[test]
    fn porcelain_lists_branches_detached_and_flags() {
        let text = "worktree /w/repo\nHEAD aaa\nbranch refs/heads/main\n\nworktree /w/repo-feat\nHEAD bbb\nbranch refs/heads/wt/feat\nlocked reason\n\nworktree /w/old\nHEAD ccc\ndetached\nprunable gitdir file points to non-existent location\n";
        let entries = parse_porcelain(text);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].branch.as_deref(), Some("main"));
        assert_eq!(entries[1].branch.as_deref(), Some("wt/feat"));
        assert!(entries[1].locked);
        assert!(entries[2].detached && entries[2].prunable);
        assert_eq!(entries[2].branch, None);
    }

    fn run_git(dir: &Path, args: &[&str]) {
        let identity = ["-c", "user.name=Ada", "-c", "user.email=ada@test.local"];
        lumen_common::testutil::git(dir, &[&identity[..], args].concat());
    }

    fn git_out(dir: &Path, args: &[&str]) -> String {
        lumen_common::testutil::git(dir, args)
    }

    fn init_repo(root: &Path) {
        assert!(fs::create_dir_all(root).is_ok());
        run_git(root, &["init", "-q", "-b", "main"]);
        assert!(fs::create_dir_all(root.join("docs")).is_ok());
        assert!(fs::create_dir_all(root.join("src")).is_ok());
        assert!(fs::write(root.join("docs/guide.md"), "guide\n").is_ok());
        assert!(fs::write(root.join("src/lib.rs"), "pub fn x() {}\n").is_ok());
        run_git(root, &["add", "."]);
        run_git(root, &["commit", "-q", "-m", "first commit"]);
    }

    fn commit_file(dir: &Path, name: &str, body: &str, message: &str) {
        assert!(fs::write(dir.join(name), body).is_ok());
        run_git(dir, &["add", "."]);
        run_git(dir, &["commit", "-q", "-m", message]);
    }

    #[test]
    fn update_local_base_fast_forwards_only_a_clean_branch() {
        let dir = lumen_common::testutil::TestDir::new("scan-update-base");
        let origin = dir.join("origin");
        init_repo(&origin);
        let root = dir.join("clone");
        run_git(
            &dir.join("."),
            &[
                "clone",
                "-q",
                &origin.to_string_lossy(),
                &root.to_string_lossy(),
            ],
        );
        commit_file(&origin, "a.txt", "a\n", "add a");
        assert!(update_local_base(&root, "main").is_ok());
        assert!(root.join("a.txt").exists());

        commit_file(&origin, "b.txt", "b\n", "add b");
        assert!(fs::write(root.join("a.txt"), "edited\n").is_ok());
        assert!(update_local_base(&root, "main").is_ok());
        assert!(!root.join("b.txt").exists());
        // The fetch moved `origin/main`; the dirty checkout stayed one commit back.
        assert_eq!(behind_counts(&root).get("main"), Some(&1));
        assert_eq!(behind_counts(&origin).get("main"), None);
        assert!(has_remote(&root));
        assert!(!has_remote(&origin));

        // A file the repository has a filter for, where only what that takes out was added, is
        // no change that holds the update back, and what was added stays.
        run_git(&root, &["checkout", "-q", "--", "a.txt"]);
        run_git(&root, &["config", "filter.strip.clean", "sed '/LOCAL/d'"]);
        let attributes = root.join(".git/info/attributes");
        assert!(fs::write(attributes, "a.txt filter=strip\n").is_ok());
        assert!(fs::write(root.join("a.txt"), "a\nLOCAL\n").is_ok());
        assert!(update_local_base(&root, "main").is_ok());
        assert!(root.join("b.txt").exists());
        let kept = fs::read_to_string(root.join("a.txt")).unwrap_or_default();
        assert!(kept.contains("LOCAL"));
        commit_file(&origin, "a.txt", "a\nmore\n", "change a");
        assert!(update_local_base(&root, "main").is_ok());
        let kept = fs::read_to_string(root.join("a.txt")).unwrap_or_default();
        assert!(kept.contains("LOCAL"), "git would have to write it");
    }

    #[test]
    fn evidence_detects_an_ancestor_merge() {
        let dir = lumen_common::testutil::TestDir::new("scan-merge-ancestor");
        let root = dir.join("repo");
        init_repo(&root);
        run_git(&root, &["checkout", "-q", "-b", "feat"]);
        commit_file(&root, "a.txt", "a\n", "add a");
        run_git(&root, &["checkout", "-q", "main"]);
        run_git(
            &root,
            &["merge", "-q", "--no-ff", "-m", "merge feat", "feat"],
        );
        run_git(&root, &["checkout", "-q", "feat"]);
        let found = evidence(&root, "main");
        assert!(found.merged);
        assert_eq!(found.merge, MergeKind::Ancestor);
    }

    #[test]
    fn evidence_does_not_call_a_branch_without_commits_merged() {
        let dir = lumen_common::testutil::TestDir::new("scan-no-commits");
        let root = dir.join("repo");
        init_repo(&root);
        run_git(&root, &["checkout", "-q", "-b", "fresh"]);
        let found = evidence(&root, "main");
        assert!(found.no_commits);
        assert!(!found.merged);
    }

    #[test]
    fn evidence_leaves_unmerged_work_unmerged() {
        let dir = lumen_common::testutil::TestDir::new("scan-merge-none");
        let root = dir.join("repo");
        init_repo(&root);
        run_git(&root, &["checkout", "-q", "-b", "feat"]);
        commit_file(&root, "a.txt", "a\n", "add a");
        run_git(&root, &["checkout", "-q", "main"]);
        commit_file(&root, "other.txt", "other\n", "unrelated");
        run_git(&root, &["checkout", "-q", "feat"]);
        let found = evidence(&root, "main");
        assert!(!found.merged);
        assert_eq!(found.merge, MergeKind::None);
        assert_eq!(found.remote, RemoteBranch::Unknown, "no remote to compare");
    }

    #[test]
    fn create_applies_sparse_checkout_and_copies_include_globs() {
        let dir = lumen_common::testutil::TestDir::new("scan-sparse");
        let root = dir.join("repo");
        init_repo(&root);
        assert!(fs::write(root.join(".env.local"), "SECRET=1\n").is_ok());
        assert!(fs::create_dir_all(root.join("config")).is_ok());
        assert!(fs::write(root.join("config/local.toml"), "a = 1\n").is_ok());
        let spec = CreateSpec {
            name: "sparse".to_owned(),
            branch: "wt/sparse".to_owned(),
            base: "main".to_owned(),
            sparse: vec!["docs".to_owned()],
            include_globs: vec!["*.local".to_owned(), "config/*.toml".to_owned()],
            ..CreateSpec::default()
        };
        let dest = create(&root, &spec).expect("worktree created");
        assert!(
            dest.join("docs/guide.md").exists(),
            "selected path checked out"
        );
        assert!(
            !dest.join("src/lib.rs").exists(),
            "path outside the sparse selection stays out"
        );
        assert_eq!(
            fs::read_to_string(dest.join(".env.local")).ok().as_deref(),
            Some("SECRET=1\n")
        );
        assert_eq!(
            fs::read_to_string(dest.join("config/local.toml"))
                .ok()
                .as_deref(),
            Some("a = 1\n")
        );
        assert_eq!(
            git_out(&dest, &["branch", "--show-current"]).trim(),
            "wt/sparse"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
