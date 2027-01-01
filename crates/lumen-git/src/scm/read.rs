//! Reading the repository for the panel: `git status`, numstat and the branch compare. Runs on a
//! worker thread; nothing here touches `State`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{BranchCompare, LIST_CAP, ScmArea, ScmEntry, ScmKind, ScmSnapshot, SubmoduleState};
use crate::GitError;
use crate::notes::ReviewNote;
use lumen_common::proc::{git_read_exports, guarded_args, shell_word};

/// What one read of the repository found.
#[derive(Debug)]
pub struct ScmRead {
    pub snapshot: ScmSnapshot,
    pub compare: Option<BranchCompare>,
    /// The base the compare used (the pick, or the repository's default branch).
    pub base: Option<String>,
    /// The saved review notes of this repository; read on the first read only.
    pub notes: Option<Vec<ReviewNote>>,
}

#[derive(Debug)]
pub enum ScmReadError {
    NotRepo,
    Failed(String),
}

/// What a read needs to know.
#[derive(Debug)]
pub struct ScmReadRequest {
    pub cwd: PathBuf,
    pub base_pick: Option<String>,
    /// Without a pick, compare against the branch upstream when it has one.
    pub compare_upstream: bool,
    /// Lumen's data folder: where it keeps which operations it started, and the review notes.
    pub data_dir: PathBuf,
    /// The review notes still have to be read.
    pub load_notes: bool,
    pub timeout: Duration,
}

fn is_not_repository(said: &str) -> bool {
    let said = said.to_ascii_lowercase();
    said.contains("not a git repository") || said.contains("must be run in a work tree")
}

/// Command line of `git <args>` in `cwd` for a shell, guarded as
/// [`git_in`](lumen_common::proc::git_in) says, with literal paths (a file named `*.rs` is a
/// file, not a pattern).
pub fn git_line(cwd: &Path, args: &[&str]) -> String {
    let mut all = lumen_core::git::SAFE_FLAGS.to_vec();
    all.extend(args);
    crate::error::guarded_line(cwd, &all)
}

/// Run `git <args>` in `cwd` and return its standard output; a failure is what git said.
pub fn git_text(cwd: &Path, args: &[&str], timeout: Duration) -> Result<String, GitError> {
    let ran = lumen_common::proc::run_posix_bounded(cwd, &git_line(cwd, args), timeout)
        .map_err(GitError::Shell)?;
    git_said(args, ran)
}

/// Whether `git <args>` moves history or the stash, and so runs hooks and must not be cut off:
/// a kill halfway can leave the person's edits only in a stash.
#[must_use]
pub fn rewrites_work(args: &[&str]) -> bool {
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match *word {
            "-c" | "-C" => {
                words.next();
            }
            "stash" => return !matches!(words.next(), Some(&"list" | &"show")),
            "commit" | "merge" | "rebase" | "cherry-pick" | "revert" | "am" | "pull" => {
                return true;
            }
            flag if flag.starts_with('-') => {}
            _ => return false,
        }
    }
    false
}

