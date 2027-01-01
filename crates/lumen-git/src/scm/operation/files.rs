//! The files of an unfinished operation, read without git.
//!
//! What is allowed is listed; anything else is a problem to tell the person about. The names and
//! their meaning are those of git's `sequencer.c`, `builtin/am.c`, `builtin/rebase.c` and
//! `bisect.c`.

use std::path::{Path, PathBuf};

use lumen_i18n::tr_with;

pub(super) const MERGE: &str = "Merge in progress";
pub(super) const REBASE: &str = "Rebase in progress";
pub(super) const CHERRY_PICK: &str = "Cherry-pick in progress";
pub(super) const REVERT: &str = "Revert in progress";
const BISECT: &str = "Bisect in progress";

/// Larger files of this kind are not written by git in any case a person can still judge.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// Lines shown of what an operation holds.
const SHOWN: usize = 6;
const SHOWN_CHARS: usize = 90;

/// Merge strategies that are part of git. For any other name git starts `git-merge-<name>`.
const STRATEGIES: [&str; 6] = ["ort", "recursive", "resolve", "octopus", "ours", "subtree"];

/// Options of those strategies; some take a value after `=`.
const STRATEGY_OPTIONS: [&str; 15] = [
    "ours",
    "theirs",
    "patience",
    "histogram",
    "diff-algorithm",
    "ignore-space-change",
    "ignore-all-space",
    "ignore-space-at-eol",
    "ignore-cr-at-eol",
    "renormalize",
    "no-renormalize",
    "no-renames",
    "find-renames",
    "rename-threshold",
    "subtree",
];

/// What a line of a rebase list may start with: every command of git but `exec`.
const REBASE_COMMANDS: [&str; 23] = [
    "pick",
    "p",
    "reword",
    "r",
    "edit",
    "e",
    "squash",
    "s",
    "fixup",
    "f",
    "drop",
    "d",
    "break",
    "b",
    "label",
    "l",
    "reset",
    "t",
    "merge",
    "m",
    "update-ref",
    "u",
    "noop",
];

const PICK_COMMANDS: [&str; 4] = ["pick", "p", "revert", "noop"];

/// Keys of `sequencer/opts` that hold a switch or a number.
const PLAIN_OPTIONS: [&str; 15] = [
    "no-commit",
    "edit",
    "allow-empty",
    "allow-empty-message",
    "drop-redundant-commits",
    "keep-redundant-commits",
    "signoff",
    "record-origin",
    "allow-ff",
    "mainline",
    "allow-rerere-auto",
    "default-msg-cleanup",
    "committer-date-is-author-date",
    "ignore-date",
    "commit-use-reference",
];

/// What git keeps in the folder of a rebase (`sequencer.c`, `builtin/rebase.c`). Another name is
/// not its own: older versions run a script from a folder `rewritten` there.
const REBASE_FILES: [&str; 38] = [
    "allow_rerere_autoupdate",
    "amend",
    "author-script",
    "autostash",
    "cdate_is_adate",
    "current-fixups",
    "done",
    "drop_redundant_commits",
    "dropped",
    "end",
    "git-rebase-todo",
    "git-rebase-todo.backup",
    "gpg_sign_opt",
    "head-name",
    "ignore_date",
    "interactive",
    "keep_redundant_commits",
    "message",
    "message-fixup",
    "message-squash",
    "msgnum",
    "no-reschedule-failed-exec",
    "onto",
    "orig-head",
    "patch",
    "quiet",
    "refs-to-delete",
    "reschedule-failed-exec",
    "rewritten-list",
    "rewritten-pending",
    "signoff",
    "squash-onto",
    "stopped-sha",
    "strategy",
    "strategy_opts",
    "trailer",
    "update-refs",
    "verbose",
];

/// The same for a rebase with patches (`builtin/am.c`), besides the numbered patches.
const APPLY_FILES: [&str; 32] = [
    "abort-safety",
    "amend",
    "apply-opt",
    "applying",
    "author-script",
    "autostash",
    "dirtyindex",
    "final-commit",
    "gpg_sign_opt",
    "head-name",
    "info",
    "keep",
    "last",
    "message-id",
    "messageid",
    "msg",
    "msg-clean",
    "next",
    "no-verify",
    "onto",
    "orig-head",
    "original-commit",
    "patch",
    "patch-merge-index",
    "quiet",
    "quoted-cr",
    "rebasing",
    "rewritten",
    "scissors",
    "sign",
    "threeway",
    "utf8",
];

