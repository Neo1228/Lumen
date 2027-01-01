//! Running the filter of a repository to see whether a file is changed at all.
//!
//! Lumen reads a repository without the filters it defines ([`crate::proc::with_filter`]), so a
//! file shows as changed when only what its filter takes out was added: the output of a notebook,
//! a local password. Git knows better once the filter runs. Here it does, in the sandbox: it reads
//! the repository, writes only a private temporary folder, has no network, and ends in time.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::tools::{CACHES, Kind, confined_as};
use super::{Level, Support, support};
use crate::proc::{CaptureLimits, FileMark, WaitOutcome, capture, git_command, spawn_group};

/// Files looked at in one go; with more of them all stay listed.
const MAX_FILES: usize = 100;

const LIMITS: CaptureLimits = CaptureLimits {
    timeout: Duration::from_secs(5),
    max_bytes: 1024 * 1024,
    grace: Duration::from_millis(500),
    timeout_grace: Duration::from_millis(200),
};

/// How long an answer holds while the files are as they were: the filter itself may change.
const HOLDS: Duration = Duration::from_mins(1);

/// The answer for one repository, the files it was given for and when.
type Answer = (Vec<FileMark>, BTreeSet<String>, Instant);

static ANSWERS: LazyLock<Mutex<HashMap<PathBuf, Answer>>> = LazyLock::new(Mutex::default);

/// Which of `paths` in the repository at `root` hold, after its filters, what the index holds.
/// None where there is no sandbox or anything goes wrong: then they stay listed as changed.
#[must_use]
pub fn unchanged_when_filtered(root: &Path, data_dir: &Path, paths: &[&str]) -> BTreeSet<String> {
    let confines = matches!(support(), Support::Seatbelt | Support::Bubblewrap(_));
    if paths.is_empty() || paths.len() > MAX_FILES || !confines {
        return BTreeSet::new();
    }
    let marks = crate::proc::marks_of_git(root).and_then(|mut marks| {
        for path in paths {
            marks.push(FileMark::of(&root.join(path))?);
        }
        Some(marks)
    });
    let answers = || ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(marks) = &marks
        && let Some((known, answer, then)) = answers().get(root)
        && known == marks
        && then.elapsed() < HOLDS
    {
        return answer.clone();
    }
    let Some(changed) = changed(root, data_dir, paths) else {
        return BTreeSet::new();
    };
    let same = paths.iter().filter(|path| !changed.contains(**path));
    let same: BTreeSet<String> = same.map(|path| (*path).to_owned()).collect();
    if let Some(marks) = marks {
        answers().insert(root.to_path_buf(), (marks, same.clone(), Instant::now()));
    }
    same
}

/// Those of `paths` git calls changed on the disk, with every filter in force.
fn changed(root: &Path, data_dir: &Path, paths: &[&str]) -> Option<BTreeSet<String>> {
    let mut command = git_command();
    command
        .args(["--literal-pathspecs", "-c", "core.fsmonitor=false"])
        // A status calls a file of another size changed without asking its filter.
        .args(["diff", "--name-only", "-z", "--no-renames", "--no-relative"])
        .args([
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=all",
            "--",
        ])
        .args(paths)
        .current_dir(root)
        .env("GIT_OPTIONAL_LOCKS", "0");
    let kind = Kind::Reads {
        outputs: Vec::new(),
        private: CACHES.to_vec(),
        cwd: None,
    };
    let (mut command, mut hold) =
        confined_as(&command, root, Level::Offline, data_dir, kind).ok()?;
    hold.complete(&mut command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let ran = capture(&mut spawn_group(&mut command).ok()?, LIMITS);
    let whole = !ran.stdout_truncated && !ran.incomplete;
    if !(matches!(ran.outcome, WaitOutcome::Exited(status) if status.success()) && whole) {
        return None;
    }
    let text = String::from_utf8_lossy(&ran.stdout).into_owned();
    Some(text.split_terminator('\0').map(str::to_owned).collect())
}