/// [`git_text`] with no deadline, ended only by `cancel`.
pub fn git_text_cancellable(
    cwd: &Path,
    args: &[&str],
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<String, GitError> {
    let ran = lumen_common::proc::run_posix_cancellable(cwd, &git_line(cwd, args), cancel)
        .map_err(GitError::Shell)?;
    git_said(args, ran)
}

fn git_said(
    args: &[&str],
    (code, stdout, stderr): (Option<i32>, String, String),
) -> Result<String, GitError> {
    if code == Some(0) {
        return Ok(stdout);
    }
    let said = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    Err(GitError::Command(if said.is_empty() {
        format!(
            "git {} exited with {}",
            args.first().copied().unwrap_or(""),
            code.map_or_else(|| "a timeout".to_owned(), |c| c.to_string())
        )
    } else {
        crate::error::said(said)
    }))
}

/// Why the repository at `root` could not be read, naming what git waited on if it did.
fn failed(root: &Path, err: &GitError) -> ScmReadError {
    let said = err.to_string();
    let waited = || lumen_common::proc::blocked_by(root);
    let said = if said.contains("timeout") || said.contains("timed out") {
        waited().unwrap_or(said)
    } else {
        said
    };
    ScmReadError::Failed(lumen_i18n::error_text::localize(&said))
}

/// Read the repository containing `request.cwd`.
pub fn read_repository(request: &ScmReadRequest) -> Result<ScmRead, ScmReadError> {
    let timeout = request.timeout;
    let top = match git_text(&request.cwd, lumen_core::git::REV_PARSE_TOPLEVEL, timeout) {
        Ok(text) => text.trim().to_owned(),
        Err(err) if is_not_repository(&err.to_string()) => return Err(ScmReadError::NotRepo),
        Err(err) => {
            return Err(ScmReadError::Failed(lumen_i18n::error_text::localize(
                &err.to_string(),
            )));
        }
    };
    if top.is_empty() {
        return Err(ScmReadError::NotRepo);
    }
    let root = PathBuf::from(top);
    let (sections, left_out) = run_batch(
        &root,
        request.base_pick.as_deref(),
        request.compare_upstream,
        timeout,
    )
    .map_err(|err| failed(&root, &err))?;
    let part = |index: usize| {
        sections
            .get(index)
            .filter(|(rc, _)| *rc == 0)
            .map(|(_, text)| text)
    };
    let status = match part(0) {
        Some(status) => Cow::Borrowed(status),
        // The batch can lose a section (a capped output, a missing marker): ask git once more
        // and use its output, or its own words about the failure.
        None => match git_text(
            &root,
            &[
                "status",
                "--porcelain=v2",
                "--branch",
                "-z",
                "--untracked-files=all",
            ],
            timeout,
        ) {
            Ok(status) => Cow::Owned(status),
            Err(err) if is_not_repository(&err.to_string()) => return Err(ScmReadError::NotRepo),
            Err(err) => return Err(failed(&root, &err)),
        },
    };
    let mut snapshot = parse_status(&status);
    snapshot.root = root.clone();
    super::nested::add(&root, &mut snapshot, timeout);
    // Counts are a nicety: a failed numstat leaves the rows without them.
    let staged = part(1).map(|text| parse_numstat(text)).unwrap_or_default();
    let unstaged = part(2).map(|text| parse_numstat(text)).unwrap_or_default();
    for entry in &mut snapshot.entries {
        let source = match entry.area {
            ScmArea::Staged => &staged,
            ScmArea::Changes => &unstaged,
            _ => continue,
        };
        entry.counts = source.get(&entry.path).copied();
    }
    snapshot.remote = part(3).and_then(|text| {
        let names: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .collect();
        names
            .iter()
            .find(|name| **name == "origin")
            .or_else(|| names.first())
            .map(|name| (*name).to_owned())
    });
    snapshot.operation = part(4).and_then(|dir| {
        let git_dir = Path::new(dir.trim_end_matches(['\n', '\r']));
        super::operation::forget_finished(git_dir, &request.data_dir);
        super::operation::operation_in(git_dir, head_commit(&status), &request.data_dir)
    });
    let changed: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|entry| entry.area != ScmArea::Staged)
        .map(|entry| entry.path.as_str())
        .collect();
    snapshot.unfiltered = lumen_common::proc::with_filter(&root, &left_out, &changed);
    hold_by_filter(&root, &mut snapshot, &request.data_dir);
    let base = part(5)
        .map(|text| text.trim().to_owned())
        .filter(|name| !name.is_empty());
    let compare = match (&base, snapshot.has_commits) {
        (Some(base), true) => Some(compare_from(base, &sections)),
        _ => None,
    };
    let notes = request
        .load_notes
        .then(|| crate::notes::load_notes(&request.data_dir, &root));
    Ok(ScmRead {
        snapshot,
        compare,
        base,
        notes,
    })
}

/// Take the files off the list that are not changed once their filter ran, in the sandbox.
fn hold_by_filter(root: &Path, snapshot: &mut ScmSnapshot, data_dir: &Path) {
    let listed = |entry: &&ScmEntry| {
        entry.area == ScmArea::Changes && snapshot.unfiltered.contains(&entry.path)
    };
    let paths: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(listed)
        .map(|entry| entry.path.as_str())
        .collect();
    let held = lumen_common::sandbox::unchanged_when_filtered(root, data_dir, &paths);
    snapshot
        .entries
        .retain(|entry| entry.area != ScmArea::Changes || !held.contains(&entry.path));
    snapshot.unfiltered.retain(|path| !held.contains(path));
    snapshot.held_by_filter = held;
}

