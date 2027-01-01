//! Rules about starting programs that the compiler cannot check, read from the source.
//!
//! What a confined command can write, Lumen does not run outside the sandbox unless the user has
//! trusted it. That holds only where every start goes through the function that sees to it, so
//! another way to start git, a sandbox helper or a tool of the project fails here.

#![allow(clippy::expect_used, clippy::panic, reason = "test assertions")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Every Rust file of the product with its text up to the first test module.
fn sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut open: Vec<PathBuf> = vec![root.join("crates"), root.join("apps")];
    let mut found = Vec::new();
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(&folder).expect("folder").flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if !matches!(name.as_str(), "tests" | "target" | "benches" | "examples") {
                    open.push(path);
                }
                continue;
            }
            let test = name.contains("test") || !name.ends_with(".rs");
            if test {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("source");
            let relative = path.strip_prefix(&root).expect("below the root");
            let relative = relative.to_string_lossy().replace('\\', "/");
            found.push((relative, product_part(&text)));
        }
    }
    assert!(found.len() > 500, "the source was not found");
    found
}

/// `text` up to its first test module.
fn product_part(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let end = (0..lines.len())
        .find(|at| {
            let gate = lines[*at];
            let gated = gate.starts_with("#[cfg(") && gate.contains("test");
            let item = lines[at + 1..].iter().find(|line| !line.starts_with("#["));
            let module = item.is_some_and(|line| line.starts_with("mod ") && line.ends_with('{'));
            gated && !gate.contains("feature") && module
        })
        .unwrap_or(lines.len());
    lines[..end].join("\n")
}

/// The files with a line of code that holds one of `words`.
fn users(words: &[&str]) -> Vec<String> {
    let mut files: Vec<String> = sources()
        .into_iter()
        .filter(|(_, text)| {
            text.lines()
                .map(str::trim_start)
                .filter(|line| !line.starts_with("//"))
                .any(|line| words.iter().any(|word| line.contains(word)))
        })
        .map(|(path, _)| path)
        .collect();
    files.sort();
    files
}

/// `git_in` and `engine_git` keep git from running what a nested repository names. Plain
/// `git_command` is for folders without a repository of the project: a clone into a new folder.
#[test]
fn git_is_started_by_the_guarded_functions_only() {
    let plain = users(&["git_command()", "proc::git_command("]);
    assert_eq!(
        plain,
        [
            "crates/common/src/proc/git_guard.rs",
            "crates/common/src/proc/git_guard/look.rs",
            "crates/common/src/proc/mod.rs",
            // In the sandbox, to run the filter of a repository there.
            "crates/common/src/sandbox/filtered.rs",
            "crates/lumen-share/src/skills/fetch.rs",
            "crates/lumen-state/src/skills/install.rs",
            "crates/lumen-state/src/workspaces/add_repo/worker.rs",
            "crates/lumen-state/src/workspaces/scene_workspace.rs",
            "crates/lumen-workspace/src/plugins/v2/install.rs",
        ],
        "use `git_in` for a folder that holds a repository"
    );
    let by_name = users(&[
        "Command::new(\"git\")",
        "proc::command(\"git\")",
        "resolve_program(\"git\")",
        "script_command(\"git ",
        "run_bounded(\"git\"",
        "run_cli(\"git\"",
        "program(\"git\")",
    ]);
    assert_eq!(by_name, ["crates/common/src/proc/mod.rs"]);
}

/// What starts a program, or hands its name to something that does.
const STARTS: [&str; 15] = [
    "proc::command(",
    "git_command()",
    "::agent_command(",
    "script_command(",
    "proc::shell_command(",
    "agent_shell_command(",
    "system_command(",
    "powershell(",
    "confined_command(",
    "Command::new(",
    "run_bounded(",
    "run_cli(",
    "run_program(",
    "stdout_of(",
    "host::program(",
];

/// The program a line starts, `-` when the name is not fixed there.
fn program_of(line: &str, next: &str) -> Option<String> {
    if line.starts_with("//") || line.contains("fn ") {
        return None;
    }
    let found = STARTS
        .iter()
        .filter_map(|word| Some((line.find(word)?, *word)));
    let (at, word) = found.min_by_key(|(at, word)| (*at, std::cmp::Reverse(word.len())))?;
    let rest = &line[at + word.len()..];
    let rest = if rest.is_empty() { next } else { rest };
    let named = rest.strip_prefix('"').and_then(|name| name.split_once('"'));
    let name = named.map(|(name, _)| name.split(' ').next().unwrap_or_default());
    let fixed = if word == "git_command()" { "git" } else { "-" };
    Some(name.unwrap_or(fixed).to_owned())
}

