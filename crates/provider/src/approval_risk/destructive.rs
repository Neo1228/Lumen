//! What a command destroys besides files it deletes by name: databases, clusters, disks, what lies
//! outside the project. And the opposite question: whether it is one of the everyday commands
//! that read, build or test, so that a card need not say that Lumen does not know it.

use std::path::Path;

use super::lexer::{Command, lex};
use super::{MAX_DEPTH, is_assignment, skip_options, verb};

/// One program and its arguments, free of the words that only run it (`sudo`, `env`, `sh -c`).
pub(super) struct Call {
    name: String,
    args: Vec<String>,
    writes: Vec<String>,
    /// It runs on another machine, whose paths say nothing about this one.
    remote: bool,
}

impl Call {
    /// The call as a line of literal words.
    pub(super) fn line(&self) -> String {
        std::iter::once(&self.name)
            .chain(&self.args)
            .map(|word| format!("'{}'", word.replace('\'', "'\\''")))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Every call `script` makes, as far as its text shows them.
pub(super) fn calls(script: &str) -> Vec<Call> {
    let mut out = Vec::new();
    collect(script, 0, false, &mut out);
    out
}

fn collect(script: &str, depth: usize, remote: bool, out: &mut Vec<Call>) {
    if depth >= MAX_DEPTH {
        return;
    }
    for command in lex(script) {
        for inner in &command.substitutions {
            collect(inner, depth + 1, remote, out);
        }
        unwrap(&command, &command.words, depth, remote, out);
    }
}

fn unwrap(command: &Command, words: &[String], depth: usize, remote: bool, out: &mut Vec<Call>) {
    let mut words = words;
    while let Some((first, rest)) = words.split_first() {
        if is_assignment(first) {
            words = rest;
            continue;
        }
        let name = verb(first);
        let script_after = |flags: &[&str]| {
            rest.iter()
                .position(|word| flags.contains(&word.as_str()))
                .and_then(|at| rest.get(at + 1))
        };
        words = match name.as_str() {
            "sudo" | "doas" | "pkexec" => skip_options(
                rest,
                &[
                    "-u", "-g", "-p", "-C", "-D", "-R", "-T", "-U", "-h", "-r", "-t", "--user",
                    "--group",
                ],
            ),
            "su" => {
                if let Some(script) = script_after(&["-c", "--command"]) {
                    collect(script, depth + 1, remote, out);
                }
                return;
            }
            "env" if rest.iter().any(|word| word == "-S") => {
                let at = rest.iter().position(|word| word == "-S").unwrap_or(0);
                collect(&rest[at + 1..].join(" "), depth + 1, remote, out);
                return;
            }
            "env" => skip_options(rest, &["-u", "-C", "--unset", "--chdir"]),
            "xargs" => skip_options(rest, &["-n", "-I", "-P", "-L", "-d", "-s", "-E"]),
            "nice" | "ionice" => skip_options(rest, &["-n", "-c"]),
            "stdbuf" => skip_options(rest, &["-i", "-o", "-e"]),
            "timeout" => skip_options(rest, &["-s", "-k", "--signal", "--kill-after"])
                .get(1..)
                .unwrap_or_default(),
            "command" | "builtin" | "nohup" | "setsid" | "time" | "exec" | "then" | "do"
            | "else" | "elif" | "if" | "while" | "until" | "!" | "{" | "npx" | "bunx" | "pnpx"
            | "uvx" => skip_options(rest, &["-a", "-p", "--package"]),
            "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" => {
                let at = rest.iter().position(|word| {
                    word.starts_with('-') && !word.starts_with("--") && word.contains('c')
                });
                if let Some(script) = at.and_then(|at| skip_options(&rest[at..], &[]).first()) {
                    collect(script, depth + 1, remote, out);
                }
                return;
            }
            "eval" => {
                collect(&rest.join(" "), depth + 1, remote, out);
                return;
            }
            "ssh" => {
                let target = skip_options(rest, &["-i", "-p", "-o", "-l", "-L", "-R", "-J", "-F"]);
                let there = target.get(1..).unwrap_or_default().join(" ");
                collect(&there, depth + 1, true, out);
                return;
            }
            "find" => {
                for (at, _) in rest.iter().enumerate().filter(|(_, word)| {
                    matches!(word.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir")
                }) {
                    unwrap(command, &rest[at + 1..], depth, remote, out);
                }
                break;
            }
            _ => break,
        };
    }
    let (name, args) = words
        .split_first()
        .map_or_else(Default::default, |(first, rest)| {
            (verb(first), rest.to_vec())
        });
    out.push(Call {
        name,
        args,
        writes: command.writes.clone(),
        remote,
    });
}

/// Programs that read statements from their arguments or their input.
const DATABASES: &[&str] = &[
    "psql",
    "mysql",
    "mariadb",
    "sqlite3",
    "sqlcmd",
    "duckdb",
    "clickhouse-client",
    "cockroach",
    "usql",
    "bq",
    "mongosh",
    "mongo",
    "redis-cli",
    "valkey-cli",
];

/// Whether `script` has a database program remove or overwrite what the database holds. The
/// statements may stand in its arguments, in a here-document or before a pipe.
pub(super) fn drops_data(script: &str, calls: &[Call]) -> bool {
    let talks = calls.iter().any(|call| {
        DATABASES.contains(&call.name.as_str())
            || (matches!(
                call.name.as_str(),
                "docker" | "podman" | "kubectl" | "docker-compose" | "heroku" | "fly" | "flyctl"
            ) && call
                .args
                .iter()
                .any(|word| DATABASES.contains(&verb(word).as_str()) || word == "pg:psql"))
    });
    if !talks {
        return false;
    }
    let words: Vec<String> = script
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_uppercase)
        .collect();
    let has = |word: &str| words.iter().any(|one| one == word);
    let pair = |first: &str, second: &str| words.windows(2).any(|two| two == [first, second]);
    has("DROP")
        || has("TRUNCATE")
        || pair("DELETE", "FROM")
        || (has("UPDATE") && has("SET"))
        || pair("REPLACE", "INTO")
        || ["DROPDATABASE", "DELETEMANY", "DELETEONE", "REMOVE"]
            .iter()
            .any(|word| has(word))
        || ["FLUSHALL", "FLUSHDB", "DEL", "UNLINK"]
            .iter()
            .any(|word| has(word))
}

/// Whether the call removes something no copy of the project brings back.
pub(super) fn destroys(call: &Call) -> bool {
    let has = |words: &[&str]| call.args.iter().any(|arg| words.contains(&arg.as_str()));
    let starts = |prefix: &str| call.args.iter().any(|arg| arg.starts_with(prefix));
    match call.name.as_str() {
        "git" => git_destroys(&call.args),
        "rsync" => starts("--del") || has(&["--remove-source-files"]),
        "gh" | "glab" => has(&["delete"]),
        "kubectl" | "oc" | "helm" => has(&["delete", "uninstall"]),
        "terraform" | "tofu" | "terragrunt" | "pulumi" | "cdk" | "vagrant" => {
            has(&["destroy", "-destroy", "--destroy"])
        }
        "docker" | "podman" | "docker-compose" => {
            has(&["rm", "rmi", "prune"]) || (has(&["down"]) && has(&["-v", "--volumes", "--rmi"]))
        }
        "aws" => has(&["rm", "rb", "--delete"]) || starts("delete-") || starts("terminate-"),
        "gcloud" | "az" | "doctl" | "heroku" | "fly" | "flyctl" | "vercel" | "netlify"
        | "wrangler" => {
            has(&["delete", "destroy", "remove", "rm", "pg:reset"])
                || call.args.iter().any(|arg| arg.ends_with(":destroy"))
        }
        "gsutil" | "rclone" => has(&["rm", "rb", "delete", "purge", "sync"]),
        "npm" | "pnpm" | "yarn" => has(&["unpublish"]),
        "cargo" => has(&["yank"]),
        "mysqladmin" => has(&["drop"]),
        "dropdb" | "dropuser" | "wipefs" | "blkdiscard" | "truncate" | "lvremove" | "vgremove"
        | "pvremove" | "userdel" | "groupdel" => true,
        "zfs" | "zpool" | "tmutil" => has(&["destroy", "delete"]),
        "diskutil" => starts("erase") || starts("secureErase") || starts("partition"),
        "crontab" => has(&["-r"]),
        "rails" | "rake" => has(&["db:drop", "db:reset", "db:purge"]),
        "prisma" | "supabase" => has(&["reset", "--force-reset"]),
        _ => false,
    }
}

fn git_destroys(args: &[String]) -> bool {
    let args = skip_options(args, &["-C", "-c", "--git-dir", "--work-tree"]);
    let Some((verb, rest)) = args.split_first() else {
        return false;
    };
    let has = |words: &[&str]| rest.iter().any(|arg| words.contains(&arg.as_str()));
    match verb.as_str() {
        "branch" | "tag" | "update-ref" => has(&["-d", "-D", "--delete"]),
        "reflog" => has(&["expire", "delete"]),
        "gc" | "prune" => verb == "prune" || rest.iter().any(|arg| arg.starts_with("--prune")),
        "filter-branch" | "filter-repo" => true,
        "worktree" => has(&["remove"]) && has(&["-f", "--force"]),
        "switch" | "checkout" => has(&["--discard-changes", "--force", "-f"]),
        _ => false,
    }
}

/// Whether the call writes over, moves or edits a file outside `cwd`. Without `cwd` every path
/// that is not below the folder by its own words counts.
pub(super) fn overwrites_outside(call: &Call, cwd: Option<&Path>) -> bool {
    if call.remote {
        return false;
    }
    let outside = |path: &String| is_outside(path, cwd);
    if call.writes.iter().any(outside) {
        return true;
    }
    let plain: Vec<&String> = call
        .args
        .iter()
        .filter(|arg| !arg.starts_with('-'))
        .collect();
    let edits_in_place = call
        .args
        .iter()
        .any(|arg| arg.starts_with("--in-place") || (arg.starts_with("-i") && arg != "-ignore"));
    match call.name.as_str() {
        "mv" | "tee" => plain.into_iter().any(outside),
        "cp" | "install" | "ln" | "ditto" | "scp" | "rsync" => {
            plain.last().is_some_and(|last| outside(last))
                || call
                    .args
                    .iter()
                    .zip(call.args.iter().skip(1))
                    .any(|(flag, path)| flag == "-t" && outside(path))
        }
        "sed" | "perl" if edits_in_place => plain.into_iter().any(outside),
        _ => false,
    }
}

/// Read as text, not with the path rules of this system: a command line names `/etc/hosts` the
/// same way in a shell on Windows.
fn is_outside(path: &str, cwd: Option<&Path>) -> bool {
    const SCRATCH: [&str; 7] = [
        "/dev/",
        "/tmp/",
        "/private/tmp/",
        "/var/tmp/",
        "/var/folders/",
        "$TMPDIR",
        "${TMPDIR",
    ];
    let path = path.replace('\\', "/");
    let head = path.split('/').next().unwrap_or_default();
    let drive = head.len() == 2
        && head.ends_with(':')
        && head.starts_with(|c: char| c.is_ascii_alphabetic());
    // `>&2` leaves a number; `host:path` is another machine.
    if path.is_empty() || path.chars().all(|c| c.is_ascii_digit()) || (head.contains(':') && !drive)
    {
        return false;
    }
    let home = ["~", "$HOME", "${HOME}"]
        .iter()
        .find_map(|name| path.strip_prefix(name))
        .filter(|rest| rest.is_empty() || rest.starts_with('/'));
    let full = match (home, cwd) {
        (Some(rest), Some(_)) => match lumen_common::proc::login_env::var("HOME") {
            Ok(home) => format!("{}{rest}", home.replace('\\', "/")),
            Err(_) => return true,
        },
        (Some(_), None) => return true,
        (None, _) => path.clone(),
    };
    let rooted = drive || full.starts_with('/') || home.is_some();
    let Some(parts) = plain_parts(&full) else {
        // More `..` than folders leads out of a relative path's folder, and to `/` from a root.
        return true;
    };
    let plain = format!(
        "{}{}",
        if full.starts_with('/') { "/" } else { "" },
        parts.join("/")
    );
    if SCRATCH.iter().any(|start| plain.starts_with(start)) {
        return false;
    }
    rooted
        && cwd.is_none_or(|cwd| {
            let cwd = cwd.to_string_lossy().replace('\\', "/");
            let inside = plain_parts(&cwd).is_some_and(|folder| parts.starts_with(&folder));
            !inside
        })
}

/// The folders and the file of `path` with `.` and `..` taken out; `None` when it climbs past
/// its start.
fn plain_parts(path: &str) -> Option<Vec<&str>> {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(parts)
}

/// Whether every call only reads, builds or tests with a program Lumen knows.
pub(super) fn is_routine(script: &str) -> bool {
    let calls = calls(script);
    !calls.is_empty()
        && !script.contains(['`', '\n'])
        && !script.contains("$(")
        && calls.iter().all(|call| {
            !call.remote
                && call
                    .writes
                    .iter()
                    .all(|to| to == "/dev/null" || to.chars().all(|c| c.is_ascii_digit()))
                && is_known(&call.name, &call.args)
        })
}

fn is_known(name: &str, args: &[String]) -> bool {
    let has = |words: &[&str]| args.iter().any(|arg| words.contains(&arg.as_str()));
    let verb = args
        .iter()
        .find(|arg| !arg.starts_with(['-', '+']))
        .map_or("", String::as_str);
    let after = |word: &str| {
        args.iter()
            .skip_while(|arg| *arg != word)
            .nth(1)
            .map_or("", String::as_str)
    };
    let everyday = |target: &str| {
        let stem = target.split([':', '-']).next().unwrap_or_default();
        matches!(stem, "test" | "build" | "lint" | "check" | "typecheck")
    };
    if matches!(args, [only] if only == "--version" || only == "--help") {
        return true;
    }
    match name {
        "ls" | "pwd" | "cat" | "head" | "tail" | "grep" | "egrep" | "fgrep" | "rg" | "wc"
        | "cut" | "tr" | "file" | "stat" | "du" | "df" | "which" | "whoami" | "id" | "uname"
        | "echo" | "printf" | "true" | "false" | "test" | "[" | "diff" | "cmp" | "basename"
        | "dirname" | "realpath" | "readlink" | "jq" | "ps" | "sleep" | "cd" => true,
        "sort" | "tree" => !args
            .iter()
            .any(|arg| arg.starts_with("-o") || arg.starts_with("--o")),
        "find" => !args.iter().any(|arg| {
            ["-delete", "-exec", "-ok", "-fprint", "-fls"]
                .iter()
                .any(|flag| arg.starts_with(flag))
        }),
        "sed" => matches!(args, [quiet, script, ..]
            if quiet == "-n" && script.chars().all(|c| c.is_ascii_digit() || "$,;p ".contains(c))),
        "git" => {
            let args = skip_options(args, &["-C", "-c"]);
            let bare = |rest: &[String]| rest.iter().all(|arg| arg.starts_with('-'));
            !args.iter().any(|arg| arg.starts_with("--output"))
                && match args.split_first() {
                    Some((verb, rest)) => match verb.as_str() {
                        "status" | "diff" | "log" | "show" | "blame" | "rev-parse" | "ls-files"
                        | "grep" | "describe" | "shortlog" | "cat-file" | "merge-base" => true,
                        "branch" | "remote" | "tag" => bare(rest),
                        _ => false,
                    },
                    None => true,
                }
        }
        "cargo" => matches!(
            verb,
            "check" | "build" | "test" | "clippy" | "fmt" | "nextest" | "doc" | "tree" | "metadata"
        ),
        "go" => matches!(verb, "build" | "test" | "vet" | "list" | "version"),
        "npm" | "pnpm" | "yarn" | "bun" => {
            everyday(verb) || (verb == "run" && everyday(after("run")))
        }
        "swift" | "dotnet" | "gradle" | "gradlew" | "mvn" | "make" | "just" => everyday(verb),
        "pytest" | "tsc" | "eslint" | "jest" | "vitest" | "ruff" | "mypy" | "pyright" => {
            !has(&["--clear-cache", "--clearCache"])
        }
        _ => false,
    }
}