/// The full name of the commit `HEAD` is on, from the headers of a status.
fn head_commit(status: &str) -> &str {
    status
        .split('\0')
        .find_map(|token| token.strip_prefix("# branch.oid "))
        .filter(|oid| *oid != "(initial)")
        .unwrap_or_default()
}

/// Parse `git status --porcelain=v2 --branch -z`.
pub fn parse_status(out: &str) -> ScmSnapshot {
    let mut snapshot = ScmSnapshot::default();
    let mut tokens = out.split('\0').peekable();
    let mut counts = HashMap::<ScmArea, usize>::new();
    while let Some(token) = tokens.next() {
        if let Some(header) = token.strip_prefix("# ") {
            parse_header(&mut snapshot, header);
            continue;
        }
        let kind = token.as_bytes().first().copied();
        if matches!(kind, Some(b'1' | b'2' | b'u'))
            && let Some((path, state)) = parse_submodule(token)
        {
            snapshot.submodules.insert(path, state);
        }
        let parsed: Vec<ScmEntry> = match kind {
            Some(b'1') => parse_ordinary(token),
            Some(b'2') => {
                let old = tokens.next().unwrap_or("");
                parse_renamed(token, old)
            }
            Some(b'u') => parse_unmerged(token).into_iter().collect(),
            Some(b'?') => token
                .strip_prefix("? ")
                .map(|path| ScmEntry {
                    path: path.to_owned(),
                    old_path: None,
                    area: ScmArea::Untracked,
                    kind: ScmKind::Untracked,
                    counts: None,
                    conflict: None,
                })
                .into_iter()
                .collect(),
            _ => Vec::new(),
        };
        for entry in parsed {
            let seen = counts.entry(entry.area).or_insert(0);
            *seen += 1;
            if *seen > LIST_CAP + 1 {
                snapshot.truncated = true;
                continue;
            }
            snapshot.entries.push(entry);
        }
    }
    snapshot
        .entries
        .sort_by_cached_key(|entry| entry.path.to_lowercase());
    snapshot
}

fn parse_header(snapshot: &mut ScmSnapshot, header: &str) {
    if let Some(oid) = header.strip_prefix("branch.oid ") {
        snapshot.has_commits = oid != "(initial)";
        snapshot.head = oid.chars().take(7).collect::<String>();
        if !snapshot.has_commits {
            snapshot.head.clear();
        }
    } else if let Some(head) = header.strip_prefix("branch.head ") {
        if head == "(detached)" {
            snapshot.detached = true;
        } else {
            snapshot.branch = Some(head.to_owned());
        }
    } else if let Some(upstream) = header.strip_prefix("branch.upstream ") {
        snapshot.upstream = Some(upstream.to_owned());
    } else if let Some(ab) = header.strip_prefix("branch.ab ") {
        let mut parts = ab.split_whitespace();
        let take = |part: Option<&str>, sign: char| {
            part.and_then(|p| p.strip_prefix(sign))
                .and_then(|n| n.parse::<u32>().ok())
                .unwrap_or(0)
        };
        snapshot.ahead = take(parts.next(), '+');
        snapshot.behind = take(parts.next(), '-');
    }
}

/// The submodule state of a changed-entry line, `None` for ordinary files.
fn parse_submodule(token: &str) -> Option<(String, SubmoduleState)> {
    let count = match token.as_bytes().first()? {
        b'1' => 9,
        b'2' => 10,
        _ => 11,
    };
    let fields: Vec<&str> = token.splitn(count, ' ').collect();
    let flags = fields.get(2)?.strip_prefix('S')?.as_bytes();
    let path = fields.get(count - 1)?;
    Some((
        (*path).to_owned(),
        SubmoduleState {
            commit_changed: flags.first() == Some(&b'C'),
            modified: flags.get(1) == Some(&b'M'),
            untracked: flags.get(2) == Some(&b'U'),
        },
    ))
}

