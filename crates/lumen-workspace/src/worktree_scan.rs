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
    match crate::worktree::sibling_destination(root, &spec.name) {
        Some(dest) if dest.exists() => Some(format!("{} already exists", dest.display())),
        Some(_) => None,
        None => Some("Cannot place a worktree next to this repository".to_owned()),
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
pub fn fetch_base(root: &Path, base: &str) -> Result<String, WorkspaceError> {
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
    git_ok(root, &["fetch", "--no-tags", "--quiet", remote, branch])
        .map_err(|reason| format!("fetching {remote} {branch} failed: {reason}"))?;
    let tracking = format!("refs/remotes/{remote}/{branch}");
    if git_ok(root, &["rev-parse", "--verify", "--quiet", &tracking]).is_ok() {
        Ok(format!("{remote}/{branch}"))
    } else {
        Ok("FETCH_HEAD".to_owned())
    }
}

/// Apply a cone-mode sparse checkout to the worktree at `dest`.
fn apply_sparse(dest: &Path, sparse: &[String]) -> Result<(), WorkspaceError> {
    if sparse.is_empty() {
        return Ok(());
    }
    for path in sparse {
        crate::repo_config::validates_sparse_path(path)
            .map_err(|reason| format!("Sparse checkout: {reason}"))?;
    }
    git_ok(dest, &["sparse-checkout", "init", "--cone"])
        .map_err(|reason| format!("git sparse-checkout init failed: {reason}"))?;
    let mut args = vec!["sparse-checkout", "set"];
    args.extend(sparse.iter().map(String::as_str));
    git_ok(dest, &args).map_err(|reason| format!("git sparse-checkout set failed: {reason}"))?;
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
    if let Some(problem) = validate_spec(root, spec) {
        return Err(WorkspaceError::Message(problem));
    }
    let dest = crate::worktree::sibling_destination(root, &spec.name)
        .ok_or_else(|| "Cannot place a worktree next to this repository".to_owned())?;
    let dest_text = dest.to_string_lossy().into_owned();
    let base_ref = if spec.fetch {
        let wanted = if spec.base.trim().is_empty() {
            default_base(root)
        } else {
            spec.base.trim().to_owned()
        };
        fetch_base(root, &wanted)?
    } else {
        spec.base.trim().to_owned()
    };
    let reference = format!("refs/heads/{}", spec.branch);
    let exists = git_ok(root, &["rev-parse", "--verify", "--quiet", &reference]).is_ok();
    let args: Vec<&str> = if exists {
        vec!["worktree", "add", &dest_text, &spec.branch]
    } else if base_ref.is_empty() {
        vec!["worktree", "add", "-b", &spec.branch, &dest_text]
    } else {
        vec!["worktree", "add", "-b", &spec.branch, &dest_text, &base_ref]
    };
    git_ok(root, &args).map_err(|reason| format!("git worktree add failed: {reason}"))?;
    apply_sparse(&dest, &spec.sparse)?;
    crate::worktree::copy_includes(root, &dest);
    crate::worktree::copy_globs(root, &dest, &spec.include_globs);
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
    fn porcelain_parses_crlf_and_windows_style_paths() {
        let text = "worktree C:/work/repo\r\nHEAD aaa\r\nbranch refs/heads/main\r\n\r\nworktree C:/work/repo-feat\r\nHEAD bbb\r\ndetached\r\nlocked reason\r\n";
        let entries = parse_porcelain(text);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].branch.as_deref(), Some("main"));
        assert!(entries[0].path.to_string_lossy().ends_with("repo"));
        assert!(entries[1].detached && entries[1].locked);
        assert_eq!(entries[1].branch, None);
        assert!(entries[1].path.to_string_lossy().ends_with("repo-feat"));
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

    fn run_git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=Ada", "-c", "user.email=ada@test.local"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args)
            .output();
        let output = output.expect("git runs");
        assert!(
            output.status.success(),
            "git {args:?} in {}: {}",
            dir.display(),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn git_out(dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .expect("git runs");
        assert!(output.status.success(), "git {args:?}");
        String::from_utf8_lossy(&output.stdout).into_owned()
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

    #[test]
    fn create_applies_sparse_checkout_and_copies_include_globs() {
        let dir = crate::test_dir::TestDir::new("scan-sparse");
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

    #[test]
    fn create_fetches_the_base_ref_and_reports_missing_remotes() {
        let dir = crate::test_dir::TestDir::new("scan-fetch");
        let root = dir.join("repo");
        init_repo(&root);
        let error = fetch_base(&root, "main").expect_err("no remote to fetch from");
        assert!(error.to_string().contains("No remote"), "{error}");
        let bare = dir.join("remote.git");
        assert!(fs::create_dir_all(&bare).is_ok());
        run_git(&bare, &["init", "-q", "--bare", "-b", "main"]);
        let bare_text = bare.to_string_lossy().into_owned();
        run_git(&root, &["remote", "add", "origin", &bare_text]);
        run_git(&root, &["push", "-q", "-u", "origin", "main"]);
        // Another clone moves main on the remote ahead of the local checkout.
        let other = dir.join("other");
        let other_text = other.to_string_lossy().into_owned();
        run_git(&dir, &["clone", "-q", &bare_text, &other_text]);
        assert!(fs::write(other.join("remote-only.txt"), "new\n").is_ok());
        run_git(&other, &["add", "."]);
        run_git(&other, &["commit", "-q", "-m", "remote change"]);
        run_git(&other, &["push", "-q", "origin", "main"]);
        let spec = CreateSpec {
            name: "fetched".to_owned(),
            branch: "wt/fetched".to_owned(),
            base: "main".to_owned(),
            fetch: true,
            ..CreateSpec::default()
        };
        let dest = create(&root, &spec).expect("worktree created from fetched base");
        assert_eq!(
            fs::read_to_string(dest.join("remote-only.txt"))
                .ok()
                .as_deref(),
            Some("new\n"),
            "the worktree starts from the fetched remote commit"
        );
        assert_eq!(fetch_base(&root, "main").as_deref(), Ok("origin/main"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn spec_validation_names_the_problem() {
        let root = Path::new("/definitely/not/here/repo");
        let spec = |name: &str, branch: &str| CreateSpec {
            name: name.to_owned(),
            branch: branch.to_owned(),
            ..CreateSpec::default()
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
