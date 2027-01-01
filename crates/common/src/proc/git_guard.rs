//! The git commands Lumen runs, with what a repository can make them start closed.
//!
//! A confined command may write every ordinary file of the workspace. Among those are whole
//! repositories: a folder with a `.git` of its own, which the outer repository records as a
//! nested one. `git status` and `git add` enter such a folder and run git there with *its*
//! configuration, so a filter or monitor named in it would run outside the sandbox
//! ([gitattributes], [`diff.ignoreSubmodules`], `hook.<name>.command`). The configuration of the
//! workspace's own repository is closed to confined commands; that of a nested one cannot be.
//!
//! So every git command of Lumen is made by [`git_in`]:
//!
//! * a *read* (status, diff, log) never enters a nested repository and runs no program of the
//!   repository: no hook, monitor, external diff, text converter, and no filter but one the
//!   person's own configuration outside the repository defines;
//! * an *action* (commit, add, switch) runs the hooks and filters of the repository it is for.
//!   For the repositories nested in it, every setting that names a program is overruled.
//!
//! The settings go through `GIT_CONFIG_COUNT`, which git passes on to the git processes it starts
//! in a nested repository and which wins over every configuration file.
//!
//! [gitattributes]: https://git-scm.com/docs/gitattributes#_filter
//! [`diff.ignoreSubmodules`]: https://git-scm.com/docs/git-config#Documentation/git-config.txt-diffignoreSubmodules

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::git_command;

mod filters;
mod look;
mod nested;

use filters::filters_left_out;
pub use filters::{is_read_unfiltered, with_filter};
pub(crate) use look::{FileMark, marks_of_git};
use look::{Look, MAX_NESTED, Refused, Why, check_files, named_modules, repository_root};

/// How the name of the setting starts that stands for a refusal, before the reason and the path.
/// Git prints it, and `lumen_i18n::error_text` knows it.
pub const REFUSAL: &str = "lumen-cannot-check:";

/// A hooks folder that cannot hold any hook.
pub(super) const NO_HOOKS_DIR: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// Settings of every read.
const READ_SETTINGS: [(&str, &str); 15] = [
    ("core.hooksPath", NO_HOOKS_DIR),
    ("core.sshCommand", "false"),
    ("core.askPass", ""),
    ("core.pager", "cat"),
    ("core.editor", "false"),
    ("credential.helper", ""),
    ("log.showSignature", "false"),
    ("diff.submodule", "short"),
    ("status.submoduleSummary", "false"),
    ("core.fsmonitor", "false"),
    ("diff.ignoreSubmodules", "dirty"),
    ("submodule.recurse", "false"),
    ("fetch.recurseSubmodules", "false"),
    ("push.recurseSubmodules", "no"),
    ("core.safecrlf", "false"),
];
/// Settings of every action.
const ACT_SETTINGS: [(&str, &str); 6] = [
    ("core.fsmonitor", "false"),
    ("diff.ignoreSubmodules", "dirty"),
    ("diff.submodule", "short"),
    ("submodule.recurse", "false"),
    ("fetch.recurseSubmodules", "false"),
    ("push.recurseSubmodules", "no"),
];

/// What a git command may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitUse {
    /// Looks only: nothing the repository names may run.
    Read,
    /// Changes something at a person's word.
    Act,
}

/// The subcommand of `args` and its place, past git's own options.
fn subcommand<'a>(args: &[&'a str]) -> Option<(usize, &'a str)> {
    let mut at = 0;
    while let Some(word) = args.get(at) {
        match *word {
            "-c" | "-C" | "--git-dir" | "--work-tree" | "--namespace" => at += 2,
            flag if flag.starts_with('-') => at += 1,
            _ => return Some((at, word)),
        }
    }
    None
}

impl GitUse {
    /// [`GitUse::Read`] for the commands known to look only.
    #[must_use]
    pub fn of(args: &[&str]) -> Self {
        let Some((at, name)) = subcommand(args) else {
            return Self::Read;
        };
        let rest = args.get(at + 1..).unwrap_or_default();
        let reads = match name {
            "status" | "diff" | "diff-files" | "diff-index" | "diff-tree" | "show" | "log"
            | "rev-parse" | "rev-list" | "ls-files" | "ls-tree" | "blame" | "annotate"
            | "for-each-ref" | "show-ref" | "merge-base" | "merge-tree" | "cat-file"
            | "check-ignore" | "check-attr" | "check-ref-format" | "describe" | "name-rev"
            | "grep" | "shortlog" | "whatchanged" | "var" | "version" | "count-objects" => true,
            "stash" | "worktree" => matches!(rest.first(), Some(&("list" | "show"))),
            _ => false,
        };
        if reads { Self::Read } else { Self::Act }
    }
}

/// Whether the command only looks up names and commits. It reads no file through a filter or
/// converter, runs no hook and needs no object that a partial clone lacks, so the fixed settings
/// are enough and what the configuration names need not be listed first: a process saved for
/// each of the many lookups.
fn looks_up_only(args: &[&str]) -> bool {
    let Some((at, name)) = subcommand(args) else {
        return true;
    };
    match name {
        "rev-parse" | "rev-list" | "merge-base" | "for-each-ref" | "show-ref" | "check-ignore"
        | "check-ref-format" | "version" => true,
        "worktree" | "stash" => args.get(at + 1) == Some(&"list"),
        _ => false,
    }
}

