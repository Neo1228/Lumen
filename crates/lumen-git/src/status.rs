//! Git decorations for the file tree: one `git status --porcelain=v1` read on a worker.
//!
//! The read runs off the UI thread (a [`lumen_core::jobs::Job`]) and never touches `State`.
//! Paths come back workspace-relative; a status on a file also decorates its parent folders
//! with the dominant mark (deleted files do not decorate folders).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use lumen_common::proc::{CaptureLimits, WaitOutcome, git_in, run_git_bounded};

/// Most of a status listing that is read, and how long its pipes are drained after git ends.
const STATUS_LIMIT: usize = 16 * 1024 * 1024;
const PIPE_GRACE: Duration = Duration::from_secs(1);

/// The decoration mark a row shows, in Git's one-letter vocabulary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GitMark {
    Modified,
    Added,
    Deleted,
    Renamed,
    Copied,
    Untracked,
}

impl GitMark {
    /// The one-letter badge drawn at the right of the row (`?` for an untracked file).
    pub fn letter(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Added => "A",
            Self::Deleted => "D",
            Self::Renamed => "R",
            Self::Copied => "C",
            Self::Untracked => "?",
        }
    }

    /// Higher wins when a path and a folder carry several marks.
    fn priority(self) -> u8 {
        match self {
            Self::Deleted => 5,
            Self::Modified => 4,
            Self::Added | Self::Untracked => 3,
            Self::Renamed => 2,
            Self::Copied => 1,
        }
    }

    /// Whether the mark also decorates the folders above the path.
    fn propagates(self) -> bool {
        !matches!(self, Self::Deleted)
    }
}

/// What one repository read found, keyed by workspace-relative path with `/` separators.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitRead {
    pub marks: HashMap<String, GitMark>,
    pub ignored: HashSet<String>,
}

impl GitRead {
    pub fn mark(&self, path: &str) -> Option<GitMark> {
        self.marks.get(path).copied()
    }

    /// True when `path` or one of its ancestor folders is ignored by `.gitignore`.
    pub fn is_ignored(&self, path: &str) -> bool {
        if self.ignored.is_empty() {
            return false;
        }
        if self.ignored.contains(path) {
            return true;
        }
        let mut rest = path;
        while let Some((parent, _)) = rest.rsplit_once('/') {
            if self.ignored.contains(parent) {
                return true;
            }
            rest = parent;
        }
        false
    }
}

/// Read git status for the workspace `cwd`. Failures (not a repository, no git) give an empty
/// read: the tree simply shows no decorations.
pub fn read_git_status(cwd: &Path, timeout: Duration) -> GitRead {
    // A folder outside every repository is asked again whenever one of its files changes.
    let Some(top) = repository_top(cwd, timeout) else {
        return GitRead::default();
    };
    let mut args = lumen_core::git::SAFE_FLAGS.to_vec();
    args.extend([
        "status",
        "--porcelain=v1",
        "-z",
        "--ignored=matching",
        "--untracked-files=all",
    ]);
    let Ok(status) = git_output(cwd, &args, timeout) else {
        return GitRead::default();
    };
    parse_porcelain_v1_z(&status, relative_prefix(cwd, &top).as_deref())
}

/// The top of the repository that holds `cwd`: the closest folder, as far up as git looks, with
/// a `.git` (a folder, or the file of a worktree or submodule). Found here, so that neither a
/// shell nor git has to start to learn it; git is asked about a `.git` that is not plainly one,
/// which it may pass over.
fn repository_top(cwd: &Path, timeout: Duration) -> Option<PathBuf> {
    let real = lumen_common::paths::canonicalize(cwd).ok()?;
    let found = real
        .ancestors()
        .enumerate()
        // Git always looks in the folder it starts in.
        .take_while(|(above, folder)| *above == 0 || lumen_common::host::git_looks_in(folder))
        .find(|(_, folder)| folder.join(".git").exists())
        .map(|(_, folder)| folder)?;
    if is_repository(found) {
        return Some(found.to_path_buf());
    }
    let mut args = lumen_core::git::SAFE_FLAGS.to_vec();
    args.extend(["rev-parse", "--show-toplevel"]);
    let top = git_output(cwd, &args, timeout).ok()?;
    Some(PathBuf::from(top.trim_end_matches(['\r', '\n'])))
}

/// Whether the `.git` of `folder` has a `HEAD`, itself or where its link file leads.
fn is_repository(folder: &Path) -> bool {
    let mut git = folder.join(".git");
    if git.is_file() {
        let Ok(link) = std::fs::read_to_string(&git) else {
            return false;
        };
        let Some(target) = link.strip_prefix("gitdir:") else {
            return false;
        };
        git = folder.join(target.trim());
    }
    // Old repositories keep `HEAD` as a link to a branch that may not be there yet.
    std::fs::symlink_metadata(git.join("HEAD")).is_ok()
}

