//! The unfinished merge, rebase, cherry-pick, revert or bisect of a repository: who started it, what
//! it would still do, and whether Lumen may go on with it.
//!
//! Git keeps such an operation as files in the git directory and does what they say: it runs the
//! `exec` lines of a list and starts `git-merge-<strategy>` for the strategy it finds there. A
//! command of an agent can write those files where the sandbox cannot keep a missing name closed.
//! So Lumen goes on only with an operation it has a record of, kept in its own data folder: it
//! started the operation itself, or the person said that they did. And even then only when
//! everything git would read from those files is known to start no program.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::git_text;
use crate::GitError;

mod files;

use files::{Files, problem_of, summary_of};

/// Below Lumen's data folder, which no confined command can write.
const RECORDS: &str = "git-operations.json";
const MAX_RECORDS: u64 = 1024 * 1024;
const LOCK_WAIT: Duration = Duration::from_secs(3);

/// How long finding the git directory may take.
const LOOKUP: Duration = Duration::from_secs(30);

/// An unfinished operation as its files describe it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operation {
    /// "Rebase in progress" and the like.
    pub label: &'static str,
    /// The commit, or for a bisect the branch, it started from.
    start: String,
    /// What it holds, for the person to recognise: the steps left, the commits, the options.
    pub contents: Vec<String>,
    /// Why Lumen does not go on with it, whoever started it.
    pub problem: Option<String>,
    /// Why Lumen does not even end it.
    stops_abort: Option<String>,
    /// Lumen has no record of it.
    pub unknown: bool,
}

impl Operation {
    /// One that Lumen started, for a view of it.
    #[must_use]
    pub fn started_here(label: &'static str) -> Self {
        Self {
            label,
            start: String::new(),
            contents: Vec::new(),
            problem: None,
            stops_abort: None,
            unknown: false,
        }
    }

    /// One nobody is known to have started, for a view of it.
    #[must_use]
    pub fn found(label: &'static str, contents: Vec<String>) -> Self {
        Self {
            contents,
            unknown: true,
            ..Self::started_here(label)
        }
    }
}

/// The operation the git directory `git_dir` records, `head` being the commit `HEAD` is on.
#[must_use]
pub fn operation_in(git_dir: &Path, head: &str, data_dir: &Path) -> Option<Operation> {
    let files = Files::new(git_dir);
    let label = files.label()?;
    let mut found = Operation {
        label,
        start: files.start(label).unwrap_or_else(|| head.to_owned()),
        contents: summary_of(&files, label),
        problem: problem_of(&files, false).map(|why| with_commands(&why, label)),
        stops_abort: problem_of(&files, true).map(|why| with_commands(&why, label)),
        unknown: true,
    };
    found.unknown = !is_known(data_dir, git_dir, &found);
    Some(found)
}

/// `why` and what the person can run in a terminal instead.
fn with_commands(why: &str, label: &str) -> String {
    let (go_on, end) = match label {
        files::MERGE => ("git merge --continue", "git merge --abort"),
        files::REBASE => ("git rebase --continue", "git rebase --abort"),
        files::CHERRY_PICK => ("git cherry-pick --continue", "git cherry-pick --abort"),
        files::REVERT => ("git revert --continue", "git revert --abort"),
        _ => ("git bisect next", "git bisect reset"),
    };
    let commands = lumen_i18n::tr_with(
        "git.op.in_terminal",
        &[("continue", &go_on), ("abort", &end)],
    );
    format!("{why} {commands}")
}

fn git_dir_and_head(root: &Path) -> Result<(PathBuf, String), GitError> {
    let dir = git_text(root, &["rev-parse", "--absolute-git-dir"], LOOKUP)?;
    let head = git_text(root, &["rev-parse", "--verify", "--quiet", "HEAD"], LOOKUP);
    Ok((
        PathBuf::from(dir.trim_end_matches(['\n', '\r'])),
        head.unwrap_or_default().trim().to_owned(),
    ))
}

/// The verb of `git <args>` and what follows it, past `-c name=value` and other leading options.
fn verb<'a>(args: &'a [&'a str]) -> Option<(&'a str, &'a [&'a str])> {
    let mut at = 0;
    while let Some(word) = args.get(at) {
        match *word {
            "-c" | "-C" => at += 2,
            flag if flag.starts_with('-') => at += 1,
            verb => return Some((verb, args.get(at + 1..).unwrap_or_default())),
        }
    }
    None
}

const ON: [&str; 4] = ["--continue", "--skip", "--abort", "--quit"];

/// The operation `git <args>` starts, if it can stop in the middle of one.
fn starts(args: &[&str]) -> Option<&'static str> {
    let (verb, rest) = verb(args)?;
    if rest.iter().any(|arg| ON.contains(arg)) {
        return None;
    }
    match verb {
        "merge" => Some(files::MERGE),
        "pull" if rest.contains(&"--no-rebase") => Some(files::MERGE),
        "pull" | "rebase" => Some(files::REBASE),
        "cherry-pick" => Some(files::CHERRY_PICK),
        "revert" => Some(files::REVERT),
        _ => None,
    }
}

/// Whether `git <args>` goes on with an unfinished operation or ends it.
fn goes_on(args: &[&str]) -> bool {
    let Some((verb, rest)) = verb(args) else {
        return false;
    };
    match verb {
        "merge" | "rebase" | "cherry-pick" | "revert" | "am" => {
            rest.iter().any(|arg| ON.contains(arg))
        }
        "bisect" => true,
        _ => false,
    }
}

