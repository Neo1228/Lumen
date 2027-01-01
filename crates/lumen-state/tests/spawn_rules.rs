//! Rules about starting programs that the compiler cannot check, read from the source.
//!
//! What a confined command can write, Lumen does not run outside the sandbox unless the user has
//! trusted it. That holds only where every start goes through the function that sees to it, so
//! another way to start git, a sandbox helper or a tool of the project fails here.

#![allow(clippy::expect_used, reason = "test assertions")]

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
    let end = lines
        .windows(2)
        .position(|pair| {
            pair[0].starts_with("#[cfg(")
                && pair[0].contains("test")
                && !pair[0].contains("feature")
                && pair[1].starts_with("mod ")
                && pair[1].ends_with('{')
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
            "crates/common/src/proc/mod.rs",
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
    ]);
    assert_eq!(by_name, ["crates/common/src/proc/mod.rs"]);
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
