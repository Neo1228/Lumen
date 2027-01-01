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

/// Nested repositories looked at together.
const AT_ONCE: usize = 8;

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

/// What tells that a file is as it was. The change time is the system's own: a command can set
/// the others back after it wrote something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileMark {
    path: PathBuf,
    /// Nothing where there is no file.
    about: Option<(u64, u64, i64, i64)>,
}

impl FileMark {
    /// Only where the system keeps a change time.
    pub(crate) fn of(path: &Path) -> Option<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            let about = match std::fs::symlink_metadata(path) {
                Ok(meta) if meta.is_symlink() => return None,
                Ok(meta) => Some((meta.ino(), meta.size(), meta.ctime(), meta.ctime_nsec())),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
                Err(_) => return None,
            };
            Some(Self {
                path: path.to_path_buf(),
                about,
            })
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            None
        }
    }
}

/// The marks of what decides about the repository at `root`: which git directory it has, its
/// settings and its index. `None` when they cannot be told, and then nothing is remembered.
pub(crate) fn marks_of_git(root: &Path) -> Option<Vec<FileMark>> {
    let own = git_dir(root)?;
    let shared = small_text(&own.join("commondir")).map(|text| own.join(text.trim_end()));
    let mut marks = vec![
        FileMark::of(&root.join(".git"))?,
        FileMark::of(&root.join(".gitattributes"))?,
    ];
    for dir in std::iter::once(own).chain(shared) {
        for name in [
            "commondir",
            "config",
            "config.worktree",
            "index",
            "info/attributes",
        ] {
            marks.push(FileMark::of(&dir.join(name))?);
        }
    }
    Some(marks)
}

/// The looks before one command, which share one deadline.
pub(super) struct Look {
    end: Instant,
    /// How often git was asked.
    #[cfg(all(test, unix))]
    asked: std::sync::atomic::AtomicUsize,
}

impl Look {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Self {
            end: now.checked_add(LOOK_TIME).unwrap_or(now),
            #[cfg(all(test, unix))]
            asked: Default::default(),
        }
    }

    #[cfg(all(test, unix))]
    pub(super) fn asked(&self) -> usize {
        self.asked.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// `look` at each of `paths`, some at a time, in their order.
    pub(super) fn at_each<T: Send>(
        &self,
        paths: &[PathBuf],
        look: impl Fn(&Path) -> Result<T, Refused> + Sync,
    ) -> Vec<Result<T, Refused>> {
        let next = std::sync::atomic::AtomicUsize::new(0);
        let work = || {
            let mut found = Vec::new();
            loop {
                let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(path) = paths.get(at) else {
                    return found;
                };
                found.push((at, look(path)));
            }
        };
        let mut all: Vec<(usize, Result<T, Refused>)> = std::thread::scope(|scope| {
            let others = (1..paths.len().min(AT_ONCE)).map(|_| scope.spawn(work));
            let others: Vec<_> = others.collect();
            let mut all = work();
            for other in others {
                // One that panicked found nothing; the gap below refuses the command.
                all.extend(other.join().unwrap_or_default());
            }
            all
        });
        if all.len() < paths.len() {
            let at = paths.first().map_or(Path::new(""), PathBuf::as_path);
            return vec![Err(Refused::new(Why::Unreadable, at))];
        }
        all.sort_by_key(|(at, _)| *at);
        all.into_iter().map(|(_, found)| found).collect()
    }

    /// Output of a git command that runs nothing of the repository at `dir`.
    pub(super) fn git(&self, dir: &Path, args: &[&str]) -> Result<Vec<u8>, Refused> {
        let refused = |why| Refused::new(why, dir);
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(refused(Why::Slow));
        }
        #[cfg(all(test, unix))]
        self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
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