/// Whether `git <args>` gives the operation up, which runs no step of it.
fn ends(args: &[&str]) -> bool {
    verb(args).is_some_and(|(verb, rest)| match verb {
        "bisect" => rest.first() == Some(&"reset"),
        _ => rest.first() == Some(&"--abort"),
    })
}

/// Before `git <args>` in `root`: refuse to go on with an operation nobody is known to have
/// started or that could start a program, and write down one that this command starts.
///
/// Hand what it returns to [`after`].
///
/// # Errors
///
/// The command must not run; the message says why.
pub fn before(root: &Path, args: &[&str], data_dir: &Path) -> Result<Started, GitError> {
    let commits = verb(args).is_some_and(|(verb, _)| verb == "commit");
    let started = starts(args);
    if !commits && started.is_none() && !goes_on(args) {
        return Ok(Started(None));
    }
    let (git_dir, head) = git_dir_and_head(root)?;
    let found = operation_in(&git_dir, &head, data_dir);
    match (found, started) {
        // Git refuses to start one over another, and the other stays what it was.
        (Some(_), Some(_)) | (None, None) => Ok(Started(None)),
        (None, Some(label)) => {
            remember(data_dir, &git_dir, label, &head).map_err(GitError::Local)?;
            Ok(Started(Some((label, head))))
        }
        // A commit concludes a merge, with the other side as a parent, and nothing else.
        (Some(found), None) if commits && found.label != files::MERGE => Ok(Started(None)),
        (Some(found), None) => match if ends(args) {
            found.stops_abort
        } else {
            found.problem
        } {
            _ if found.unknown => Err(GitError::Local(lumen_i18n::tr("git.op.confirm_first"))),
            Some(problem) => Err(GitError::Local(problem)),
            None => Ok(Started(None)),
        },
    }
}

/// The operation a command was about to start, and the commit it started from.
#[derive(Debug)]
pub struct Started(Option<(&'static str, String)>);

/// After `git <args>` in `root` ended, however it did: forget what is over, and keep the record of
/// what this command started and left in the middle. A read of the panel may have dropped it in
/// the time git took to write its files.
pub fn after(root: &Path, args: &[&str], data_dir: &Path, started: &Started) {
    let commits = verb(args).is_some_and(|(verb, _)| verb == "commit");
    if !commits && starts(args).is_none() && !goes_on(args) {
        return;
    }
    let Ok((git_dir, head)) = git_dir_and_head(root) else {
        return;
    };
    match (operation_in(&git_dir, &head, data_dir), &started.0) {
        (Some(now), Some((label, from))) if now.unknown && now.label == *label => {
            // Without it the panel asks the person, which is safe.
            let _ = remember(data_dir, &git_dir, label, from);
        }
        _ => forget_finished(&git_dir, data_dir),
    }
}

/// Drop the record of the operation in `git_dir` when there is none any more: files that appear
/// there later are somebody else's.
pub fn forget_finished(git_dir: &Path, data_dir: &Path) {
    if Files::new(git_dir).label().is_none() && load(data_dir).contains_key(&key(git_dir)) {
        // A record that stays is looked at again on the next read.
        let _ = change(data_dir, |records| {
            records.remove(&key(git_dir));
        });
    }
}

/// The person says that they started `shown`, which is what the panel showed them.
///
/// # Errors
///
/// The operation is another one by now, or the record cannot be written.
pub fn confirm(root: &Path, shown: &Operation, data_dir: &Path) -> Result<(), GitError> {
    let (git_dir, head) = git_dir_and_head(root)?;
    match operation_in(&git_dir, &head, data_dir) {
        Some(now) if now == *shown => {
            remember(data_dir, &git_dir, now.label, &now.start).map_err(GitError::Local)
        }
        _ => Err(GitError::Local(lumen_i18n::tr(
            "git.depth.changed_since_confirm",
        ))),
    }
}

fn key(git_dir: &Path) -> String {
    lumen_common::paths::canonicalize(git_dir)
        .unwrap_or_else(|_err| git_dir.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn load(data_dir: &Path) -> Map<String, Value> {
    lumen_common::store_file::load_json_capped(&data_dir.join(RECORDS), MAX_RECORDS)
}

fn is_known(data_dir: &Path, git_dir: &Path, found: &Operation) -> bool {
    load(data_dir).get(&key(git_dir)).is_some_and(|record| {
        record["operation"] == found.label && record["start"] == found.start.as_str()
    })
}

fn remember(data_dir: &Path, git_dir: &Path, label: &str, start: &str) -> Result<(), String> {
    change(data_dir, |records| {
        records.insert(key(git_dir), json!({ "operation": label, "start": start }));
    })
}

fn change(data_dir: &Path, edit: impl FnOnce(&mut Map<String, Value>)) -> Result<(), String> {
    let path = data_dir.join(RECORDS);
    let failed = |err: std::io::Error| format!("cannot write {}: {err}", path.display());
    std::fs::create_dir_all(data_dir).map_err(failed)?;
    let _lock = lumen_common::fslock::lock_file(&path.with_extension("json.lock"), LOCK_WAIT)
        .map_err(failed)?;
    let mut records = load(data_dir);
    edit(&mut records);
    // A repository that is gone needs no record.
    records.retain(|dir, _| Path::new(dir).is_dir());
    lumen_common::fs_atomic::write_private(&path, Value::Object(records).to_string().as_bytes())
        .map_err(failed)
}

#[cfg(test)]
mod tests;