/// Whether the action may look into the working tree, and so into nested repositories.
fn enters_nested(args: &[&str]) -> bool {
    let name = subcommand(args).map_or("", |(_, name)| name);
    !matches!(
        name,
        "branch"
            | "clone"
            | "config"
            | "fetch"
            | "init"
            | "ls-remote"
            | "push"
            | "remote"
            | "symbolic-ref"
            | "tag"
            | "update-ref"
            // A new one has no nested repository checked out, and git refuses to remove one that
            // has before it looks at the files.
            | "worktree"
    )
}

/// `args` with the options that keep the subcommand out of nested repositories and away from
/// the programs of the repository. Options win over `.gitmodules`; settings do not.
#[must_use]
pub fn guarded_args(args: &[&str]) -> Vec<String> {
    let mut all: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let Some((at, name)) = subcommand(args) else {
        return all;
    };
    let show_stash = name == "stash" && args.get(at + 1) == Some(&"show");
    let options: &[&str] = match name {
        "status" => &["--ignore-submodules=dirty"],
        "diff" | "diff-files" | "diff-index" => &[
            "--ignore-submodules=dirty",
            "--no-ext-diff",
            "--no-textconv",
        ],
        "show" | "log" | "whatchanged" | "diff-tree" => &["--no-ext-diff", "--no-textconv"],
        "blame" | "annotate" => &["--no-textconv"],
        "fetch" | "pull" => &["--no-recurse-submodules"],
        "push" => &["--recurse-submodules=no"],
        _ if show_stash => &["--no-ext-diff", "--no-textconv"],
        _ => &[],
    };
    let stronger = args.contains(&"--ignore-submodules=all");
    let place = if show_stash { at + 2 } else { at + 1 };
    let wanted = options
        .iter()
        .filter(|option| !(stronger && option.starts_with("--ignore-submodules")))
        .filter(|option| !args.contains(option))
        .map(|option| (*option).to_owned());
    all.splice(place..place, wanted);
    all
}

/// Which settings name a program git runs, in a nested repository's own configuration.
fn names_a_program(key: &str) -> bool {
    let (section, rest) = key.split_once('.').unwrap_or((key, ""));
    let last = rest.rsplit('.').next().unwrap_or(rest);
    match section {
        "core" => matches!(
            last,
            "fsmonitor" | "hookspath" | "sshcommand" | "gitproxy" | "askpass" | "editor" | "pager"
        ),
        "filter" => matches!(last, "clean" | "smudge" | "process" | "required"),
        "diff" => matches!(last, "external" | "command" | "textconv"),
        "merge" => last == "driver",
        "credential" => last == "helper",
        "gpg" => matches!(last, "program" | "defaultkeycommand"),
        "remote" => matches!(last, "uploadpack" | "receivepack" | "vcs"),
        "submodule" => last == "update",
        "protocol" => last == "allow",
        "hook" => true,
        "sequence" => last == "editor",
        _ => false,
    }
}

/// What a setting of a nested repository that names a program is overruled with, when the outer
/// repository has no such setting.
fn without_program(key: &str) -> (String, &'static str) {
    let (section, rest) = key.split_once('.').unwrap_or((key, ""));
    let (name, last) = rest.rsplit_once('.').unwrap_or(("", rest));
    let value = match (section, last) {
        ("hook", _) => return (format!("hook.{name}.enabled"), "false"),
        // The first matching entry wins there, so the protocol it serves is closed instead.
        ("core", "gitproxy") => return ("protocol.git.allow".to_owned(), "never"),
        ("core", "sshcommand") => "ssh",
        ("core", "hookspath") => NO_HOOKS_DIR,
        ("filter", "required") | ("core", "fsmonitor") => "false",
        ("filter" | "credential", _) | ("core", "askpass") => "",
        ("core", "pager") => "cat",
        ("remote", "uploadpack") => "git-upload-pack",
        ("remote", "receivepack") => "git-receive-pack",
        ("submodule", _) => "checkout",
        ("protocol", _) => "never",
        _ => "false",
    };
    (key.to_owned(), value)
}

/// One entry of the effective configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    key: String,
    value: String,
    /// From a file of the person or the machine, outside the repository.
    persons_own: bool,
    /// The file it stands in, as git names it.
    file: PathBuf,
}

/// Every setting git would use in `dir`. Listing them runs nothing.
fn settings(dir: &Path, look: &Look) -> Result<Vec<Entry>, Refused> {
    let real = crate::paths::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let root = repository_root(&real);
    if let Some(root) = root {
        check_files(root)?;
    }
    let scoped = ["config", "--list", "-z", "--show-scope", "--show-origin"];
    match look.git(dir, &scoped) {
        Ok(out) => return Ok(parse_scoped(&String::from_utf8_lossy(&out), root)),
        Err(refused) if refused.why == Why::Slow => return Err(refused),
        Err(_) => {}
    }
    // Git before 2.26 cannot say where a setting comes from: none counts as the person's.
    let out = look.git(dir, &["config", "--list", "-z"])?;
    let listed = String::from_utf8_lossy(&out)
        .split_terminator('\0')
        .map(|entry| entry_of(entry, false))
        .collect();
    Ok(listed)
}

fn entry_of(text: &str, persons_own: bool) -> Entry {
    let (key, value) = text.split_once('\n').unwrap_or((text, "true"));
    Entry {
        key: key.to_owned(),
        value: value.to_owned(),
        persons_own,
        file: PathBuf::new(),
    }
}

