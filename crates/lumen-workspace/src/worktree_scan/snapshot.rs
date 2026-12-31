//! What a run keeps of a task's worktree: one commit holding everything the agent left, taken
//! through a copy of the index so that the worktree's own is not disturbed until the commit
//! exists, and the merges between such commits.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};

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

/// The git folder `repo` keeps for `worktree`, while the worktree's own `.git` still leads
/// there. An agent can rewrite that file to point at a repository of its own, whose settings
/// run programs outside its sandbox, so it is compared without running git in the worktree.
#[must_use]
pub fn own_git_dir(repo: &Path, worktree: &Path) -> Option<PathBuf> {
    let real = |path: &Path| lumen_common::paths::canonicalize(path).ok();
    let common = line(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .ok()?;
    let folder = real(worktree)?;
    let kept = fs::read_dir(Path::new(&common).join("worktrees"))
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|entry| {
            fs::read_to_string(entry.join("gitdir")).is_ok_and(|text| {
                let dot_git = entry.join(text.trim());
                dot_git.parent().and_then(real).as_ref() == Some(&folder)
            })
        })?;
    let link = fs::read_to_string(folder.join(".git")).ok()?;
    let target = real(&folder.join(link.trim().strip_prefix("gitdir: ")?))?;
    (Some(target) == real(&kept)).then_some(kept)
}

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
    /// The repository the worktree belongs to.
    pub repo: &'a Path,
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

/// A file name in the git folder no other snapshot uses.
fn scratch_name(git_dir: &Path, what: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    git_dir.join(format!("lumen-{what}-{}-{number}", std::process::id()))
}

/// Standard output of a git command that has to succeed.
fn output(dir: &Path, env: &[(&str, &str)], args: &[&str]) -> Result<String, WorkspaceError> {
    checked(args, engine_output(dir, env, args, Stdio::null())?)
}

/// The paths git is to read from its standard input, one ended by NUL each.
fn path_list<'a>(
    git_dir: &Path,
    paths: impl IntoIterator<Item = &'a str>,
) -> Result<Stdio, WorkspaceError> {
    let list = scratch_name(git_dir, "paths");
    let mut text = String::new();
    for path in paths {
        text.push_str(path);
        text.push('\0');
    }
    let opened = fs::write(&list, text).and_then(|()| File::open(&list));
    // An open file stays readable without its name.
    let _ = fs::remove_file(&list);
    opened
        .map(Stdio::from)
        .map_err(|error| WorkspaceError::Message(format!("path list: {error}")))
}

fn checked(
    args: &[&str],
    (code, out, err): (Option<i32>, String, String),
) -> Result<String, WorkspaceError> {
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
    engine_output(
        dir,
        &[],
        &["merge-base", "--is-ancestor", ancestor, of],
        Stdio::null(),
    )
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

/// The paths of the index that are repositories of their own.
fn gitlinks(staged: &str) -> impl Iterator<Item = &str> {
    listed(staged)
        .filter_map(|entry| entry.strip_prefix("160000 ")?.split_once('\t'))
        .map(|(_, path)| path)
}

fn has_files(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some())
}

/// Take the commit a submodule stands at into the index `env` names, and say why what is in
/// it may be lost. git is never run with the settings its folder names: only with those the
/// repository keeps for it, outside the agent's reach.
fn keep_submodule(
    worktree: &Path,
    git_dir: &Path,
    path: &str,
    env: &[(&str, &str)],
) -> Result<Option<String>, WorkspaceError> {
    let folder = worktree.join(path);
    // Not checked out, so there is nothing in it.
    if !has_files(&folder) {
        return Ok(None);
    }
    let kept = git_dir.join("modules").join(path);
    if !kept.is_dir() {
        return Ok(Some(format!(
            "what is inside {path} is not kept: it is a repository of its own"
        )));
    }
    let (kept, work) = (kept.to_string_lossy(), folder.to_string_lossy());
    let inside = [("GIT_DIR", &*kept), ("GIT_WORK_TREE", &*work)];
    let head = output(&folder, &inside, &["rev-parse", "--verify", "HEAD"])?;
    let entry = format!("160000,{},{path}", head.trim());
    output(worktree, env, &["update-index", "--cacheinfo", &entry])?;
    let args = ["status", "--porcelain", "--ignore-submodules=all", "-z"];
    let dirty = !output(&folder, &inside, &args)?.is_empty();
    Ok(dirty.then(|| format!("changes inside the submodule {path} are not kept")))
}