const PICK_FILES: [&str; 5] = ["abort-safety", "head", "opts", "todo", "todo.backup"];

/// The git directory of a repository.
pub(super) struct Files {
    dir: PathBuf,
}

/// A file that is there but that Lumen does not read.
struct Unreadable;

impl Files {
    pub(super) fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
        }
    }

    fn has(&self, name: &str) -> bool {
        std::fs::symlink_metadata(self.dir.join(name)).is_ok()
    }

    /// The text of `name`, `None` when it is missing. A link, a pipe or a very large file is not
    /// opened.
    fn text(&self, name: &str) -> Result<Option<String>, Unreadable> {
        let path = self.dir.join(name);
        // A folder on the way that is a link leads to files nobody keeps closed.
        if let Some((folder, _)) = name.split_once('/') {
            match std::fs::symlink_metadata(self.dir.join(folder)) {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => return Err(Unreadable),
                Err(_) => return Ok(None),
            }
        }
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() && meta.len() <= MAX_BYTES => std::fs::read(&path)
                .map(|bytes| Some(String::from_utf8_lossy(&bytes).into_owned()))
                .map_err(|_err| Unreadable),
            Ok(_) => Err(Unreadable),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Unreadable),
        }
    }

    /// The text of `name` without its line end; empty when it is missing or not read.
    fn line(&self, name: &str) -> String {
        let text = self.text(name).ok().flatten().unwrap_or_default();
        text.trim().to_owned()
    }

    pub(super) fn label(&self) -> Option<&'static str> {
        let marker = [
            ("MERGE_HEAD", MERGE),
            ("rebase-merge", REBASE),
            ("rebase-apply", REBASE),
            ("CHERRY_PICK_HEAD", CHERRY_PICK),
            ("REVERT_HEAD", REVERT),
        ]
        .into_iter()
        .find(|(marker, _)| self.has(marker))
        .map(|(_, label)| label);
        // Between two commits of a series there is only the list.
        let listed = || {
            self.has("sequencer/todo").then(|| {
                let first = self.line("sequencer/todo");
                if first.starts_with("revert") {
                    REVERT
                } else {
                    CHERRY_PICK
                }
            })
        };
        let bisect = || {
            let there = self.has("BISECT_LOG") || self.has("BISECT_START");
            there.then_some(BISECT)
        };
        marker.or_else(listed).or_else(bisect)
    }

    /// What the operation started from, where its files say so.
    pub(super) fn start(&self, label: &str) -> Option<String> {
        let names: &[&str] = match label {
            REBASE => &["rebase-merge/orig-head", "rebase-apply/orig-head"],
            CHERRY_PICK | REVERT => &["sequencer/head"],
            BISECT => &["BISECT_START"],
            _ => &[],
        };
        let found = names.iter().map(|name| self.line(name));
        found.into_iter().find(|text| !text.is_empty())
    }
}

/// What the operation holds, one fact a line, for a person who wants to recognise it.
pub(super) fn summary_of(files: &Files, label: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut fact = |name: &str, file: &str| {
        for text in files.line(file).lines().take(2) {
            lines.push(format!("{name} {text}"));
        }
    };
    match label {
        MERGE => {
            fact("MERGE_HEAD", "MERGE_HEAD");
            fact("MERGE_MSG", "MERGE_MSG");
        }
        REBASE => {
            fact("onto", "rebase-merge/onto");
            fact("onto", "rebase-apply/onto");
            fact("strategy", "rebase-merge/strategy");
            fact("strategy_opts", "rebase-merge/strategy_opts");
        }
        CHERRY_PICK => fact("CHERRY_PICK_HEAD", "CHERRY_PICK_HEAD"),
        REVERT => fact("REVERT_HEAD", "REVERT_HEAD"),
        _ => {
            fact("BISECT_START", "BISECT_START");
            fact("BISECT_RUN", "BISECT_RUN");
        }
    }
    for list in ["rebase-merge/git-rebase-todo", "sequencer/todo"] {
        let text = files.text(list).ok().flatten().unwrap_or_default();
        lines.extend(steps(&text).map(str::to_owned));
    }
    let more = lines.len() > SHOWN;
    lines.truncate(SHOWN);
    let mut shown: Vec<String> = lines
        .iter()
        .map(|line| {
            let plain: String = line.chars().filter(|c| !c.is_control()).collect();
            plain.chars().take(SHOWN_CHARS).collect()
        })
        .collect();
    if more {
        shown.push("...".to_owned());
    }
    shown
}