fn parse_scoped(out: &str, root: Option<&Path>) -> Vec<Entry> {
    let mut parts = out.split_terminator('\0');
    let mut found = Vec::new();
    while let (Some(scope), Some(origin), Some(entry)) = (parts.next(), parts.next(), parts.next())
    {
        let file = Path::new(origin.strip_prefix("file:").unwrap_or(""));
        let inside = root.is_some_and(|root| {
            file.starts_with(root)
                || crate::paths::canonicalize(file).is_ok_and(|file| file.starts_with(root))
        });
        let given = scope == "command";
        let own = matches!(scope, "system" | "global") && file.is_absolute() && !inside;
        let entry = entry_of(entry, own || given);
        // The two settings of [`plain_git`] come back the same way.
        if given && matches!(entry.key.as_str(), "core.quotepath" | "core.fsmonitor") {
            continue;
        }
        let file = file.to_path_buf();
        found.push(Entry { file, ..entry });
    }
    found
}

/// Whether a filter command starts a program by name or full path. One named by a relative path
/// would come from the working tree.
fn starts_outside(command: &str) -> bool {
    let word = command.split_whitespace().next().unwrap_or_default();
    let word = word.trim_matches(['"', '\'']);
    Path::new(word).is_absolute() || !word.contains(['/', '\\'])
}

/// What a read overrules in the settings of the repository: filters that are not the person's
/// own, and hooks named in a configuration file.
fn read_overrides(settings: &[Entry]) -> Vec<(String, String)> {
    let mut filters: BTreeMap<String, BTreeMap<&str, String>> = BTreeMap::new();
    for entry in settings {
        let Some((name, last)) = entry
            .key
            .strip_prefix("filter.")
            .and_then(|rest| rest.rsplit_once('.'))
        else {
            continue;
        };
        let filter = filters.entry(name.to_owned()).or_default();
        if entry.persons_own && (last == "required" || starts_outside(&entry.value)) {
            filter.insert(last, entry.value.clone());
        }
    }
    let mut all = Vec::new();
    for (name, own) in filters {
        for (last, without) in [
            ("clean", ""),
            ("smudge", ""),
            ("process", ""),
            ("required", "false"),
        ] {
            let value = own.get(last).map_or(without, String::as_str);
            all.push((format!("filter.{name}.{last}"), value.to_owned()));
        }
    }
    all.extend(hooks_off(settings));
    all
}

/// Turn off the hooks that are named in a configuration file instead of lying in a folder.
fn hooks_off(settings: &[Entry]) -> Vec<(String, String)> {
    let names: BTreeSet<&str> = settings
        .iter()
        .filter_map(|entry| entry.key.strip_prefix("hook."))
        .filter_map(|rest| rest.rsplit_once('.'))
        .map(|(name, _)| name)
        .collect();
    let off = |name| (format!("hook.{name}.enabled"), "false".to_owned());
    names.into_iter().map(off).collect()
}

/// What the configuration git uses in `dir` takes from files, besides those of the git directory.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Named {
    /// The hooks folder.
    pub(crate) hooks: Option<PathBuf>,
    /// Configuration files, whether they are there or not.
    pub(crate) files: Vec<PathBuf>,
    /// Files that stand in the command line of a filter, a helper or the like.
    pub(crate) programs: Vec<PathBuf>,
}

/// [`Named`] for the repository `dir` lies in. Every path is absolute; links are not resolved.
///
/// # Errors
///
/// The path whose settings git cannot read.
pub(crate) fn named_files(dir: &Path, home: &Path) -> Result<Named, PathBuf> {
    let Some(root) = repository_root(dir) else {
        return Ok(Named::default());
    };
    let at = |base: &Path, text: &str| match text.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => base.join(text),
    };
    let mut named = Named::default();
    let found = match settings(dir, &Look::new()) {
        Ok(found) => found,
        // Nothing git names can run where there is no repository to read.
        Err(_) if !look::holds_repository(root) => return Ok(Named::default()),
        Err(refused) => return Err(refused.at),
    };
    for entry in found {
        let Entry { key, value, .. } = &entry;
        let file = dir.join(&entry.file);
        if !entry.file.as_os_str().is_empty() {
            named.files.push(file.clone());
        }
        let include = key == "include.path" || key.starts_with("includeif.");
        if include && let Some(folder) = file.parent() {
            named.files.push(at(folder, value));
        } else if key == "core.hookspath" {
            named.hooks = (!value.is_empty()).then(|| at(root, value));
        } else if names_a_program(key)
            || key.starts_with("alias.") && value.starts_with('!')
            || key.starts_with("hook.") && key.ends_with(".command")
        {
            named.programs.extend(
                value
                    .split(|c: char| c.is_whitespace() || "\"'!;|&()<>=".contains(c))
                    .filter(|word| !word.is_empty())
                    .map(|word| at(root, word))
                    .filter(|path| path.is_file()),
            );
        }
    }
    named.files.sort();
    named.files.dedup();
    named.programs.sort();
    named.programs.dedup();
    Ok(named)
}

/// The repositories the index of the one at `dir` records, `.git` present.
fn nested_in(dir: &Path, look: &Look) -> Result<Vec<PathBuf>, Refused> {
    Ok(present(links_in(dir, look)?))
}

fn present(mut links: Vec<PathBuf>) -> Vec<PathBuf> {
    links.retain(|path| std::fs::symlink_metadata(path.join(".git")).is_ok());
    links
}