/// Run git in `cwd` with no shell around it: its standard output when it ran to a clean end.
fn git_output(cwd: &Path, args: &[&str], timeout: Duration) -> Result<String, GitStatusError> {
    let limits = CaptureLimits {
        timeout,
        max_bytes: STATUS_LIMIT,
        grace: PIPE_GRACE,
        timeout_grace: PIPE_GRACE,
    };
    let mut command = git_in(cwd, args);
    let done = run_git_bounded(&mut command, Stdio::null(), limits, || false)
        .map_err(|err| GitStatusError::Shell(err.to_string()))?;
    if matches!(done.outcome, WaitOutcome::Exited(status) if status.success()) {
        return Ok(String::from_utf8_lossy(&done.stdout).into_owned());
    }
    Err(GitStatusError::Status(
        String::from_utf8_lossy(&done.stderr).into_owned(),
    ))
}

/// The workspace path under the repository root, with a trailing `/`, or `None` at the root.
fn relative_prefix(cwd: &Path, top: &Path) -> Option<String> {
    let canonical_cwd =
        lumen_common::paths::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let canonical_top =
        lumen_common::paths::canonicalize(top).unwrap_or_else(|_| top.to_path_buf());
    let rel = canonical_cwd.strip_prefix(&canonical_top).ok()?;
    let text = rel.to_string_lossy().replace('\\', "/");
    let text = text.trim_matches('/');
    (!text.is_empty()).then(|| format!("{text}/"))
}

/// Why a git status read produced no decoration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitStatusError {
    /// The shell command itself could not run.
    Shell(String),
    /// The command ran but reported a failure.
    Status(String),
}