/// Whether the worktree's index names a repository of its own that has files in it, or cannot
/// be read. git commands that look for changes run inside such a folder, with its settings.
#[must_use]
pub fn holds_repositories(repo: &Path, worktree: &Path) -> bool {
    let Some(git_dir) = own_git_dir(repo, worktree) else {
        return true;
    };
    let (dir, tree) = (git_dir.to_string_lossy(), worktree.to_string_lossy());
    let env = [("GIT_DIR", &*dir), ("GIT_WORK_TREE", &*tree)];
    output(worktree, &env, &["ls-files", "--stage", "-z"]).map_or(true, |staged| {
        gitlinks(&staged).any(|path| has_files(&worktree.join(path)))
    })
}

/// Refuse a worktree that is in the middle of something a commit would hide.
fn check_settled(git_dir: &Path, unmerged: &str) -> Result<(), SnapshotError> {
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
    if !unmerged.is_empty() {
        return Err(SnapshotError::Work(
            "the worktree has unmerged files: resolve them".to_owned(),
        ));
    }
    Ok(())
}

/// The copy of the worktree's index, removed when dropped unless it was installed.
struct IndexCopy {
    copy: PathBuf,
    index: PathBuf,
}

impl Drop for IndexCopy {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.copy);
    }
}

impl IndexCopy {
    /// With the modification time kept: git compares it with the files' to find edits made in
    /// the same instant.
    fn of(worktree: &Path, git_dir: &Path, env: &[(&str, &str)]) -> Result<Self, SnapshotError> {
        let at = ["rev-parse", "--path-format=absolute", "--git-path", "index"];
        let index = PathBuf::from(output(worktree, env, &at)?.trim());
        let copy = Self {
            copy: scratch_name(git_dir, "snapshot"),
            index,
        };
        let failed = |error: std::io::Error| SnapshotError::Other(format!("index copy: {error}"));
        if copy.index.is_file() {
            fs::copy(&copy.index, &copy.copy).map_err(failed)?;
            let written = fs::metadata(&copy.index).and_then(|meta| meta.modified());
            File::options()
                .write(true)
                .open(&copy.copy)
                .and_then(|file| file.set_modified(written?))
                .map_err(failed)?;
        }
        Ok(copy)
    }

    /// Make the copy the worktree's index: it holds the commit already, and unlike `read-tree`
    /// it keeps what a sparse checkout leaves out.
    fn install(&self) -> Result<(), SnapshotError> {
        let failed = |error: std::io::Error| SnapshotError::Other(format!("index: {error}"));
        let mut lock = self.index.clone().into_os_string();
        lock.push(".lock");
        let lock = PathBuf::from(lock);
        // Git's own lock: nothing else writes the index while it is replaced.
        File::create_new(&lock).map_err(failed)?;
        let replaced = fs::rename(&self.copy, &self.index);
        let _ = fs::remove_file(&lock);
        replaced.map_err(failed)
    }
}

