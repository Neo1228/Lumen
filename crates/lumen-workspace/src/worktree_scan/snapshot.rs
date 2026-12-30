//! What a run keeps of a task's worktree: one commit holding everything the agent left, taken
//! through a copy of the index so that the worktree's own is not disturbed until the commit
//! exists, and the merges between such commits.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use super::run::engine_output;
use crate::error::WorkspaceError;

/// A new file, or a changed one, over this size is not taken without the person.
pub const MAX_SNAPSHOT_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// More new files than this are not taken without the person.
pub const MAX_NEW_FILES: usize = 5_000;

const IDENTITY: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "Lumen"),
    ("GIT_AUTHOR_EMAIL", "orchestrate@lumen.invalid"),
    ("GIT_COMMITTER_NAME", "Lumen"),
    ("GIT_COMMITTER_EMAIL", "orchestrate@lumen.invalid"),
];

/// Why there is no snapshot.
#[derive(Debug, PartialEq, Eq)]
pub enum SnapshotError {
    /// The agent left the worktree in a state that cannot be kept: its work failed.
    Work(String),
    /// Git or the disk failed.
    Other(String),
}

impl From<WorkspaceError> for SnapshotError {
    fn from(error: WorkspaceError) -> Self {
        Self::Other(error.to_string())
    }
}

/// How one path differs between the start and the result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedPath {
    /// `A`, `M`, `D` or `T`.
    pub status: char,
    pub path: String,
    /// The path is a submodule or a nested repository.
    pub gitlink: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub commit: String,
    pub changes: Vec<ChangedPath>,
    /// New files that were not taken: keys and settings files, and files over the size limit.
    pub left_out: Vec<String>,
    /// Why the commit may not be all of the work.
    pub incomplete: Vec<String>,
    /// The task's branch points at the commit and the worktree is clean against it.
    pub on_branch: bool,
}

/// What to take a snapshot of.
#[derive(Clone, Copy, Debug)]
pub struct SnapshotRequest<'a> {
    pub worktree: &'a Path,
    /// The commit the agent started from.
    pub start: &'a str,
    /// The task's own branch.
    pub branch: &'a str,
    /// Kept under `refs/lumen/orchestrate/`.
    pub name: &'a str,
    pub message: &'a str,
}

/// A name that holds keys or passwords by convention. Narrow on purpose: tracked files are
/// always taken.
fn is_private_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    matches!(
        name.as_str(),
        ".env" | ".env.local" | "id_rsa" | "id_dsa" | "id_ecdsa" | "id_ed25519" | ".netrc"
    ) || [".pem", ".p12", ".pfx", ".key", ".keystore", ".jks"]
        .iter()
        .any(|extension| name.ends_with(extension))
}

/// Standard output of a git command that has to succeed.
fn output(dir: &Path, env: &[(&str, &str)], args: &[&str]) -> Result<String, WorkspaceError> {
    let (code, out, err) = engine_output(dir, env, args)?;
    if code == Some(0) {
        return Ok(out);
    }
    Err(WorkspaceError::Message(format!(
        "git {} failed: {}",
        args.first().copied().unwrap_or_default(),
        err.trim()
    )))
}

fn line(dir: &Path, args: &[&str]) -> Result<String, WorkspaceError> {
    Ok(output(dir, &[], args)?.trim().to_owned())
}

/// The commit `revision` names in the repository of `dir`.
pub fn resolve_commit(dir: &Path, revision: &str) -> Result<String, WorkspaceError> {
    let wanted = format!("{revision}^{{commit}}");
    line(dir, &["rev-parse", "--verify", "--quiet", &wanted])
}

/// Whether `ancestor` is part of the history of `of`.
#[must_use]
pub fn is_ancestor(dir: &Path, ancestor: &str, of: &str) -> bool {
    engine_output(dir, &[], &["merge-base", "--is-ancestor", ancestor, of])
        .is_ok_and(|(code, _, _)| code == Some(0))
}