impl std::fmt::Display for GitStatusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Shell(message) | Self::Status(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for GitStatusError {}

/// Parse `git status --porcelain=v1 -z --ignored=matching` output. `prefix` is the workspace
/// folder under the repository root (`None` at the root); paths outside it are dropped and the
/// rest are made workspace-relative.
pub fn parse_porcelain_v1_z(out: &str, prefix: Option<&str>) -> GitRead {
    let mut read = GitRead::default();
    let mut tokens = out.split('\0').filter(|token| !token.is_empty()).peekable();
    while let Some(token) = tokens.next() {
        let bytes = token.as_bytes();
        if bytes.len() < 4 || bytes[2] != b' ' {
            continue;
        }
        let (x, y) = (bytes[0] as char, bytes[1] as char);
        let mut path = token[3..].to_owned();
        if x == 'R' || x == 'C' || y == 'R' || y == 'C' {
            // Rename/copy entries carry the original path as the next token.
            let _original = tokens.next();
        }
        let trimmed = path.trim_end_matches('/');
        if x == '!' || y == '!' {
            path = trimmed.to_owned();
            if let Some(rel) = strip_prefix(&path, prefix) {
                read.ignored.insert(rel);
            }
            continue;
        }
        let mark = match (x, y) {
            ('?', _) | (_, '?') => GitMark::Untracked,
            ('A', _) | (_, 'A') => GitMark::Added,
            ('D', _) | (_, 'D') => GitMark::Deleted,
            ('R', _) | (_, 'R') => GitMark::Renamed,
            ('C', _) | (_, 'C') => GitMark::Copied,
            _ => GitMark::Modified,
        };
        let path = trimmed.to_owned();
        if let Some(rel) = strip_prefix(&path, prefix) {
            put_mark(&mut read.marks, rel, mark);
        }
    }
    propagate_folder_marks(&mut read.marks);
    read
}

fn strip_prefix(path: &str, prefix: Option<&str>) -> Option<String> {
    match prefix {
        None => Some(path.to_owned()),
        Some(prefix) => path.strip_prefix(prefix).map(str::to_owned),
    }
}

fn put_mark(marks: &mut HashMap<String, GitMark>, path: String, mark: GitMark) {
    match marks.get(&path).copied() {
        Some(existing) if existing.priority() >= mark.priority() => {}
        _ => {
            marks.insert(path, mark);
        }
    }
}

/// Decorating a parent folder shows the dominant mark of the changed files under it.
fn propagate_folder_marks(marks: &mut HashMap<String, GitMark>) {
    let mut folders = Vec::new();
    for (path, mark) in marks.iter() {
        if !mark.propagates() {
            continue;
        }
        let mut rest = path.as_str();
        while let Some((parent, _)) = rest.rsplit_once('/') {
            if !parent.is_empty() {
                folders.push((parent.to_owned(), *mark));
            }
            rest = parent;
        }
    }
    for (folder, mark) in folders {
        put_mark(marks, folder, mark);
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn reads_start_no_monitor_textconv_or_external_diff() {
        use lumen_common::testutil::{TestDir, git};
        let dir = TestDir::with_prefix("lumen-git", "config-programs");
        let marker = dir.join("ran");
        git(&dir, &["init", "-q"]);
        std::fs::write(dir.join("a.bin"), "one\n").expect("writable");
        std::fs::write(dir.join(".gitattributes"), "*.bin diff=x\n").expect("writable");
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-qm", "one"]);
        std::fs::write(dir.join("a.bin"), "two\n").expect("writable");
        let program = format!("touch {}; false", marker.display());
        for key in ["core.fsmonitor", "diff.external", "diff.x.textconv"] {
            git(&dir, &["config", key, &program]);
        }
        let timeout = Duration::from_secs(30);
        read_git_status(&dir, timeout);
        let diff = crate::diff::read::read_diff(
            &dir,
            &crate::diff::DiffSource::Unstaged,
            "a.bin",
            None,
            false,
            false,
            timeout,
        );
        assert!(diff.is_ok_and(|text| text.contains("+two")));
        assert!(!marker.exists());
    }

    use super::*;

    #[test]
    fn only_a_folder_with_a_repository_around_it_is_asked_about() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-git", "under");
        let make = |path: &str| {
            let folder = dir.join(path);
            std::fs::create_dir_all(&folder).expect("writable");
            folder
        };
        let top = |path: &str| repository_top(&make(path), Duration::from_secs(30));
        assert!(top("plain/deep").is_none());
        assert!(repository_top(&dir.join("missing"), Duration::from_secs(30)).is_none());
        make("repo/.git");
        std::fs::write(dir.join("repo/.git/HEAD"), "ref: refs/heads/main\n").expect("writable");
        assert!(top("repo").is_some());
        assert!(top("repo/src/deep").is_some());
        // A worktree or a submodule has a file of that name.
        std::fs::write(make("tree").join(".git"), "gitdir: ../repo/.git\n").expect("writable");
        assert!(top("tree/src").is_some());
        assert_eq!(
            read_git_status(&dir.join("plain"), Duration::from_secs(30)),
            GitRead::default()
        );
    }

    #[test]
    fn a_tree_status_read_starts_git_and_no_shell() {
        // In a process of its own, where the count is that of this test alone.
        if lumen_common::testutil::rerun_with_env(
            module_path!(),
            "a_tree_status_read_starts_git_and_no_shell",
            &[],
        ) {
            return;
        }
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-git", "one-call");
        let sub = dir.join("sub dir");
        std::fs::create_dir_all(&sub).expect("writable");
        let init = lumen_common::proc::git_command()
            .args(["init", "-q"])
            .current_dir(&dir)
            .status();
        assert!(init.is_ok_and(|status| status.success()));
        std::fs::write(sub.join("new.txt"), "one\n").expect("writable");
        let before = lumen_common::proc::login_env::commands_made_for_tests();
        let read = read_git_status(&sub, Duration::from_secs(60));
        let started = lumen_common::proc::login_env::commands_made_for_tests() - before;
        assert_eq!(read.mark("new.txt"), Some(GitMark::Untracked));
        // The guard's read of the repository's settings, and `git status`.
        assert_eq!(started, 2);
    }

    #[test]
    fn a_folder_named_git_that_is_no_repository_does_not_make_a_top() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-git", "empty-git");
        let sub = dir.join("sub");
        std::fs::create_dir_all(sub.join(".git")).expect("writable");
        let init = lumen_common::proc::git_command()
            .args(["init", "-q"])
            .current_dir(&dir)
            .status();
        assert!(init.is_ok_and(|status| status.success()));
        std::fs::write(sub.join("a.rs"), "one\n").expect("writable");
        let read = read_git_status(&sub, Duration::from_secs(60));
        assert_eq!(read.mark("a.rs"), Some(GitMark::Untracked));
    }

    #[test]
    fn porcelain_v1_z_parses_marks_renames_and_ignored_folders() {
        let out = " M a.txt\0?? new.txt\0R  src/c.rs\0src/b.rs\0!! dist/\0!! ignored.tmp\0 M src/deep/d.rs\0";
        let read = parse_porcelain_v1_z(out, None);
        assert_eq!(read.mark("a.txt"), Some(GitMark::Modified));
        assert_eq!(read.mark("new.txt"), Some(GitMark::Untracked));
        assert_eq!(read.mark("new.txt").map(GitMark::letter), Some("?"));
        assert_eq!(read.mark("src/c.rs"), Some(GitMark::Renamed));
        assert_eq!(read.mark("src"), Some(GitMark::Modified));
        assert_eq!(read.mark("src/deep"), Some(GitMark::Modified));
        assert_eq!(read.mark("src/deep/d.rs"), Some(GitMark::Modified));
        assert!(read.is_ignored("dist"));
        assert!(read.is_ignored("dist/out.js"));
        assert!(read.is_ignored("ignored.tmp"));
        assert!(!read.is_ignored("src"));
    }

    #[test]
    fn a_workspace_in_a_subfolder_only_shows_paths_below_it() {
        let out = " M crates/pane/a.rs\0 M other/b.rs\0?? crates/pane/new.txt\0";
        let read = parse_porcelain_v1_z(out, Some("crates/pane/"));
        assert_eq!(read.mark("a.rs"), Some(GitMark::Modified));
        assert_eq!(read.mark("new.txt"), Some(GitMark::Untracked));
        assert_eq!(read.mark("b.rs"), None);
        assert_eq!(read.mark("crates/pane/a.rs"), None);
    }

    #[test]
    fn deleted_files_do_not_decorate_their_folders() {
        let out = " D gone/x.rs\0";
        let read = parse_porcelain_v1_z(out, None);
        assert_eq!(read.mark("gone/x.rs"), Some(GitMark::Deleted));
        assert_eq!(read.mark("gone"), None);
    }
}