/// The lines of a list that do something.
fn steps(list: &str) -> impl Iterator<Item = &str> {
    list.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

/// A value git would use as an object name.
fn is_commit(text: &str) -> bool {
    text.len() >= 4 && text.chars().all(|c| c.is_ascii_hexdigit())
}

/// Why git could start a program, or do something nobody can foresee, when it goes on with any of
/// the operations in the git directory. Each is looked at, whichever one the panel names.
///
/// Ending an operation runs no line of a list: then a command in it is no problem (`ending`).
pub(super) fn problem_of(files: &Files, ending: bool) -> Option<String> {
    let found = known_files(files)
        .and_then(|()| rebase_problem(files, ending))
        .and_then(|()| apply_problem(files))
        .and_then(|()| pick_problem(files))
        .and_then(|()| bisect_problem(files));
    found.err()
}

type Checked = Result<(), String>;

/// Refuse a folder of git's with something in it that git does not write.
fn known_files(files: &Files) -> Checked {
    for (folder, names) in [
        ("rebase-merge", &REBASE_FILES[..]),
        ("rebase-apply", &APPLY_FILES[..]),
        ("sequencer", &PICK_FILES[..]),
    ] {
        let Ok(entries) = std::fs::read_dir(files.dir.join(folder)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let patch = folder == "rebase-apply" && name.chars().all(|c| c.is_ascii_digit());
            let plain = entry.file_type().is_ok_and(|kind| kind.is_file());
            if !plain || !(patch || names.contains(&name.as_str())) {
                return Err(unknown(folder, &name));
            }
        }
    }
    Ok(())
}

/// The sentence about `value` in `file`.
fn unknown(file: &str, value: &str) -> String {
    let plain: String = value.chars().filter(|c| !c.is_control()).collect();
    let shown: String = plain.chars().take(SHOWN_CHARS).collect();
    tr_with("git.op.not_known", &[("file", &file), ("value", &shown)])
}

/// Check the text of `name`, if it is there.
fn each(files: &Files, name: &str, check: impl FnOnce(&str) -> Checked) -> Checked {
    match files.text(name) {
        Ok(Some(text)) => check(&text),
        Ok(None) => Ok(()),
        Err(Unreadable) => Err(tr_with("git.op.not_readable", &[("file", &name)])),
    }
}

fn commands(name: &str, list: &str, allowed: &[&str], ending: bool) -> Checked {
    let mut runs = Vec::new();
    for line in steps(list) {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if matches!(word, "exec" | "x") {
            runs.push(rest.trim());
        } else if !allowed.contains(&word) {
            return Err(unknown(name, line));
        }
    }
    if runs.is_empty() || ending {
        return Ok(());
    }
    Err(tr_with(
        "git.depth.rebase_runs",
        &[("commands", &runs.join("\n"))],
    ))
}

fn strategy(name: &str, value: &str) -> Checked {
    let value = value.trim();
    if value.is_empty() || STRATEGIES.contains(&value) {
        Ok(())
    } else {
        Err(unknown(name, value))
    }
}

/// Options as git writes them: each with two dashes, some in single quotes.
fn strategy_options(name: &str, value: &str) -> Checked {
    for word in value.split_whitespace() {
        let option = word.trim_matches('\'').trim_start_matches("--");
        let (key, number) = option.split_once('=').unwrap_or((option, ""));
        let plain = |c: char| c.is_alphanumeric() || "%._/-".contains(c);
        if !STRATEGY_OPTIONS.contains(&key) || !number.chars().all(plain) {
            return Err(unknown(name, word));
        }
    }
    Ok(())
}

/// The key a commit is signed with. The program that signs comes from the configuration.
fn signing_key(name: &str, value: &str) -> Checked {
    let value = value.trim();
    let key = value.strip_prefix("-S").unwrap_or(value);
    if key.starts_with('-') || key.chars().any(char::is_control) {
        return Err(unknown(name, value));
    }
    Ok(())
}

fn commit(name: &str, value: &str) -> Checked {
    let value = value.trim();
    if value.is_empty() || is_commit(value) {
        Ok(())
    } else {
        Err(unknown(name, value))
    }
}

fn rebase_problem(files: &Files, ending: bool) -> Checked {
    if files.has("rebase-merge") && files.text("rebase-merge/head-name").is_err() {
        return Err(tr_with("git.op.not_readable", &[("file", &"rebase-merge")]));
    }
    let list = "rebase-merge/git-rebase-todo";
    each(files, list, |text| {
        commands(list, text, &REBASE_COMMANDS, ending)
    })?;
    let name = "rebase-merge/strategy";
    each(files, name, |text| strategy(name, text))?;
    let name = "rebase-merge/strategy_opts";
    each(files, name, |text| strategy_options(name, text))?;
    let name = "rebase-merge/gpg_sign_opt";
    each(files, name, |text| signing_key(name, text))?;
    for name in [
        "rebase-merge/onto",
        "rebase-merge/orig-head",
        "rebase-merge/autostash",
        "rebase-merge/squash-onto",
    ] {
        each(files, name, |text| commit(name, text))?;
    }
    let name = "rebase-merge/head-name";
    each(files, name, |text| branch(name, text))
}

/// The branch an operation moves at its end.
fn branch(name: &str, value: &str) -> Checked {
    let value = value.trim();
    let plain = value.starts_with("refs/heads/") && !value.contains(char::is_whitespace);
    if value.is_empty() || value == "detached HEAD" || plain {
        Ok(())
    } else {
        Err(unknown(name, value))
    }
}

/// The older way to rebase, with patches.
fn apply_problem(files: &Files) -> Checked {
    let name = "rebase-apply/apply-opt";
    each(files, name, |text| {
        for word in text.split_whitespace().map(|word| word.trim_matches('\'')) {
            let known = word.is_empty()
                || ["--ignore-space-change", "--ignore-whitespace"].contains(&word)
                || word.starts_with("--whitespace=")
                || ["-C", "-p"].iter().any(|flag| {
                    word.strip_prefix(flag)
                        .is_some_and(|number| number.chars().all(|c| c.is_ascii_digit()))
                });
            if !known {
                return Err(unknown(name, word));
            }
        }
        Ok(())
    })?;
    let name = "rebase-apply/gpg_sign_opt";
    each(files, name, |text| signing_key(name, text))?;
    for name in [
        "rebase-apply/onto",
        "rebase-apply/orig-head",
        "rebase-apply/autostash",
    ] {
        each(files, name, |text| commit(name, text))?;
    }
    let name = "rebase-apply/head-name";
    each(files, name, |text| branch(name, text))
}

/// A series of cherry-picks or reverts.
fn pick_problem(files: &Files) -> Checked {
    let list = "sequencer/todo";
    each(files, list, |text| {
        commands(list, text, &PICK_COMMANDS, false)
    })?;
    for name in ["sequencer/head", "sequencer/abort-safety"] {
        each(files, name, |text| commit(name, text))?;
    }
    let name = "sequencer/opts";
    each(files, name, |text| {
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line == "[options]" {
                continue;
            }
            let (key, value) = line.split_once('=').unwrap_or((line, "true"));
            let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
            let value = value.trim_matches('"');
            match key.as_str() {
                "strategy" => strategy(name, value)?,
                "strategy-option" => strategy_options(name, value)?,
                "gpg-sign" => signing_key(name, value)?,
                key if PLAIN_OPTIONS.contains(&key)
                    && value.chars().all(|c| c.is_ascii_alphanumeric()) => {}
                _ => return Err(unknown(name, line)),
            }
        }
        Ok(())
    })
}

/// Ending a bisect switches back to where it started, which git passes on as an argument.
fn bisect_problem(files: &Files) -> Checked {
    let name = "BISECT_START";
    each(files, name, |text| {
        let value = text.trim();
        let plain = |c: char| !c.is_whitespace() && !c.is_control();
        if value.starts_with('-') || !value.chars().all(plain) {
            return Err(unknown(name, value));
        }
        Ok(())
    })
}
