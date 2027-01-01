//! Looking at a repository before git works in it: every look ends in time, and what could keep git
//! waiting, such as a named pipe in the place of its configuration, is refused without opening it.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use crate::proc::{CaptureLimits, WaitOutcome, capture, git_command, spawn_group};

/// Nested repositories looked at before an action. Past this the action is refused.
pub(super) const MAX_NESTED: usize = 300;

/// Longest all looks before one command take together.
const LOOK_TIME: Duration = Duration::from_secs(20);

/// Largest output read: the index of a very large repository.
const MAX_OUTPUT: usize = 512 * 1024 * 1024;

/// A `.git` file or a list of submodules is not larger.
const MAX_SMALL: u64 = 256 * 1024;

/// Why a repository is not worked in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// Git cannot read its settings or its index.
    Unreadable,
    /// A file git reads is a pipe, a device or a socket.
    NotAFile,
    /// It has too many repositories in it.
    TooMany,
    /// Git did not answer in time.
    Slow,
}

/// A repository no command may work in, and what is wrong with it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Refused {
    pub why: Why,
    /// The folder of the repository, or the file that is in the way.
    pub at: PathBuf,
}

impl Refused {
    pub(super) fn new(why: Why, at: &Path) -> Self {
        Self {
            why,
            at: at.to_path_buf(),
        }
    }

    /// A name of a setting git stops at, naming it in its message. `lumen_i18n::error_text` puts
    /// a sentence in its place; the two agree on [`super::REFUSAL`].
    pub(super) fn as_key(&self) -> String {
        let why = match self.why {
            Why::Unreadable => "unreadable",
            Why::NotAFile => "not-a-file",
            Why::TooMany => "too-many",
            Why::Slow => "slow",
        };
        let at: String = self
            .at
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_control() { '?' } else { c })
            .collect();
        format!("{}{why}:{at}", super::REFUSAL)
    }
}

/// The looks before one command, which share one deadline.
pub(super) struct Look {
    end: Instant,
}

impl Look {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Self {
            end: now.checked_add(LOOK_TIME).unwrap_or(now),
        }
    }

    /// Output of a git command that runs nothing of the repository at `dir`.
    pub(super) fn git(&self, dir: &Path, args: &[&str]) -> Result<Vec<u8>, Refused> {
        let refused = |why| Refused::new(why, dir);
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(refused(Why::Slow));
        }
        let mut command = git_command();
        command
            .args(["-c", "core.fsmonitor=false"])
            .args(args)
            .current_dir(dir)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = spawn_group(&mut command).map_err(|_err| refused(Why::Unreadable))?;
        let limits = CaptureLimits {
            timeout: left,
            max_bytes: MAX_OUTPUT,
            grace: Duration::from_secs(5),
            timeout_grace: Duration::from_millis(200),
        };
        let ran = capture(&mut child, limits);
        match ran.outcome {
            WaitOutcome::TimedOut => Err(refused(Why::Slow)),
            WaitOutcome::Exited(status)
                if status.success() && !ran.stdout_truncated && !ran.incomplete =>
            {
                Ok(ran.stdout)
            }
            _ => Err(refused(Why::Unreadable)),
        }
    }
}

/// The folder that holds `.git`, at or above `dir`.
pub(super) fn repository_root(dir: &Path) -> Option<&Path> {
    dir.ancestors()
        .find(|folder| std::fs::symlink_metadata(folder.join(".git")).is_ok())
}

/// The text of a small ordinary file. Anything else is not opened.
fn small_text(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    (meta.is_file() && meta.len() <= MAX_SMALL)
        .then(|| std::fs::read(path).ok())
        .flatten()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// The git directory of the repository at `root`, through the file of a worktree or submodule.
fn git_dir(root: &Path) -> Option<PathBuf> {
    let entry = root.join(".git");
    if entry.is_dir() {
        return Some(entry);
    }
    let text = small_text(&entry)?;
    let target = text.trim_end().strip_prefix("gitdir: ")?;
    Some(root.join(target))
}

/// Whether the `.git` of `root` leads to a repository, by the file git itself asks for first.
pub(super) fn holds_repository(root: &Path) -> bool {
    git_dir(root).is_some_and(|dir| std::fs::symlink_metadata(dir.join("HEAD")).is_ok())
}

/// Refuse a repository in which a file git reads on every command is no file: git would wait on
/// a pipe for ever.
pub(super) fn check_files(root: &Path) -> Result<(), Refused> {
    let plain = |path: PathBuf| match std::fs::metadata(&path) {
        // Git complains about a folder there and goes on.
        Ok(meta) if !meta.is_file() && !meta.is_dir() => Err(Refused::new(Why::NotAFile, &path)),
        _ => Ok(()),
    };
    for name in [".git", ".gitmodules", ".gitattributes", ".gitignore"] {
        plain(root.join(name))?;
    }
    let Some(own) = git_dir(root) else {
        return Ok(());
    };
    plain(own.join("commondir"))?;
    let shared = small_text(&own.join("commondir")).map(|text| own.join(text.trim_end()));
    for dir in std::iter::once(own).chain(shared) {
        for name in [
            "HEAD",
            "config",
            "config.worktree",
            "index",
            "packed-refs",
            "info/attributes",
            "info/exclude",
        ] {
            plain(dir.join(name))?;
        }
    }
    Ok(())
}

/// The folders `.gitmodules` of the repository around `dir` names.
pub(super) fn named_modules(dir: &Path) -> Vec<PathBuf> {
    let dir = crate::paths::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let Some(root) = repository_root(&dir) else {
        return Vec::new();
    };
    let text = small_text(&root.join(".gitmodules")).unwrap_or_default();
    text.lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("path"))
        .map(|(_, path)| root.join(path.trim().trim_matches('"')))
        .take(MAX_NESTED)
        .collect()
}

/// What git may be waiting on below `root` after it did not answer: a file of a repository that is
/// a pipe or a device. A search that ends after a moment, so nothing found proves nothing.
pub(super) fn blocking_file(root: &Path) -> Option<PathBuf> {
    const MAX_FOLDERS: usize = 20_000;

    let end = Instant::now().checked_add(Duration::from_secs(3))?;
    let mut open = vec![root.to_path_buf()];
    for _ in 0..MAX_FOLDERS {
        let folder = open.pop()?;
        if Instant::now() >= end {
            return None;
        }
        if let Err(refused) = check_files(&folder) {
            return Some(refused.at);
        }
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let inside = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if inside && entry.file_name() != ".git" {
                open.push(entry.path());
            }
        }
    }
    None
}
