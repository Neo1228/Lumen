//! Reading and changing a repository's linked worktrees: the list the sidebar shows, the evidence
//! the cleanup dialog weighs (clean, merged, ahead/behind) and the create/remove calls behind the
//! "new workspace" dialog. Every call is one bounded `git -C <path>` child, safe to run on a worker.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::error::WorkspaceError;
use lumen_core::proc::{self, CaptureLimits, WaitOutcome};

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
    /// `HEAD` is reachable from the base branch.
    pub merged: bool,
    /// Unix seconds of the newest commit.
    pub last_commit: Option<u64>,
}

/// Where a new worktree comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateSpec {
    /// Directory suffix: the worktree lives at `<repo>-<name>`.
    pub name: String,
    pub branch: String,
    /// Branch or ref the new branch starts from.
    pub base: String,
}

/// What a new worktree gets beyond the checkout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupSummary {
    /// Entries listed in `.worktreeinclude` (files and directories copied into the worktree).
    pub include_entries: usize,
    /// Hooks of the repository's `on_worktree_created` event (run only when its hook file is trusted).
    pub hook_commands: usize,
}

fn git(path: &Path, args: &[&str]) -> Result<(Option<i32>, String, String), WorkspaceError> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(path)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child =
        proc::spawn_group(&mut command).map_err(|error| format!("could not run git: {error}"))?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: GIT_TIMEOUT,
            max_bytes: MAX_GIT_BYTES,
            grace: GIT_GRACE,
            timeout_grace: GIT_GRACE,
        },
    );
    match captured.outcome {
        WaitOutcome::Exited(status) => Ok((
            status.code(),
            String::from_utf8_lossy(&captured.stdout).into_owned(),
            String::from_utf8_lossy(&captured.stderr).into_owned(),
        )),
        WaitOutcome::TimedOut => {
            Err(format!("git timed out after {}s", GIT_TIMEOUT.as_secs()).into())
        }
        WaitOutcome::Failed(error) => Err(format!("could not wait for git: {error}").into()),
    }
}

/// Stdout of a git call that must exit 0; otherwise the first line git printed on stderr.
fn git_ok(path: &Path, args: &[&str]) -> Result<String, WorkspaceError> {
    let (code, out, err) = git(path, args)?;
    if code == Some(0) {
        return Ok(out);
    }
    let reason = err
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("git failed");
    Err(WorkspaceError::Message(reason.to_owned()))
}

/// Parse `git worktree list --porcelain`.
#[must_use]
pub fn parse_porcelain(text: &str) -> Vec<WorktreeEntry> {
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
    Ok(fs::canonicalize(&root).unwrap_or(root))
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
    Ok(fs::canonicalize(&first).unwrap_or(first))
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
    found.merged = git(path, &["merge-base", "--is-ancestor", "HEAD", base])
        .is_ok_and(|(code, _, _)| code == Some(0));
    found.last_commit = git_ok(path, &["log", "-1", "--format=%ct"])
        .ok()
        .and_then(|text| text.trim().parse().ok());
    found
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
    SetupSummary {
        include_entries,
        hook_commands,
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
    match crate::worktree::sibling_destination(root, &spec.name) {
        Some(dest) if dest.exists() => Some(format!("{} already exists", dest.display())),
        Some(_) => None,
        None => Some("Cannot place a worktree next to this repository".to_owned()),
    }
}

/// Create the worktree for `spec` next to `root` and copy the `.worktreeinclude` files into it.
/// A branch that already exists is checked out instead of created.
///
/// # Errors
///
/// Returns the validation message or git's own reason.
pub fn create(root: &Path, spec: &CreateSpec) -> Result<PathBuf, WorkspaceError> {
    if let Some(problem) = validate_spec(root, spec) {
        return Err(WorkspaceError::Message(problem));
    }
    let dest = crate::worktree::sibling_destination(root, &spec.name)
        .ok_or_else(|| "Cannot place a worktree next to this repository".to_owned())?;
    let dest_text = dest.to_string_lossy().into_owned();
    let reference = format!("refs/heads/{}", spec.branch);
    let exists = git_ok(root, &["rev-parse", "--verify", "--quiet", &reference]).is_ok();
    let args: Vec<&str> = if exists {
        vec!["worktree", "add", &dest_text, &spec.branch]
    } else if spec.base.is_empty() {
        vec!["worktree", "add", "-b", &spec.branch, &dest_text]
    } else {
        vec![
            "worktree",
            "add",
            "-b",
            &spec.branch,
            &dest_text,
            &spec.base,
        ]
    };
    git_ok(root, &args).map_err(|reason| format!("git worktree add failed: {reason}"))?;
    crate::worktree::copy_includes(root, &dest);
    Ok(fs::canonicalize(&dest).unwrap_or(dest))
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
    if !path.exists() {
        // The directory is already gone: forget the registration instead.
        return Ok(git_ok(root, &["worktree", "prune"])
            .map(|_| ())
            .map_err(|reason| format!("git worktree prune failed: {reason}"))?);
    }
    let path_text = path.to_string_lossy().into_owned();
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(&path_text);
    git_ok(root, &args).map_err(|reason| format!("git worktree remove failed: {reason}"))?;
    if let Some(branch) = branch {
        // `-d` refuses an unmerged branch, which is exactly the safety wanted here.
        let _ = git(root, &["branch", "-d", branch]);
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

/// Parse `git blame --porcelain` for one line.
#[must_use]
pub fn parse_blame(text: &str) -> Option<Blame> {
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

    #[test]
    fn blame_porcelain_reads_author_time_and_summary() {
        let text = "0123456789abcdef0123456789abcdef01234567 3 3 1\nauthor Ada Lovelace\nauthor-mail <a@x>\nauthor-time 1700000000\nsummary Fix the thing\nfilename src/lib.rs\n\tlet x = 1;\n";
        let blame = parse_blame(text);
        assert_eq!(
            blame,
            Some(Blame {
                author: "Ada Lovelace".to_owned(),
                time: 1_700_000_000,
                summary: "Fix the thing".to_owned(),
                commit: "0123456".to_owned(),
            })
        );
        let zero = format!(
            "{} 1 1 1\nauthor Not Committed Yet\nsummary Version of x\n",
            "0".repeat(40)
        );
        assert_eq!(
            parse_blame(&zero).map(|b| (b.author, b.summary, b.commit)),
            Some((
                "You".to_owned(),
                "Not committed yet".to_owned(),
                String::new()
            ))
        );
    }

    #[test]
    fn spec_validation_names_the_problem() {
        let root = Path::new("/definitely/not/here/repo");
        let spec = |name: &str, branch: &str| CreateSpec {
            name: name.to_owned(),
            branch: branch.to_owned(),
            base: String::new(),
        };
        assert_eq!(
            validate_spec(root, &spec("", "b")).as_deref(),
            Some("Name is required")
        );
        assert!(validate_spec(root, &spec("a b", "b")).is_some());
        assert!(validate_spec(root, &spec("ok", "-bad")).is_some());
        assert_eq!(validate_spec(root, &spec("ok", "wt/ok")), None);
    }
}