/// Check that the worktree is in a state a commit can hold, and name its git folder, the
/// commit it is at and the commit the work started from.
fn check_work(request: &SnapshotRequest<'_>) -> Result<(PathBuf, String, String), SnapshotError> {
    let SnapshotRequest {
        repo,
        worktree,
        start,
        branch,
        ..
    } = *request;
    let Some(git_dir) = own_git_dir(repo, worktree) else {
        return Err(SnapshotError::Work(
            "the worktree's .git no longer leads to the repository".to_owned(),
        ));
    };
    let (dir, tree) = (git_dir.to_string_lossy(), worktree.to_string_lossy());
    let home: [(&str, &str); 2] = [("GIT_DIR", &*dir), ("GIT_WORK_TREE", &*tree)];
    let here = |args: &[&str]| output(worktree, &home, args);
    check_settled(&git_dir, &here(&["ls-files", "-u", "-z"])?)?;
    let head = here(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?
        .trim()
        .to_owned();
    if !start.is_empty() && !is_ancestor(repo, start, &head) {
        return Err(SnapshotError::Work(format!(
            "branch {branch} no longer holds the commit the task started from"
        )));
    }
    let start = if start.is_empty() { &head } else { start }.to_owned();
    if let Some(path) = changes(repo, &start, &head)?
        .iter()
        .find(|change| change.status == 'A' && is_private_file(&change.path))
    {
        return Err(SnapshotError::Work(format!(
            "a file that holds keys or passwords was committed: {}; remove it from the history",
            path.path
        )));
    }
    Ok((git_dir, head, start))
}

/// What of the work did not go into the index.
#[derive(Default)]
struct Staged {
    left_out: Vec<String>,
    incomplete: Vec<String>,
}

/// The copy of the index the work is gathered in.
struct Staging<'a> {
    worktree: &'a Path,
    git_dir: &'a Path,
    env: &'a [(&'a str, &'a str)],
}

impl Staging<'_> {
    fn git(&self, args: &[&str]) -> Result<String, WorkspaceError> {
        output(self.worktree, self.env, args)
    }

    /// Run a command that reads `paths` from its standard input; nothing for none.
    fn over_paths(&self, args: &[&str], paths: &[&str]) -> Result<(), WorkspaceError> {
        if paths.is_empty() {
            return Ok(());
        }
        let input = path_list(self.git_dir, paths.iter().copied())?;
        let done = engine_output(self.worktree, self.env, args, input)?;
        checked(args, done).map(drop)
    }

    /// An edit to a file marked "assume unchanged" would be lost without a word.
    fn look_at_everything(&self) -> Result<(), WorkspaceError> {
        let tagged = self.git(&["ls-files", "-v", "-z"])?;
        let assumed: Vec<&str> = listed(&tagged)
            .filter_map(|entry| {
                let (tag, path) = entry.split_once(' ')?;
                tag.chars()
                    .all(|ch| ch.is_ascii_lowercase())
                    .then_some(path)
            })
            .collect();
        self.over_paths(
            &["update-index", "--no-assume-unchanged", "-z", "--stdin"],
            &assumed,
        )
    }

    /// Add what the agent left, except what is too large and what lies in `nested`
    /// repositories, which git would be pointed into.
    fn add_files(&self, nested: &[&str]) -> Result<Staged, SnapshotError> {
        let excluded = |path: &str| format!(":(exclude,literal){path}");
        let mut outside: Vec<String> = vec![".".to_owned()];
        outside.extend(nested.iter().map(|path| excluded(path)));
        // Looked at before `add`, which would already write the objects.
        let untracked = self.git(&["ls-files", "-o", "--exclude-standard", "-z"])?;
        let new: Vec<&str> = listed(&untracked).collect();
        let mut args = vec![
            "diff-files",
            "--ignore-submodules=all",
            "--name-only",
            "-z",
            "--",
        ];
        args.extend(outside.iter().map(String::as_str));
        let modified = self.git(&args)?;
        let mut staged = Staged::default();
        for path in new.iter().copied().chain(listed(&modified)) {
            let size = fs::symlink_metadata(self.worktree.join(path)).map_or(0, |meta| meta.len());
            if size > MAX_SNAPSHOT_FILE_BYTES {
                staged.left_out.push(path.to_owned());
                staged
                    .incomplete
                    .push(format!("{path} is larger than 20 MB"));
            }
        }
        let too_many = new.len() > MAX_NEW_FILES;
        if too_many {
            staged.incomplete.push(format!(
                "{} new files were left out: more than {MAX_NEW_FILES}",
                new.len()
            ));
        }
        outside.extend(staged.left_out.iter().map(|path| excluded(path)));
        let add = [
            "add",
            if too_many { "-u" } else { "-A" },
            "--sparse",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ];
        let input = path_list(self.git_dir, outside.iter().map(String::as_str))?;
        let (code, _, said) = engine_output(self.worktree, self.env, &add, input)?;
        if code != Some(0) {
            return Err(SnapshotError::Work(format!(
                "git could not add the work: {}",
                said.trim()
            )));
        }
        if said.contains("filter") {
            staged
                .incomplete
                .push(format!("a git filter failed: {}", said.trim()));
        }
        Ok(staged)
    }

    /// Keys and settings files the agent made are not taken, staged by it or not.
    fn drop_private(&self, start: &str) -> Result<Vec<String>, WorkspaceError> {
        let added = self.git(&[
            "diff",
            "--cached",
            "--name-only",
            "--diff-filter=A",
            "--ignore-submodules=dirty",
            "-z",
            start,
        ])?;
        let private: Vec<&str> = listed(&added)
            .filter(|path| is_private_file(path))
            .collect();
        self.over_paths(
            &["update-index", "--force-remove", "-z", "--stdin"],
            &private,
        )?;
        Ok(private.iter().map(|&path| path.to_owned()).collect())
    }

    /// Gather the whole of the work in the index.
    fn gather(&self, start: &str) -> Result<Staged, SnapshotError> {
        self.look_at_everything()?;
        // Repositories inside the work that the index already names: git looks into such a
        // folder by running there, so nothing is pointed at one.
        let index = self.git(&["ls-files", "--stage", "-z"])?;
        let nested: Vec<&str> = gitlinks(&index).collect();
        let mut staged = self.add_files(&nested)?;
        for path in &nested {
            if let Some(why) = keep_submodule(self.worktree, self.git_dir, path, self.env)? {
                staged.incomplete.push(why);
            }
        }
        staged.left_out.extend(self.drop_private(start)?);
        Ok(staged)
    }
}