fn kind_of(letter: u8) -> Option<ScmKind> {
    match letter {
        b'M' => Some(ScmKind::Modified),
        b'A' => Some(ScmKind::Added),
        b'D' => Some(ScmKind::Deleted),
        b'R' => Some(ScmKind::Renamed),
        b'C' => Some(ScmKind::Copied),
        b'T' => Some(ScmKind::TypeChanged),
        _ => None,
    }
}

/// The entries of an `XY` pair: one staged (`X`) and one in the working tree (`Y`).
fn split_xy(xy: &[u8], path: &str, old_path: Option<&str>) -> Vec<ScmEntry> {
    let mut out = Vec::new();
    for (letter, area) in [
        (xy.first().copied().unwrap_or(b'.'), ScmArea::Staged),
        (xy.get(1).copied().unwrap_or(b'.'), ScmArea::Changes),
    ] {
        let Some(kind) = kind_of(letter) else {
            continue;
        };
        out.push(ScmEntry {
            path: path.to_owned(),
            // Only the staged side of a rename has a previous path.
            old_path: old_path
                .filter(|_| area == ScmArea::Staged || kind == ScmKind::Renamed)
                .map(str::to_owned),
            area,
            kind,
            counts: None,
            conflict: None,
        });
    }
    out
}

fn parse_ordinary(token: &str) -> Vec<ScmEntry> {
    let fields: Vec<&str> = token.splitn(9, ' ').collect();
    match (fields.get(1), fields.get(8)) {
        (Some(xy), Some(path)) => split_xy(xy.as_bytes(), path, None),
        _ => Vec::new(),
    }
}

fn parse_renamed(token: &str, old: &str) -> Vec<ScmEntry> {
    let fields: Vec<&str> = token.splitn(10, ' ').collect();
    match (fields.get(1), fields.get(9)) {
        (Some(xy), Some(path)) => split_xy(xy.as_bytes(), path, Some(old)),
        _ => Vec::new(),
    }
}

fn parse_unmerged(token: &str) -> Option<ScmEntry> {
    let fields: Vec<&str> = token.splitn(11, ' ').collect();
    let xy = fields.get(1)?;
    let path = fields.get(10)?;
    let conflict = match *xy {
        "DD" => "Both deleted",
        "AU" => "Added by us",
        "UD" => "Deleted by them",
        "UA" => "Added by them",
        "DU" => "Deleted by us",
        "AA" => "Both added",
        _ => "Both modified",
    };
    Some(ScmEntry {
        path: (*path).to_owned(),
        old_path: None,
        area: ScmArea::Conflicts,
        kind: ScmKind::Conflict,
        counts: None,
        conflict: Some(conflict),
    })
}

/// Parse `git diff --numstat -z` into line counts by path (binary files have none).
pub fn parse_numstat(out: &str) -> HashMap<String, (u32, u32)> {
    let mut map = HashMap::new();
    let mut tokens = out.split('\0');
    while let Some(token) = tokens.next() {
        let mut parts = token.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        // A rename lists an empty path, then the old and the new one.
        let path = if path.is_empty() {
            let _old = tokens.next();
            tokens.next().unwrap_or("")
        } else {
            path
        };
        if let (Ok(added), Ok(removed)) = (added.parse::<u32>(), removed.parse::<u32>()) {
            map.insert(path.to_owned(), (added, removed));
        }
    }
    map
}

/// Parse `git diff --name-status -z` into branch entries.
pub fn parse_name_status(out: &str, counts: &HashMap<String, (u32, u32)>) -> Vec<ScmEntry> {
    let mut entries = Vec::new();
    let mut tokens = out.split('\0');
    while let Some(status) = tokens.next() {
        let Some(letter) = status.as_bytes().first().copied() else {
            continue;
        };
        let Some(kind) = kind_of(letter) else {
            continue;
        };
        let (path, old_path) = if matches!(kind, ScmKind::Renamed | ScmKind::Copied) {
            let old = tokens.next().unwrap_or("");
            (tokens.next().unwrap_or(""), Some(old.to_owned()))
        } else {
            (tokens.next().unwrap_or(""), None)
        };
        if path.is_empty() {
            continue;
        }
        entries.push(ScmEntry {
            path: path.to_owned(),
            old_path,
            area: ScmArea::Branch,
            kind,
            counts: counts.get(path).copied(),
            conflict: None,
        });
        if entries.len() > LIST_CAP + 1 {
            break;
        }
    }
    entries
}