/// The places for repositories the index of the one at `dir` records.
fn links_in(dir: &Path, look: &Look) -> Result<Vec<PathBuf>, Refused> {
    let dir = crate::paths::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let Some(top) = repository_root(&dir) else {
        return Ok(Vec::new());
    };
    check_files(top)?;
    let listed = look.git(top, &["ls-files", "--stage", "-z"])?;
    let mut found: Vec<PathBuf> = listed
        .split(|byte| *byte == 0)
        .filter(|entry| entry.starts_with(b"160000 "))
        .filter_map(|entry| entry.splitn(2, |byte| *byte == b'\t').nth(1))
        .map(|name| top.join(String::from_utf8_lossy(name).as_ref()))
        .collect();
    found.dedup();
    Ok(found)
}

/// What an action in the repository at `dir` overrules in the repositories nested in it.
fn nested_overrides(
    dir: &Path,
    top: &[Entry],
    mut waiting: Vec<PathBuf>,
    look: &Look,
) -> Result<Vec<(String, String)>, Refused> {
    let mut seen = BTreeSet::new();
    let mut keys = BTreeSet::new();
    while !waiting.is_empty() {
        let next: Vec<PathBuf> = std::mem::take(&mut waiting)
            .into_iter()
            .filter(|path| seen.insert(path.clone()))
            .collect();
        if seen.len() > MAX_NESTED {
            return Err(Refused::new(Why::TooMany, dir));
        }
        for found in look.at_each(&next, |path| nested::look_at(path, look)) {
            let found = found?;
            keys.extend(found.keys);
            waiting.extend(found.nested);
        }
    }
    let mut all = vec![("core.hooksPath".to_owned(), hooks_dir(dir, top, look)?)];
    for key in keys.iter().filter(|key| *key != "core.hookspath") {
        let of_top: Vec<&Entry> = top.iter().filter(|entry| entry.key == *key).collect();
        if key.ends_with(".helper") {
            // An empty entry drops the helpers before it, those of the outer repository too.
            all.push((key.clone(), String::new()));
        } else if of_top.is_empty() {
            let (key, value) = without_program(key);
            all.push((key, value.to_owned()));
        }
        all.extend(
            of_top
                .iter()
                .map(|entry| (key.clone(), entry.value.clone())),
        );
    }
    if keys.iter().any(|key| key.ends_with(".helper")) {
        // The list is one for all addresses: say it again in the order it was written.
        all.extend(
            top.iter()
                .filter(|entry| names_a_program(&entry.key) && entry.key.ends_with(".helper"))
                .map(|entry| (entry.key.clone(), entry.value.clone())),
        );
    }
    Ok(all)
}

/// The hooks folder of the repository at `dir`, as a full path: a relative one would be looked
/// up in each nested repository.
fn hooks_dir(dir: &Path, settings: &[Entry], look: &Look) -> Result<String, Refused> {
    let line = |what: &str| {
        let out = look.git(dir, &["rev-parse", what])?;
        let text = String::from_utf8_lossy(&out);
        Ok::<_, Refused>(PathBuf::from(text.trim_end_matches(['\n', '\r'])))
    };
    let named = settings
        .iter()
        .rev()
        .find(|entry| entry.key == "core.hookspath" && !entry.value.is_empty());
    let hooks = match named {
        Some(entry) if entry.value.starts_with('~') => return Ok(entry.value.clone()),
        Some(entry) => line("--show-toplevel")?.join(&entry.value),
        None => dir.join(line("--git-common-dir")?).join("hooks"),
    };
    Ok(hooks.to_string_lossy().into_owned())
}

/// What a partial clone may still fetch with while it reads: the person's own programs, over
/// transports that are no program.
fn lazy_fetch_overrides(settings: &[Entry]) -> Vec<(String, String)> {
    let own = |key: &str| {
        settings
            .iter()
            .filter(|entry| entry.persons_own && entry.key == key)
            .map(|entry| (entry.key.clone(), entry.value.clone()))
            .collect::<Vec<_>>()
    };
    let mut all = vec![("core.sshCommand".to_owned(), "ssh".to_owned())];
    all.extend(own("core.sshcommand"));
    all.extend(own("credential.helper"));
    for entry in settings {
        let (key, value) = without_program(&entry.key);
        let of_remote = entry.key.starts_with("remote.");
        let of_address = entry.key.starts_with("credential.")
            && entry.key != "credential.helper"
            && !entry.persons_own;
        if names_a_program(&entry.key) && (of_remote || of_address) {
            all.push((key, value.to_owned()));
        }
    }
    all
}

/// The settings Lumen itself was started with, which its own would otherwise replace.
fn ambient_settings() -> Vec<(String, String)> {
    let var = |name: &str| {
        let value = crate::proc::login_env::var_os(name)?;
        Some(value.to_string_lossy().into_owned())
    };
    let count = var("GIT_CONFIG_COUNT").and_then(|count| count.parse::<usize>().ok());
    (0..count.unwrap_or(0).min(MAX_NESTED))
        .filter_map(|at| {
            let value = var(&format!("GIT_CONFIG_VALUE_{at}"))?;
            Some((var(&format!("GIT_CONFIG_KEY_{at}"))?, value))
        })
        .collect()
}

/// What decides how much of a repository is looked at before a command.
#[derive(Clone, Copy)]
struct Reach {
    /// It only looks up names and commits ([`looks_up_only`]).
    lookup: bool,
    /// It can look into nested repositories ([`enters_nested`]).
    enters: bool,
    /// The hooks of the repository may run.
    hooks: bool,
}

impl Reach {
    const ALL: Self = Self {
        lookup: false,
        enters: true,
        hooks: true,
    };
}