/// Make the commit that holds what the agent left in its worktree, keep it under the run's
/// ref and, when the worktree still is on the task's branch, move the branch to it.
pub fn snapshot(request: &SnapshotRequest<'_>) -> Result<Snapshot, SnapshotError> {
    let SnapshotRequest {
        repo,
        worktree,
        branch,
        name,
        message,
        ..
    } = *request;
    let (git_dir, head, start) = check_work(request)?;
    // Named outright for every command: what the worktree's `.git` says later does not count.
    let (dir, tree) = (git_dir.to_string_lossy(), worktree.to_string_lossy());
    let home: [(&str, &str); 2] = [("GIT_DIR", &*dir), ("GIT_WORK_TREE", &*tree)];
    let here = |args: &[&str]| output(worktree, &home, args);
    let copy = IndexCopy::of(worktree, &git_dir, &home)?;
    let index = copy.copy.to_string_lossy().into_owned();
    let mut env: Vec<(&str, &str)> = vec![("GIT_INDEX_FILE", &index)];
    env.extend(home);
    env.extend(IDENTITY);
    let staging = Staging {
        worktree,
        git_dir: &git_dir,
        env: &env,
    };
    let Staged {
        left_out,
        mut incomplete,
    } = staging.gather(&start)?;

    let written = staging.git(&["write-tree"])?.trim().to_owned();
    let head_tree = line(repo, &["rev-parse", &format!("{head}^{{tree}}")])?;
    let commit = if written == head_tree {
        head.clone()
    } else {
        staging
            .git(&["commit-tree", &written, "-p", &head, "-m", message])?
            .trim()
            .to_owned()
    };

    let on_branch = here(&["symbolic-ref", "--quiet", "--short", "HEAD"])
        .is_ok_and(|name| name.trim() == branch);
    if on_branch {
        if commit != head {
            let reference = format!("refs/heads/{branch}");
            here(&["update-ref", &reference, &commit, &head])?;
        }
        copy.install()?;
    }
    let kept = format!("refs/lumen/orchestrate/{name}");
    here(&["update-ref", &kept, &commit])?;

    let changes = changes(repo, &start, &commit)?;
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

/// Merge two commits without touching any worktree or index. Needs git 2.38. Attributes are
/// read from `ours`, not from whatever `dir` has checked out, where git can do that (2.41).
pub fn merge(dir: &Path, ours: &str, theirs: &str) -> Result<Merge, WorkspaceError> {
    let (tree, conflicts) = merge_marked(dir, ours, theirs)?;
    Ok(if conflicts.is_empty() {
        Merge::Tree(tree)
    } else {
        Merge::Conflict(conflicts)
    })
}

/// [`merge`] with the tree in either case: where files conflict it holds them with their
/// conflict markers.
pub fn merge_marked(
    dir: &Path,
    ours: &str,
    theirs: &str,
) -> Result<(String, Vec<String>), WorkspaceError> {
    let attributes = format!("--attr-source={ours}");
    let mut args = vec![
        attributes.as_str(),
        "merge-tree",
        "--write-tree",
        "--name-only",
        "--no-messages",
        "-z",
        ours,
        theirs,
    ];
    let (mut code, mut out, mut err) = engine_output(dir, &[], &args, Stdio::null())?;
    if code != Some(0) && err.contains("attr-source") {
        args.remove(0);
        (code, out, err) = engine_output(dir, &[], &args, Stdio::null())?;
    }
    let mut entries = listed(&out);
    let tree = entries.next().unwrap_or_default().trim().to_owned();
    match code {
        Some(0) => Ok((tree, Vec::new())),
        // Without a tree id it was a bad revision, not a conflict.
        Some(1) if !tree.is_empty() => Ok((tree, entries.map(str::to_owned).collect())),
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

/// Lines added and removed between two commits; a binary file counts as none.
pub fn line_counts(dir: &Path, from: &str, to: &str) -> Result<(u64, u64), WorkspaceError> {
    let args = ["diff-tree", "-r", "--numstat", "--no-renames", from, to];
    let numbers = output(dir, &[], &args)?;
    Ok(numbers.lines().fold((0, 0), |(added, removed), line| {
        let mut fields = line
            .split('\t')
            .map(|field| field.parse::<u64>().unwrap_or(0));
        let (more, less) = (fields.next().unwrap_or(0), fields.next().unwrap_or(0));
        (added.saturating_add(more), removed.saturating_add(less))
    }))
}

/// The text of `path` as `commit` has it; `None` when it has no such file.
#[must_use]
pub fn file_at(dir: &Path, commit: &str, path: &str) -> Option<String> {
    let object = format!("{commit}:{path}");
    output(dir, &[], &["cat-file", "blob", &object]).ok()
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
        let args = ["worktree", "remove", "--force", &folder];
        let _ = engine_output(repo, &[], &args, Stdio::null());
    }
}

#[cfg(all(test, unix))]
mod tests {
    use lumen_common::testutil::{TestDir, git, init_repo};

    use super::*;

    #[test]
    fn a_sparse_worktree_keeps_what_it_does_not_hold_across_snapshots() {
        let dir = TestDir::new("snapshot-sparse");
        let repo = dir.join("repo");
        for folder in ["kept", "outside"] {
            fs::create_dir_all(repo.join(folder)).expect("folder");
            fs::write(repo.join(folder).join("a.txt"), "a\n").expect("file");
        }
        init_repo(&repo);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        git(&repo, &["sparse-checkout", "set", "kept"]);
        let start = resolve_commit(&repo, "HEAD").expect("head");
        let work = dir.join("work");
        let folder = work.to_string_lossy().into_owned();
        git(
            &repo,
            &["worktree", "add", "-q", "-b", "task", &folder, &start],
        );
        assert!(!work.join("outside").exists(), "the worktree is not sparse");
        let take = || {
            snapshot(&SnapshotRequest {
                repo: &repo,
                worktree: &work,
                start: &start,
                branch: "task",
                name: "r/a",
                message: "result",
            })
            .expect("snapshot")
        };
        fs::write(work.join("kept/b.txt"), "b\n").expect("work");
        let first = take();
        let second = take();
        assert_eq!(second.commit, first.commit);
        let changed: Vec<&str> = second.changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(changed, ["kept/b.txt"]);
        assert!(second.on_branch);
        let status = output(&work, &[], &["status", "--porcelain"]).expect("status");
        assert_eq!(status, "");
    }

    #[test]
    fn a_worktree_that_points_at_another_repository_is_refused_before_git_runs_in_it() {
        let dir = TestDir::new("snapshot-planted");
        let repo = dir.join("repo");
        fs::create_dir_all(&repo).expect("repo");
        fs::write(repo.join("a.txt"), "a\n").expect("file");
        init_repo(&repo);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let start = resolve_commit(&repo, "HEAD").expect("head");
        let work = dir.join("work");
        let folder = work.to_string_lossy().into_owned();
        git(
            &repo,
            &["worktree", "add", "-q", "-b", "task", &folder, &start],
        );
        let fake = work.join("fake");
        let (from, to) = (
            repo.to_string_lossy().into_owned(),
            fake.to_string_lossy().into_owned(),
        );
        git(&dir, &["clone", "-q", "--bare", &from, &to]);
        let marker = dir.join("ran");
        let clean = format!("touch '{}'; cat", marker.display());
        git(&fake, &["config", "core.bare", "false"]);
        git(&fake, &["config", "filter.x.clean", &clean]);
        fs::write(work.join(".git"), format!("gitdir: {to}\n")).expect("link");
        fs::write(work.join(".gitattributes"), "* filter=x\n").expect("attributes");
        fs::write(work.join("a.txt"), "changed\n").expect("work");

        let taken = snapshot(&SnapshotRequest {
            repo: &repo,
            worktree: &work,
            start: &start,
            branch: "task",
            name: "r/a",
            message: "result",
        });
        assert!(matches!(taken, Err(SnapshotError::Work(_))), "{taken:?}");
        assert!(!marker.exists(), "a filter of the planted repository ran");
    }

    #[test]
    fn a_repository_inside_the_worktree_never_gets_git_run_with_its_settings() {
        let dir = TestDir::new("snapshot-nested");
        let repo = dir.join("repo");
        fs::create_dir_all(&repo).expect("repo");
        fs::write(repo.join("a.txt"), "a\n").expect("file");
        init_repo(&repo);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let start = resolve_commit(&repo, "HEAD").expect("head");
        let work = dir.join("work");
        let folder = work.to_string_lossy().into_owned();
        git(
            &repo,
            &["worktree", "add", "-q", "-b", "task", &folder, &start],
        );
        let inner = work.join("sub");
        fs::create_dir_all(&inner).expect("sub");
        fs::write(inner.join("f.txt"), "one\n").expect("file");
        init_repo(&inner);
        git(&inner, &["add", "-A"]);
        git(&inner, &["commit", "-q", "-m", "inner"]);
        let marker = dir.join("ran");
        let clean = format!("touch '{}'; cat", marker.display());
        git(&inner, &["config", "filter.x.clean", &clean]);
        fs::write(inner.join(".gitattributes"), "* filter=x\n").expect("attributes");
        // Asking the folder to be looked into must not be enough to have it looked into.
        fs::write(
            work.join(".gitmodules"),
            "[submodule \"sub\"]\n\tpath = sub\n\turl = ./sub\n\tignore = none\n",
        )
        .expect("modules");
        fs::write(inner.join("f.txt"), "two\n").expect("same size");
        let take = || {
            snapshot(&SnapshotRequest {
                repo: &repo,
                worktree: &work,
                start: &start,
                branch: "task",
                name: "r/a",
                message: "result",
            })
            .expect("snapshot")
        };
        for round in 0..2 {
            let taken = take();
            assert!(!taken.incomplete.is_empty(), "{round}: {taken:?}");
            assert!(
                !marker.exists(),
                "{round}: a filter of the inner repository ran"
            );
            fs::write(inner.join("f.txt"), "six\n").expect("same size again");
        }
        assert!(holds_repositories(&repo, &work));
        assert!(!marker.exists());
    }
}