/// Marker line between the outputs of one batched shell run (followed by the exit code).
const SPLIT: &str = "@@lumen-split@@";

/// The exit code and output of each command of a batch, and the filters of the repository that did
/// not run for it.
type Batch = (Vec<(i32, String)>, Vec<String>);

/// Everything the panel reads about a repository, in one shell: a login shell costs more than the
/// git commands it runs, and the panel reads every few seconds. Sections, in order: status,
/// staged numstat, unstaged numstat, remotes, git dir, the comparison base, then the branch compare
/// (`rev-list` counts, numstat, name-status) when there is a base and a commit.
fn run_batch(
    root: &Path,
    base_pick: Option<&str>,
    compare_upstream: bool,
    timeout: Duration,
) -> Result<Batch, GitError> {
    let mark = format!("printf '\\n%s %s\\n' '{SPLIT}' \"$?\"");
    let pick = shell_word(base_pick.unwrap_or(""));
    // A failed lookup (no upstream) leaves `base` empty, so the default below applies.
    let upstream = if compare_upstream {
        "[ -n \"$base\" ] || base=$(g rev-parse --abbrev-ref '@{u}' 2>/dev/null) || base=''"
    } else {
        ""
    };
    let (exports, left_out) = git_read_exports(root);
    let safe_flags = lumen_core::git::SAFE_FLAGS.join(" ");
    let (status, diff) = (
        guarded_args(&["status"]).join(" "),
        guarded_args(&["diff"]).join(" "),
    );
    let script = format!(
        r#"{exports}g() {{ git {safe_flags} "$@"; }}
g {status} --porcelain=v2 --branch -z --untracked-files=all 2>/dev/null; {mark}
g {diff} --cached --numstat -z 2>/dev/null; {mark}
g {diff} --numstat -z 2>/dev/null; {mark}
g remote 2>/dev/null; {mark}
g rev-parse --absolute-git-dir 2>/dev/null; {mark}
base={pick}
{upstream}
if [ -z "$base" ]; then
  base=$(g symbolic-ref --quiet --short refs/remotes/origin/HEAD 2>/dev/null)
  if [ -z "$base" ]; then
    for c in main master develop; do
      if g rev-parse --verify --quiet "refs/heads/$c" >/dev/null 2>&1; then base=$c; break; fi
    done
  fi
fi
if ! g rev-parse --verify --quiet HEAD >/dev/null 2>&1; then base=''; fi
printf '%s' "$base"; {mark}
if [ -n "$base" ]; then
  g rev-list --left-right --count "$base...HEAD" 2>&1; {mark}
  g {diff} --numstat -z "$base...HEAD" 2>/dev/null; {mark}
  g {diff} --name-status -z -M "$base...HEAD" 2>&1; {mark}
fi
"#
    );
    let (code, stdout, stderr) =
        lumen_common::proc::run_posix_bounded(root, &script, timeout).map_err(GitError::Shell)?;
    if code != Some(0) && stdout.is_empty() {
        return Err(GitError::Command(if stderr.trim().is_empty() {
            lumen_i18n::tr("korean.msg.git_could_not_be_run")
        } else {
            crate::error::said(stderr.trim())
        }));
    }
    Ok((split_sections(&stdout), left_out))
}

/// Cut a batched output at its marker lines: `(exit code, text)` per command.
fn split_sections(out: &str) -> Vec<(i32, String)> {
    let mut sections = Vec::new();
    let mut rest = out;
    let needle = format!("\n{SPLIT} ");
    while let Some(at) = rest.find(&needle) {
        let text = &rest[..at];
        let after = &rest[at + needle.len()..];
        let (rc, tail) = after.split_once('\n').unwrap_or((after, ""));
        sections.push((rc.trim().parse().unwrap_or(-1), text.to_owned()));
        rest = tail;
    }
    sections
}