/// The branch checked out in `dir`.
#[must_use]
pub fn current_branch(dir: &Path) -> Option<String> {
    line(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .ok()
        .filter(|name| !name.is_empty())
}

fn listed(out: &str) -> impl Iterator<Item = &str> {
    out.split('\0').filter(|entry| !entry.is_empty())
}

/// The paths that differ between two commits, renames as a removal and an addition.
pub fn changes(dir: &Path, from: &str, to: &str) -> Result<Vec<ChangedPath>, WorkspaceError> {
    let raw = output(
        dir,
        &[],
        &["diff-tree", "-r", "-z", "--no-renames", from, to],
    )?;
    let mut entries = listed(&raw);
    let mut changed = Vec::new();
    while let Some(head) = entries.next() {
        let Some(path) = entries.next() else {
            break;
        };
        // `:<old mode> <new mode> <old id> <new id> <status>`
        let mut fields = head.trim_start_matches(':').split(' ');
        let old = fields.next().unwrap_or_default();
        let new = fields.next().unwrap_or_default();
        let status = fields.nth(2).and_then(|text| text.chars().next());
        changed.push(ChangedPath {
            status: status.unwrap_or('M'),
            path: path.to_owned(),
            gitlink: old == "160000" || new == "160000",
        });
    }
    Ok(changed)
}

/// Refuse a worktree that is in the middle of something a commit would hide.
fn check_settled(worktree: &Path) -> Result<PathBuf, SnapshotError> {
    let git_dir = PathBuf::from(line(worktree, &["rev-parse", "--absolute-git-dir"])?);
    for (mark, what) in [
        ("MERGE_HEAD", "a merge"),
        ("CHERRY_PICK_HEAD", "a cherry-pick"),
        ("REVERT_HEAD", "a revert"),
        ("rebase-merge", "a rebase"),
        ("rebase-apply", "a rebase"),
    ] {
        if git_dir.join(mark).exists() {
            return Err(SnapshotError::Work(format!(
                "{what} is in progress in the worktree: finish or abort it"
            )));
        }
    }
    if !output(worktree, &[], &["ls-files", "-u", "-z"])?.is_empty() {
        return Err(SnapshotError::Work(
            "the worktree has unmerged files: resolve them".to_owned(),
        ));
    }
    Ok(git_dir)
}

/// The copy of the worktree's index, removed when dropped.
struct IndexCopy(PathBuf);

impl Drop for IndexCopy {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl IndexCopy {
    /// With the modification time kept: git compares it with the files' to find edits made in
    /// the same instant.
    fn of(worktree: &Path, git_dir: &Path) -> Result<Self, SnapshotError> {
        let index = PathBuf::from(line(
            worktree,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        )?);
        let copy = Self(git_dir.join(format!("lumen-snapshot-{}", std::process::id())));
        let failed = |error: std::io::Error| SnapshotError::Other(format!("index copy: {error}"));
        if index.is_file() {
            fs::copy(&index, &copy.0).map_err(failed)?;
            let written = fs::metadata(&index).and_then(|meta| meta.modified());
            File::options()
                .write(true)
                .open(&copy.0)
                .and_then(|file| file.set_modified(written?))
                .map_err(failed)?;
        }
        Ok(copy)
    }
}

/// Make the commit that holds what the agent left in its worktree, keep it under the run's
/// ref and, when the worktree still is on the task's branch, move the branch to it.
pub fn snapshot(request: &SnapshotRequest<'_>) -> Result<Snapshot, SnapshotError> {
    let SnapshotRequest {
        worktree,
        start,
        branch,
        name,
        message,
    } = *request;
    let git_dir = check_settled(worktree)?;
    let head = resolve_commit(worktree, "HEAD")?;
    if !start.is_empty() && !is_ancestor(worktree, start, &head) {
        return Err(SnapshotError::Work(format!(
            "branch {branch} no longer holds the commit the task started from"
        )));
    }
    let start = if start.is_empty() { &head } else { start };
    if let Some(path) = changes(worktree, start, &head)?
        .iter()
        .find(|change| change.status == 'A' && is_private_file(&change.path))
    {
        return Err(SnapshotError::Work(format!(
            "a file that holds keys or passwords was committed: {}; remove it from the history",
            path.path
        )));
    }

    let copy = IndexCopy::of(worktree, &git_dir)?;
    let index = copy.0.to_string_lossy().into_owned();
    let mut env: Vec<(&str, &str)> = vec![("GIT_INDEX_FILE", &index)];
    env.extend(IDENTITY);
    let git = |args: &[&str]| output(worktree, &env, args);

    // An edit to a file marked "assume unchanged" would be lost without a word.
    let tagged = git(&["ls-files", "-v", "-z"])?;
    for path in listed(&tagged).filter_map(|entry| {
        let (tag, path) = entry.split_once(' ')?;
        tag.chars()
            .all(|ch| ch.is_ascii_lowercase())
            .then_some(path)
    }) {
        git(&["update-index", "--no-assume-unchanged", "--", path])?;
    }

    // Looked at before `add`, which would already write the objects.
    let untracked = git(&["ls-files", "-o", "--exclude-standard", "-z"])?;
    let new: Vec<&str> = listed(&untracked).collect();
    let modified = git(&["diff-files", "--name-only", "-z"])?;
    let mut incomplete = Vec::new();
    let mut left_out: Vec<String> = Vec::new();
    for path in new.iter().copied().chain(listed(&modified)) {
        let size = fs::symlink_metadata(worktree.join(path)).map_or(0, |meta| meta.len());
        if size > MAX_SNAPSHOT_FILE_BYTES {
            left_out.push(path.to_owned());
            incomplete.push(format!("{path} is larger than 20 MB"));
        }
    }
    if new.len() > MAX_NEW_FILES {
        incomplete.push(format!(
            "{} new files were left out: more than {MAX_NEW_FILES}",
            new.len()
        ));
    }

    let excluded: Vec<String> = left_out
        .iter()
        .map(|path| format!(":(exclude,literal){path}"))
        .collect();
    let mut add = vec![
        "add",
        if new.len() > MAX_NEW_FILES {
            "-u"
        } else {
            "-A"
        },
    ];
    add.extend(["--sparse", "--", "."]);
    add.extend(excluded.iter().map(String::as_str));
    let (code, _, said) = engine_output(worktree, &env, &add)?;
    if code != Some(0) {
        return Err(SnapshotError::Work(format!(
            "git could not add the work: {}",
            said.trim()
        )));
    }
    if said.contains("filter") {
        incomplete.push(format!("a git filter failed: {}", said.trim()));
    }

    // Keys and settings files the agent made are not taken, staged by it or not.
    let added = git(&[
        "diff",
        "--cached",
        "--name-only",
        "--diff-filter=A",
        "-z",
        start,
    ])?;
    for path in listed(&added).filter(|path| is_private_file(path)) {
        git(&["update-index", "--force-remove", "--", path])?;
        left_out.push(path.to_owned());
    }

    let tree = git(&["write-tree"])?.trim().to_owned();
    let head_tree = line(worktree, &["rev-parse", &format!("{head}^{{tree}}")])?;
    let commit = if tree == head_tree {
        head.clone()
    } else {
        git(&["commit-tree", &tree, "-p", &head, "-m", message])?
            .trim()
            .to_owned()
    };

    let on_branch = current_branch(worktree).as_deref() == Some(branch);
    if on_branch && commit != head {
        let reference = format!("refs/heads/{branch}");
        output(worktree, &[], &["update-ref", &reference, &commit, &head])?;
        output(worktree, &[], &["read-tree", &commit])?;
        // Best effort: without it the next status is only slower.
        let _ = engine_output(worktree, &[], &["update-index", "-q", "--refresh"]);
    }
    let kept = format!("refs/lumen/orchestrate/{name}");
    output(worktree, &[], &["update-ref", &kept, &commit])?;

    let status = output(worktree, &[], &["status", "--porcelain=v2", "-z"])?;
    for entry in listed(&status) {
        let mut fields = entry.split(' ');
        let (_, _, state) = (fields.next(), fields.next(), fields.next());
        if state.is_some_and(|state| state.starts_with('S') && state != "S...") {
            let path = entry.rsplit(' ').next().unwrap_or_default();
            incomplete.push(format!("changes inside the submodule {path} are not kept"));
        }
    }
    let changes = changes(worktree, start, &commit)?;
    for change in changes.iter().filter(|change| change.gitlink) {
        incomplete.push(format!(
            "{} is a submodule or a repository of its own",
            change.path
        ));
    }
    Ok(Snapshot {
        commit,
        changes,
        left_out,
        incomplete,
        on_branch,
    })
}

/// How two commits combine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Merge {
    /// The tree of the merged files.
    Tree(String),
    /// The files that conflict.
    Conflict(Vec<String>),
}

/// Merge two commits without touching any worktree or index. Needs git 2.38.
pub fn merge(dir: &Path, ours: &str, theirs: &str) -> Result<Merge, WorkspaceError> {
    let (code, out, err) = engine_output(
        dir,
        &[],
        &[
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            "-z",
            ours,
            theirs,
        ],
    )?;
    let mut entries = listed(&out);
    let tree = entries.next().unwrap_or_default().trim().to_owned();
    match code {
        Some(0) => Ok(Merge::Tree(tree)),
        // Without a tree id it was a bad revision, not a conflict.
        Some(1) if !tree.is_empty() => Ok(Merge::Conflict(entries.map(str::to_owned).collect())),
        _ => Err(WorkspaceError::Message(format!(
            "git merge-tree failed (git 2.38 or later is needed): {}",
            err.trim()
        ))),
    }
}

/// The commit that joins `theirs` into `ours` with the merged `tree`.
pub fn merge_commit(
    dir: &Path,
    tree: &str,
    ours: &str,
    theirs: &str,
    message: &str,
) -> Result<String, WorkspaceError> {
    Ok(output(
        dir,
        &IDENTITY,
        &["commit-tree", tree, "-p", ours, "-p", theirs, "-m", message],
    )?
    .trim()
    .to_owned())
}

/// A worktree of `commit` outside any branch, holding also `paths` as `from` has them. For
/// trying something against the old code.
pub fn scratch(
    repo: &Path,
    dest: &Path,
    commit: &str,
    from: &str,
    paths: &[String],
) -> Result<(), WorkspaceError> {
    remove_scratch(repo, dest);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| WorkspaceError::Message(format!("scratch folder: {error}")))?;
    }
    let folder = dest.to_string_lossy();
    output(repo, &[], &["worktree", "add", "--detach", &folder, commit])?;
    for path in paths {
        let literal = format!(":(literal){path}");
        output(dest, &[], &["checkout", from, "--", &literal])?;
    }
    Ok(())
}

/// Remove a [`scratch`] worktree and what was built in it.
pub fn remove_scratch(repo: &Path, dest: &Path) {
    if dest.is_dir() {
        let folder = dest.to_string_lossy();
        let _ = engine_output(repo, &[], &["worktree", "remove", "--force", &folder]);
    }
}
