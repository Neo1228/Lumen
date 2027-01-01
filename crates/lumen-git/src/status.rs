//! Git decorations for the file tree: one `git status --porcelain=v1` read on a worker.
//!
//! The read runs off the UI thread (a [`lumen_core::jobs::Job`]) and never touches `State`.
//! Paths come back workspace-relative; a status on a file also decorates its parent folders
//! with the dominant mark (deleted files do not decorate folders).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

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
    if !under_git(cwd) {
        return GitRead::default();
    }
    let top = git_text(cwd, "git rev-parse --show-toplevel", timeout);
    let Ok(top) = top else {
        return GitRead::default();
    };
    let top = PathBuf::from(top.trim());
    let status_cmd = format!(
        "{} git {} status --porcelain=v1 -z --ignored=matching --untracked-files=all",
        lumen_core::git::READ_ENV,
        lumen_core::git::SAFE_FLAGS
    );
    let Ok(status) = git_text(cwd, &status_cmd, timeout) else {
        return GitRead::default();
    };
    parse_porcelain_v1_z(&status, relative_prefix(cwd, &top).as_deref())
}

/// Whether a repository can hold `cwd`: a `.git` (a folder, or the file of a worktree or
/// submodule) in it or above it, as far up as git looks. Without one git finds none either, so
/// neither a shell nor git has to start to learn that.
fn under_git(cwd: &Path) -> bool {
    lumen_common::paths::canonicalize(cwd).is_ok_and(|real| {
        real.ancestors()
            .enumerate()
            // Git always looks in the folder it starts in.
            .take_while(|(above, folder)| *above == 0 || lumen_common::host::git_looks_in(folder))
            .any(|(_, folder)| folder.join(".git").exists())
    })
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

fn git_text(cwd: &Path, command: &str, timeout: Duration) -> Result<String, GitStatusError> {
    let (code, stdout, stderr) = lumen_common::proc::run_posix_bounded(cwd, command, timeout)
        .map_err(GitStatusError::Shell)?;
    if code == Some(0) {
        return Ok(stdout);
    }
    Err(GitStatusError::Status(if stderr.trim().is_empty() {
        stdout
    } else {
        stderr
    }))
}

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
        assert!(!under_git(&make("plain/deep")));
        assert!(!under_git(&dir.join("missing")));
        make("repo/.git");
        assert!(under_git(&make("repo")));
        assert!(under_git(&make("repo/src/deep")));
        // A worktree or a submodule has a file of that name.
        std::fs::write(make("tree").join(".git"), "gitdir: elsewhere\n").expect("writable");
        assert!(under_git(&make("tree/src")));
        assert_eq!(
            read_git_status(&dir.join("plain"), Duration::from_secs(30)),
            GitRead::default()
        );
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