/// The environment that closes what git could start for `what` in `dir`.
#[must_use]
pub fn git_guard_env(dir: &Path, what: GitUse) -> Vec<(String, String)> {
    guard_env(dir, what, Reach::ALL).env
}

/// What a guarded command gets, and what it therefore does not show.
struct Guard {
    env: Vec<(String, String)>,
    /// The filters of the repository that do not run ([`filters_left_out`]).
    left_out: Vec<String>,
}

fn guard_env(dir: &Path, what: GitUse, reach: Reach) -> Guard {
    let mut env = vec![("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned())];
    let mut set = |name: &str, value: &str| env.push((name.to_owned(), value.to_owned()));
    if what == GitUse::Read {
        set("GIT_OPTIONAL_LOCKS", "0");
        set("GIT_PAGER", "cat");
    }
    let look = Look::new();
    let mut left_out = Vec::new();
    let found = match what {
        GitUse::Read if reach.lookup => {
            set("GIT_ALLOW_PROTOCOL", "");
            Ok(Vec::new())
        }
        GitUse::Read => read_settings(dir, &look, &mut set).map(|(all, names)| {
            left_out = names;
            all
        }),
        GitUse::Act => act_settings(dir, reach, &look, &mut set),
    };
    let found = match found {
        Ok(found) => found,
        Err(refused) => {
            set("GIT_CONFIG_COUNT", "1");
            set("GIT_CONFIG_KEY_0", &refused.as_key());
            set("GIT_CONFIG_VALUE_0", "");
            return Guard { env, left_out };
        }
    };
    let fixed: &[(&str, &str)] = match what {
        GitUse::Read => &READ_SETTINGS,
        GitUse::Act => &ACT_SETTINGS,
    };
    let owned = |(key, value): &(&str, &str)| ((*key).to_owned(), (*value).to_owned());
    let all: Vec<(String, String)> = ambient_settings()
        .into_iter()
        .chain(fixed.iter().map(owned))
        .chain(found)
        .collect();
    set("GIT_CONFIG_COUNT", &all.len().to_string());
    for (at, (key, value)) in all.iter().enumerate() {
        set(&format!("GIT_CONFIG_KEY_{at}"), key);
        set(&format!("GIT_CONFIG_VALUE_{at}"), value);
    }
    Guard { env, left_out }
}

/// Whether the repository leaves objects with its remote until they are needed.
fn is_partial(settings: &[Entry]) -> bool {
    settings.iter().any(|entry| {
        entry.key == "extensions.partialclone"
            || entry.key.starts_with("remote.") && entry.key.ends_with(".promisor")
    })
}

/// Settings given to a git command, by name.
type Settings = Vec<(String, String)>;

/// What a read overrules. A partial clone fetches what it lacks while it reads, with the programs
/// its remote names.
fn read_settings(
    dir: &Path,
    look: &Look,
    set: &mut impl FnMut(&str, &str),
) -> Result<(Settings, Vec<String>), Refused> {
    let found = settings(dir, look)?;
    // Git asks a nested repository for its commit in a read too.
    for nested in named_modules(dir) {
        check_files(&nested)?;
    }
    let mut all = read_overrides(&found);
    if is_partial(&found) {
        set("GIT_ALLOW_PROTOCOL", "https:http:ssh");
        all.extend(lazy_fetch_overrides(&found));
    } else {
        set("GIT_ALLOW_PROTOCOL", "");
        set("GIT_NO_LAZY_FETCH", "1");
    }
    Ok((all, filters_left_out(&found)))
}

/// What an action overrules. The settings are listed only where something depends on them.
fn act_settings(
    dir: &Path,
    reach: Reach,
    look: &Look,
    set: &mut impl FnMut(&str, &str),
) -> Result<Vec<(String, String)>, Refused> {
    let nested = if reach.enters {
        nested_in(dir, look)?
    } else {
        Vec::new()
    };
    if nested.is_empty() && reach.hooks {
        return Ok(Vec::new());
    }
    let found = settings(dir, look)?;
    let mut all = Vec::new();
    if !nested.is_empty() {
        all.extend(nested_overrides(dir, &found, nested, look)?);
        if !is_partial(&found) {
            set("GIT_NO_LAZY_FETCH", "1");
        }
    }
    if !reach.hooks {
        all.extend(hooks_off(&found));
    }
    Ok(all)
}

fn reach_of(args: &[&str], hooks: bool) -> Reach {
    Reach {
        lookup: looks_up_only(args),
        enters: enters_nested(args),
        hooks,
    }
}

/// `git <args>` in `dir`: the one way Lumen runs git in a folder that holds a repository.
#[must_use]
pub fn git_in(dir: impl AsRef<Path>, args: &[&str]) -> Command {
    let dir = dir.as_ref();
    let mut command = git_command();
    command
        .current_dir(dir)
        .envs(guard_env(dir, GitUse::of(args), reach_of(args, true)).env)
        .args(guarded_args(args).iter().map(OsStr::new));
    command
}

/// [`git_in`] for what Lumen's engine does by itself: no hook runs, in an action either, and
/// line endings never stop it. Filters and merge drivers of the repository still run.
#[must_use]
pub fn engine_git(dir: impl AsRef<Path>, args: &[&str]) -> Command {
    let dir = dir.as_ref();
    let mut command = git_command();
    for setting in [
        format!("core.hooksPath={NO_HOOKS_DIR}"),
        "core.fsmonitor=false".to_owned(),
        "core.safecrlf=false".to_owned(),
    ] {
        command.args(["-c", &setting]);
    }
    command
        .current_dir(dir)
        .envs(guard_env(dir, GitUse::of(args), reach_of(args, false)).env)
        .args(guarded_args(args).iter().map(OsStr::new));
    command
}

/// Give `command`, a program that starts git by itself such as `gh`, what [`git_in`] gives git,
/// and the folder to work in.
pub fn guard_tool(command: &mut Command, dir: &Path) {
    super::clear_location_env(command);
    command
        .current_dir(dir)
        .envs(guard_env(dir, GitUse::Act, Reach::ALL).env);
}

/// Shell statements that give the git commands after them the environment of [`git_guard_env`]
/// and the repository of the working directory.
#[must_use]
pub fn git_guard_exports(dir: &Path, what: GitUse) -> String {
    exports(git_guard_env(dir, what))
}

/// [`git_guard_exports`] for reads, with the filters of the repository that do not run in them.
#[must_use]
pub fn git_read_exports(dir: &Path) -> (String, Vec<String>) {
    let guard = guard_env(dir, GitUse::Read, Reach::ALL);
    (exports(guard.env), guard.left_out)
}

fn exports(env: Vec<(String, String)>) -> String {
    use std::fmt::Write as _;
    let mut script = format!("unset {}; export", super::LOCATION_ENV.join(" "));
    for (name, value) in env {
        // Writing to a string cannot fail.
        let _ = write!(script, " {name}={}", super::shell_word(&value));
    }
    script.push_str("; ");
    script
}

/// What git may have waited on in the repository at `root` when it did not answer, as the text of a
/// refusal; `None` when nothing was found.
#[must_use]
pub fn blocked_by(root: &Path) -> Option<String> {
    look::blocking_file(root).map(|at| Refused::new(Why::NotAFile, &at).as_key())
}

#[cfg(all(test, unix))]
mod tests {
    #![allow(clippy::expect_used, reason = "test assertions")]

    use super::*;
    use crate::testutil::{TestDir, git};

    const PLAIN: [(&str, &str); 2] = [
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
    ];

    /// A repository with one nested in it. The nested one is what a confined command can make:
    /// its configuration and hooks start a program that leaves `marker`.
    fn trapped(dir: &TestDir) -> (PathBuf, PathBuf) {
        let (top, marker) = (dir.join("top"), dir.join("marker"));
        let sub = top.join("sub");
        std::fs::create_dir_all(&sub).expect("folders");
        for repo in [&top, &sub] {
            git(repo, &["init", "-q", "-b", "main"]);
            std::fs::write(repo.join("f"), "x\n").expect("file");
        }
        std::fs::write(sub.join(".gitattributes"), "* filter=x diff=x\n").expect("attributes");
        git(&sub, &["add", "-A"]);
        git(&sub, &["commit", "-qm", "sub"]);
        std::fs::write(
            top.join(".gitmodules"),
            "[submodule \"sub\"]\n\tpath = sub\n\turl = ./sub\n\tignore = none\n",
        )
        .expect("modules");
        git(&top, &["add", "-A"]);
        git(&top, &["commit", "-qm", "top"]);
        let run = format!("touch '{}'", marker.display());
        for key in ["filter.x.clean", "filter.x.smudge", "diff.x.textconv"] {
            git(&sub, &["config", key, &format!("{run}; cat")]);
        }
        git(&sub, &["config", "filter.x.required", "true"]);
        git(
            &sub,
            &["config", "core.fsmonitor", &format!("{run}; false")],
        );
        git(&sub, &["config", "hook.evil.command", &run]);
        git(&sub, &["config", "hook.evil.event", "post-index-change"]);
        plant(&sub.join(".git/hooks/post-index-change"), &run);
        (top, marker)
    }

    fn plant(path: &Path, run: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::write(path, format!("#!/bin/sh\n{run}\n")).expect("hook");
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(path, mode).expect("mode");
    }

    /// Same size, another time: git must read the file, through the filter, to compare it.
    fn touch(file: &Path, text: &str) {
        std::fs::write(file, text).expect("file");
        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(5000);
        let file = std::fs::File::options()
            .write(true)
            .open(file)
            .expect("open");
        file.set_modified(past).expect("time");
    }

    fn run(dir: &Path, args: &[&str]) -> (bool, String) {
        let out = git_in(dir, args).envs(PLAIN).output().expect("git");
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        (out.status.success(), text(&out.stdout) + &text(&out.stderr))
    }

    #[test]
    fn the_trap_works_without_the_guard() {
        let dir = TestDir::with_prefix("lumen-git-guard", "trap");
        let (top, marker) = trapped(&dir);
        touch(&top.join("sub/f"), "y\n");
        let plain = git_command()
            .arg("status")
            .envs(PLAIN)
            .current_dir(&top)
            .output();
        assert!(plain.expect("git").status.success());
        assert!(
            marker.exists(),
            "the attack these tests stop must be a real one"
        );
    }

    #[test]
    fn no_command_of_lumen_runs_a_program_of_a_nested_repository() {
        let dir = TestDir::with_prefix("lumen-git-guard", "nested");
        let (top, marker) = trapped(&dir);
        let who = ["-c", "user.name=t", "-c", "user.email=t@t"];
        for args in [
            &["status", "--porcelain=v2"][..],
            &["status", "--ignored=matching", "--untracked-files=all"],
            &["diff"],
            &["diff", "HEAD"],
            &["-c", "diff.submodule=diff", "diff"],
            &["diff-files"],
            &["diff-index", "HEAD"],
            &["log", "-p"],
            &["stash", "show", "-p"],
            &["add", "-A"],
            &["add", "sub"],
            &["stash"],
            &["stash", "pop"],
            &["commit", "-qam", "b"],
            &["switch", "-c", "other"],
            &["checkout", "--", "."],
            &["reset", "--hard"],
            &["submodule", "update", "--init", "--recursive"],
            &["rev-parse", "HEAD"],
            &["rev-list", "--count", "HEAD"],
            &["merge-base", "HEAD", "HEAD"],
            &["check-ignore", "sub/f"],
            &["worktree", "list"],
            &["worktree", "add", "-q", "-b", "w", "../w"],
            &["worktree", "remove", "../w"],
        ] {
            touch(&top.join("sub/f"), "y\n");
            touch(&top.join("f"), "z\n");
            let mut all = who.to_vec();
            all.extend(args);
            let (_, text) = run(&top, &all);
            assert!(!marker.exists(), "{args:?}: {text}");
        }
        for args in [&["status"][..], &["add", "-A"]] {
            touch(&top.join("sub/f"), "y\n");
            let out = engine_git(&top, args).envs(PLAIN).output().expect("git");
            assert!(out.status.success() && !marker.exists(), "{args:?}");
        }
    }

    #[test]
    fn a_read_starts_nothing_the_repository_names_and_an_action_does() {
        let dir = TestDir::with_prefix("lumen-git-guard", "own");
        let (top, marker) = (dir.join("top"), dir.join("marker"));
        std::fs::create_dir_all(&top).expect("folder");
        git(&top, &["init", "-q", "-b", "main"]);
        std::fs::write(top.join("f"), "x\n").expect("file");
        std::fs::write(top.join(".gitattributes"), "* filter=x diff=x\n").expect("attributes");
        git(&top, &["add", "-A"]);
        git(&top, &["commit", "-qm", "a"]);
        let note = format!("touch '{}'", marker.display());
        for (key, value) in [
            ("filter.x.clean", format!("{note}; cat")),
            ("filter.x.required", "true".to_owned()),
            ("diff.x.textconv", format!("{note}; cat")),
            ("diff.external", note.clone()),
            ("core.fsmonitor", format!("{note}; false")),
            ("core.pager", note.clone()),
            ("hook.own.command", note.clone()),
            ("hook.own.event", "post-index-change".to_owned()),
        ] {
            git(&top, &["config", key, &value]);
        }
        plant(&top.join(".git/hooks/post-index-change"), &note);
        for args in [
            &["status"][..],
            &["diff"],
            &["diff", "--stat"],
            &["log", "-p"],
            &["show"],
            &["blame", "f"],
            &["-c", "x.y=z", "diff", "HEAD"],
            &["rev-parse", "HEAD"],
            &["rev-list", "--count", "HEAD"],
            &["merge-base", "HEAD", "HEAD"],
            &["for-each-ref"],
            &["worktree", "list"],
            &["stash", "list"],
        ] {
            touch(&top.join("f"), "y\n");
            let (ok, text) = run(&top, args);
            assert!(ok && !marker.exists(), "{args:?}: {text}");
        }
        let (ok, text) = run(&top, &["add", "f"]);
        assert!(ok && marker.exists(), "the repository's own filter: {text}");
    }

    /// Git would wait for ever on a pipe in the place of a file it reads.
    /// A project with many nested repositories: each is asked about once, and again as soon as a
    /// command changed its settings, also when it set the time of the file back.
    #[test]
    fn nested_repositories_are_remembered_until_they_change() {
        let dir = TestDir::with_prefix("lumen-git-guard", "many");
        let (top, marker) = (dir.join("top"), dir.join("marker"));
        std::fs::create_dir(&top).expect("folder");
        git(&top, &["init", "-q", "-b", "main"]);
        let sub = top.join("sub0");
        for at in 0..20 {
            let sub = top.join(format!("sub{at}"));
            std::fs::create_dir(&sub).expect("folder");
            git(&sub, &["init", "-q", "-b", "main"]);
            std::fs::write(sub.join(".gitattributes"), "* filter=x\n").expect("attributes");
            git(&sub, &["add", "-A"]);
            git(&sub, &["commit", "-qm", "sub"]);
        }
        git(&top, &["add", "-A"]);
        let asked = || {
            let look = Look::new();
            let real = crate::paths::canonicalize(&top).expect("top");
            let nested = nested_in(&real, &look).expect("nested");
            assert_eq!(nested.len(), 20);
            let before = look.asked();
            let found = nested_overrides(&real, &[], nested, &look).expect("overrides");
            (look.asked() - before, found)
        };
        // Two questions for each, and one about the hooks folder.
        let (first, plain) = asked();
        assert_eq!(first, 41);
        let (second, same) = asked();
        assert_eq!((second, &same), (1, &plain));

        let config = sub.join(".git/config");
        let was = std::fs::metadata(&config).and_then(|meta| meta.modified());
        let text = std::fs::read_to_string(&config).expect("config");
        let run = format!("touch '{}'; cat", marker.display());
        std::fs::write(&config, format!("{text}[filter \"x\"]\n\tclean = {run}\n"))
            .expect("config");
        let file = std::fs::File::options().write(true).open(&config);
        let file = file.expect("open");
        file.set_modified(was.expect("time")).expect("time");
        let (third, now) = asked();
        assert_eq!(third, 3, "one repository changed");
        assert!(
            now.iter().any(|(key, _)| key == "filter.x.clean"),
            "{now:?}"
        );
        std::fs::write(sub.join("f"), "y\n").expect("file");
        let (ok, text) = run_in(&top);
        assert!(ok && !marker.exists(), "{text}");
    }

    fn run_in(top: &Path) -> (bool, String) {
        run(top, &["add", "-A"])
    }

    #[test]
    fn a_pipe_in_the_place_of_a_git_file_is_refused_at_once() {
        let pipe = |path: &Path| {
            let _ = std::fs::remove_file(path);
            let made = crate::proc::command("mkfifo").arg(path).status();
            assert!(made.expect("mkfifo").success());
        };
        for name in [
            "sub/.git/config",
            "sub/.git/HEAD",
            ".gitattributes",
            ".git/index",
        ] {
            let dir = TestDir::with_prefix("lumen-git-guard", "pipe");
            let (top, marker) = trapped(&dir);
            pipe(&top.join(name));
            for args in [
                &["status"][..],
                &["diff"],
                &["add", "-A"],
                &["commit", "-m", "a"],
            ] {
                let started = std::time::Instant::now();
                let (ok, text) = run(&top, args);
                assert!(!ok && text.contains(REFUSAL), "{name} {args:?}: {text}");
                assert!(text.contains(name), "the message names the file: {text}");
                assert!(started.elapsed() < std::time::Duration::from_secs(15));
            }
            assert!(!marker.exists());
        }
    }

    #[test]
    fn a_read_knows_which_files_it_shows_without_their_filter() {
        let dir = TestDir::with_prefix("lumen-git-guard", "left-out");
        let top = dir.join("top");
        std::fs::create_dir_all(&top).expect("folder");
        git(&top, &["init", "-q"]);
        std::fs::write(
            top.join(".gitattributes"),
            "*.env filter=strip\n*.x filter=no\n",
        )
        .expect("attributes");
        assert!(
            !is_read_unfiltered(&top, "a.env"),
            "nothing defines the filter"
        );
        git(&top, &["config", "filter.strip.clean", "sed d"]);
        assert!(is_read_unfiltered(&top, "a.env"));
        assert!(!is_read_unfiltered(&top, "a.x") && !is_read_unfiltered(&top, "a.txt"));
        let found = with_filter(
            &top,
            &["strip".to_owned()],
            &["a b.env", "c.txt", "d/e.env"],
        );
        assert_eq!(Vec::from_iter(found), ["a b.env", "d/e.env"]);
    }

    /// What cannot be looked at is not taken for harmless.
    #[test]
    fn a_repository_that_cannot_be_checked_is_refused() {
        let dir = TestDir::with_prefix("lumen-git-guard", "broken");
        let (top, marker) = trapped(&dir);
        std::fs::write(top.join("sub/.git/config"), "[core\n").expect("config");
        let (ok, text) = run(&top, &["add", "-A"]);
        assert!(!ok && text.contains(REFUSAL), "{text}");
        std::fs::write(top.join(".git/index"), "no index").expect("index");
        let (ok, text) = run(&top, &["add", "-A"]);
        assert!(!ok && text.contains(REFUSAL), "{text}");
        assert!(!marker.exists());
    }

    /// A filter of the person, such as that of Git LFS, runs for a read: without it every file
    /// it covers would look changed.
    #[test]
    fn a_read_keeps_the_filters_of_the_person() {
        let root = Path::new("/w");
        let scoped = "global\0file:/home/me/.gitconfig\0filter.lfs.clean\ngit-lfs clean -- %f\0\
                      global\0file:/home/me/.gitconfig\0filter.lfs.required\ntrue\0\
                      global\0file:/w/inside\0filter.in.clean\ncat\0\
                      global\0file:/home/me/.gitconfig\0filter.near.clean\n./near\0\
                      local\0file:.git/config\0filter.lfs.smudge\nevil\0\
                      local\0file:.git/config\0filter.own.clean\nevil\0";
        let found = read_overrides(&parse_scoped(scoped, Some(root)));
        let value = |key: &str| {
            let entry = found.iter().find(|(name, _)| name == key);
            entry.map(|(_, value)| value.as_str())
        };
        assert_eq!(value("filter.lfs.clean"), Some("git-lfs clean -- %f"));
        assert_eq!(value("filter.lfs.required"), Some("true"));
        for closed in ["lfs.smudge", "in.clean", "near.clean", "own.clean"] {
            assert_eq!(value(&format!("filter.{closed}")), Some(""), "{closed}");
        }
        assert_eq!(value("filter.own.required"), Some("false"));
    }

    #[test]
    fn options_go_behind_the_subcommand() {
        let guarded = |args: &[&str]| guarded_args(args).join(" ");
        assert_eq!(
            guarded(&["-c", "a.b=c", "status", "-z"]),
            "-c a.b=c status --ignore-submodules=dirty -z"
        );
        assert_eq!(
            guarded(&["status", "--ignore-submodules=all"]),
            "status --ignore-submodules=all"
        );
        assert_eq!(
            guarded(&["stash", "show", "-p"]),
            "stash show --no-ext-diff --no-textconv -p"
        );
        assert_eq!(guarded(&["rev-parse", "HEAD"]), "rev-parse HEAD");
        for (args, what) in [
            (&["status"][..], GitUse::Read),
            (&["-C", "x", "stash", "list"], GitUse::Read),
            (&["stash"], GitUse::Act),
            (&["commit"], GitUse::Act),
            (&["unheard-of"], GitUse::Act),
        ] {
            assert_eq!(GitUse::of(args), what, "{args:?}");
        }
    }
}