/// The branch compare from sections 6..=8 of a batch.
fn compare_from(base: &str, sections: &[(i32, String)]) -> BranchCompare {
    let counts = sections.get(6);
    let Some((0, counts)) = counts else {
        return BranchCompare {
            base: base.to_owned(),
            error: Some(
                counts
                    .map(|(_, said)| said.trim().to_owned())
                    .filter(|said| !said.is_empty())
                    .unwrap_or_else(|| {
                        lumen_i18n::tr("korean.msg.the_comparison_could_not_be_read")
                    }),
            ),
            ..BranchCompare::default()
        };
    };
    let mut numbers = counts
        .split_whitespace()
        .filter_map(|n| n.parse::<u32>().ok());
    let (behind, ahead) = (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0));
    let stats = sections
        .get(7)
        .filter(|(rc, _)| *rc == 0)
        .map(|(_, text)| parse_numstat(text))
        .unwrap_or_default();
    let (entries, error) = match sections.get(8) {
        Some((0, text)) => (parse_name_status(text, &stats), None),
        Some((_, said)) => (Vec::new(), Some(said.trim().to_owned())),
        None => (Vec::new(), None),
    };
    BranchCompare {
        base: base.to_owned(),
        ahead,
        behind,
        entries,
        error,
    }
}

/// Local and remote branch names for the base picker.
pub fn list_refs(root: &Path, timeout: Duration) -> Vec<String> {
    let text = git_text(
        root,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/heads",
            "refs/remotes",
        ],
        timeout,
    )
    .unwrap_or_default();
    text.lines()
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.ends_with("/HEAD") && *name != "origin")
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_v2_groups_areas_and_branch_headers() {
        let out = concat!(
            "# branch.oid 1234567890abcdef\0",
            "# branch.head main\0",
            "# branch.upstream origin/main\0",
            "# branch.ab +2 -1\0",
            "1 MM N... 100644 100644 100644 aaa bbb src/lib.rs\0",
            "1 .D N... 100644 100644 000000 aaa bbb gone.txt\0",
            "2 R. N... 100644 100644 100644 aaa bbb R100 new name.txt\0old name.txt\0",
            "u UU N... 100644 100644 100644 100644 a b c clash.rs\0",
            "? notes/todo.md\0",
            "! target/\0",
        );
        let snap = parse_status(out);
        assert_eq!(snap.branch.as_deref(), Some("main"));
        assert_eq!(snap.head, "1234567");
        assert_eq!((snap.ahead, snap.behind), (2, 1));
        assert_eq!(snap.upstream.as_deref(), Some("origin/main"));
        assert_eq!(snap.count(ScmArea::Staged), 2);
        assert_eq!(snap.count(ScmArea::Changes), 2);
        assert_eq!(snap.count(ScmArea::Untracked), 1);
        assert_eq!(snap.count(ScmArea::Conflicts), 1);
        let renamed = snap
            .entries
            .iter()
            .find(|e| e.kind == ScmKind::Renamed)
            .map(|e| (e.path.as_str(), e.old_path.as_deref()));
        assert_eq!(renamed, Some(("new name.txt", Some("old name.txt"))));
        let clash = snap.entries.iter().find(|e| e.area == ScmArea::Conflicts);
        assert_eq!(clash.and_then(|e| e.conflict), Some("Both modified"));
    }

    #[test]
    fn numstat_handles_renames_and_binary_files() {
        let out = concat!(
            "3\t1\tsrc/a.rs\0",
            "-\t-\timg.png\0",
            "5\t0\t\0old.rs\0new.rs\0"
        );
        let counts = parse_numstat(out);
        assert_eq!(counts.get("src/a.rs"), Some(&(3, 1)));
        assert_eq!(counts.get("img.png"), None);
        assert_eq!(counts.get("new.rs"), Some(&(5, 0)));
    }

    #[test]
    fn name_status_lists_renames_with_both_paths() {
        let entries =
            parse_name_status("M\0a.rs\0R090\0old.rs\0new.rs\0A\0b.rs\0", &HashMap::new());
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[1].old_path.as_deref(), Some("old.rs"));
        assert_eq!(entries[1].path, "new.rs");
    }
}