/// Each place that starts a program was looked at and stands in `spawn_sites.tsv`, with the
/// program and how often. Another one does not, and somebody has to say which kind it is.
#[test]
fn every_place_that_starts_a_program_is_known() {
    let mut started: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (path, text) in sources() {
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        for (at, line) in lines.iter().enumerate() {
            let next = lines.get(at + 1).copied().unwrap_or_default();
            if let Some(program) = program_of(line, next) {
                *started.entry((path.clone(), program)).or_default() += 1;
            }
        }
    }
    let mut known = BTreeMap::new();
    let mut forge = Vec::new();
    for row in include_str!("spawn_sites.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = row.split('\t').collect();
        let [path, program, kind, count] = parts.as_slice() else {
            panic!("{row}");
        };
        let kinds = [
            "starter",
            "forge",
            "new-folder",
            "editor-tool",
            "person",
            "system",
        ];
        assert!(kinds.contains(kind), "{row}");
        if *kind == "forge" {
            forge.push((*path).to_owned());
        }
        let count: usize = count.parse().expect("a number");
        known.insert(((*path).to_owned(), (*program).to_owned()), count);
    }
    assert_eq!(started, known);
    // `gh` and `glab` start git: each place guards them or hands them to the one that does.
    let guarded = users(&["guard_tool(", "run_bounded(", "run_cli("]);
    for path in forge {
        assert!(guarded.contains(&path), "{path}");
    }
}

/// Every runner that takes the name of a program is given none of git's.
#[test]
fn no_runner_is_given_git_by_name() {
    for (path, text) in sources() {
        let plain: String = text.split_whitespace().collect();
        for runner in [
            "run_bounded(",
            "run_cli(",
            "run_program(",
            "stdout_of(",
            "host::program(",
        ] {
            let call = format!("{runner}\"git\"");
            assert!(!plain.contains(&call), "{path}: {call}");
        }
    }
}

/// A shell line with git in it takes its environment from `git_guard_exports`.
#[test]
fn shell_lines_with_git_are_guarded() {
    for path in users(&["run_posix_bounded(", "run_posix_cancellable("]) {
        if path == "crates/common/src/proc/posix.rs" {
            continue;
        }
        let guarded = users(&["git_guard_exports(", "git_line(", "guarded_line("]);
        assert!(guarded.contains(&path), "{path}");
    }
}

/// Whoever wraps a command for the sandbox hands its variables to the inside before the start.
#[test]
fn every_confined_command_is_completed() {
    let completed = users(&[".complete("]);
    for path in users(&[
        "sandbox::confined(",
        "command_sandbox::confined(",
        "sandbox::confine(",
    ]) {
        // It hands on what it wrapped, with the hold, to the callers looked at here.
        if path == "crates/provider/src/native/command_sandbox.rs" {
            continue;
        }
        assert!(completed.contains(&path), "{path}");
    }
}

/// What the editor starts over the files of a project goes through `Tools`.
#[test]
fn tools_of_the_editor_are_trusted_and_confined() {
    let prepared = users(&["tools.prepare("]);
    for file in [
        "diagnostics.rs",
        "editor_tools/format.rs",
        "lsp/session/mod.rs",
    ] {
        let path = format!("crates/lumen-editor/src/{file}");
        assert!(prepared.contains(&path), "{path}");
    }
    let starts = users(&["proc::command("]);
    let editor: Vec<&String> = starts
        .iter()
        .filter(|path| path.starts_with("crates/lumen-editor/") && !prepared.contains(path))
        .collect();
    assert_eq!(
        editor,
        [
            // Started by the user, after `State::tool_may_start` for one that lies in the project.
            "crates/lumen-editor/src/debug.rs",
            // Of the tests only.
            "crates/lumen-editor/src/env_probe.rs",
            // `--version` of a server outside the project.
            "crates/lumen-editor/src/lsp/servers.rs",
            // From the search path, never from the project.
            "crates/lumen-editor/src/mermaid.rs",
            "crates/lumen-editor/src/notebook_kernel.rs",
        ]
    );
}
