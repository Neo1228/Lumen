//! Rules about starting programs that the compiler cannot check, read from the source.
//!
//! What a confined command can write, Lumen does not run outside the sandbox unless the user has
//! trusted it. That holds only where every start goes through the function that sees to it, so
//! another way to start git, a sandbox helper or a tool of the project fails here.

#![allow(clippy::expect_used, reason = "test assertions")]

use std::path::{Path, PathBuf};

/// The functions all others go through, with the looks of their own at processes and the sandbox.
const STARTERS: [&str; 16] = [
    "crates/common/src/isolate/mod.rs",
    "crates/common/src/proc/detach.rs",
    "crates/common/src/proc/git_guard.rs",
    "crates/common/src/proc/git_guard/look.rs",
    "crates/common/src/proc/identity.rs",
    "crates/common/src/proc/launcher.rs",
    "crates/common/src/proc/login_env.rs",
    "crates/common/src/proc/mod.rs",
    "crates/common/src/proc/posix.rs",
    "crates/common/src/proc/shell_env.rs",
    "crates/common/src/proc/tree.rs",
    "crates/common/src/sandbox/handoff.rs",
    "crates/common/src/sandbox/linux.rs",
    "crates/common/src/sandbox/macos.rs",
    "crates/common/src/sandbox/tools.rs",
    "crates/common/src/sandbox/windows.rs",
];

/// `gh` and `glab`, which start git by themselves: each goes through `guard_tool`.
const FORGE_TOOLS: [&str; 3] = [
    "crates/lumen-integrations/src/forge/process.rs",
    "crates/lumen-integrations/src/links/mod.rs",
    "crates/lumen-share/src/destinations.rs",
];

/// Git without a repository of the project: a clone or `git init` into a new folder.
const NEW_FOLDERS: [&str; 5] = [
    "crates/lumen-share/src/skills/fetch.rs",
    "crates/lumen-state/src/skills/install.rs",
    "crates/lumen-state/src/workspaces/add_repo/worker.rs",
    "crates/lumen-state/src/workspaces/scene_workspace.rs",
    "crates/lumen-workspace/src/plugins/v2/install.rs",
];

/// What the editor starts over the files of a project ([`tools_of_the_editor_are_trusted_and_confined`]).
const TOOLS: [&str; 8] = [
    "crates/lumen-editor/src/debug.rs",
    "crates/lumen-editor/src/diagnostics.rs",
    "crates/lumen-editor/src/editor_tools/format.rs",
    "crates/lumen-editor/src/env_probe.rs",
    "crates/lumen-editor/src/lsp/servers.rs",
    "crates/lumen-editor/src/lsp/session/mod.rs",
    "crates/lumen-editor/src/mermaid.rs",
    "crates/lumen-editor/src/notebook_kernel.rs",
];

/// What the person chose, set up or allowed, and what runs as they would run it in a terminal: agents,
/// MCP servers, hooks, automations, plugins, other editors. These start git by themselves, as the
/// person's own commands; `docs/architecture/security.md` says so.
const OF_THE_PERSON: [&str; 25] = [
    "crates/lumen-agents/src/detect.rs",
    "crates/lumen-cli/src/cli/accounts.rs",
    "crates/lumen-orchestration/src/agent.rs",
    "crates/lumen-orchestration/src/check.rs",
    "crates/lumen-terminal/src/daemon/pipe.rs",
    "crates/lumen-terminal/src/terminal/integration.rs",
    "crates/lumen-workspace/src/automations/run.rs",
    "crates/lumen-workspace/src/hooks.rs",
    "crates/lumen-workspace/src/open_in.rs",
    "crates/lumen-workspace/src/plugins/v2/hostproc.rs",
    "crates/lumen-workspace/src/plugins/v2/process.rs",
    "crates/lumen-workspace/src/plugins/v2/sandbox.rs",
    "crates/provider/src/agentproto/acp.rs",
    "crates/provider/src/agentproto/acp/out_of_turn.rs",
    "crates/provider/src/agentproto/acp_host.rs",
    "crates/provider/src/agentproto/claude/turn.rs",
    "crates/provider/src/agentproto/codex.rs",
    "crates/provider/src/claude.rs",
    "crates/provider/src/codex.rs",
    "crates/provider/src/discovery.rs",
    "crates/provider/src/mcp/client.rs",
    "crates/provider/src/mcp/proxy/upstream_stdio.rs",
    "crates/provider/src/native/command_sandbox.rs",
    "crates/provider/src/native/shell.rs",
    "crates/provider/src/process.rs",
];

/// Fixed tools of the system and Lumen itself. None starts git or a program of the project.
const SYSTEM_TOOLS: [&str; 63] = [
    "apps/lumen/build.rs",
    "apps/lumen/src/main.rs",
    "crates/common/src/admin_policy/load.rs",
    "crates/common/src/admin_policy/mod.rs",
    "crates/common/src/secrets/native.rs",
    "crates/framework/src/startup_alert.rs",
    "crates/framework/src/window/vibrancy_windows.rs",
    "crates/lumen-agent-history/src/ratelimit.rs",
    "crates/lumen-agent-status/src/presence.rs",
    "crates/lumen-agents/src/launch.rs",
    "crates/lumen-bots/src/connector/imessage.rs",
    "crates/lumen-cli/src/cli/groups/artifacts.rs",
    "crates/lumen-cli/src/cli/groups/terminal.rs",
    "crates/lumen-cli/src/open.rs",
    "crates/lumen-cli/src/remote/stdio.rs",
    "crates/lumen-companion/src/mdns.rs",
    "crates/lumen-companion/src/tailscale.rs",
    "crates/lumen-companion/src/window_registry.rs",
    "crates/lumen-computer/src/backend.rs",
    "crates/lumen-computer/src/backend/apps.rs",
    "crates/lumen-computer/src/linux_live.rs",
    "crates/lumen-computer/src/windows_hotkey.rs",
    "crates/lumen-dictation/src/detect.rs",
    "crates/lumen-documents/src/work.rs",
    "crates/lumen-integrations/src/browser/clipboard.rs",
    "crates/lumen-integrations/src/browser/launch.rs",
    "crates/lumen-orchestration/src/model/config.rs",
    "crates/lumen-platform/src/desktop_notify.rs",
    "crates/lumen-platform/src/emulator/runner.rs",
    "crates/lumen-platform/src/notifier.rs",
    "crates/lumen-platform/src/os_ui.rs",
    "crates/lumen-platform/src/process.rs",
    "crates/lumen-platform/src/updater/install.rs",
    "crates/lumen-platform/src/url_scheme.rs",
    "crates/lumen-state/src/clipboard_image.rs",
    "crates/lumen-state/src/crash.rs",
    "crates/lumen-state/src/editor/media.rs",
    "crates/lumen-state/src/i18n/detect.rs",
    "crates/lumen-state/src/menus/file_ops.rs",
    "crates/lumen-state/src/os.rs",
    "crates/lumen-state/src/perf_notices.rs",
    "crates/lumen-state/src/platform/ipc_calls.rs",
    "crates/lumen-state/src/platform/ipc_calls/events.rs",
    "crates/lumen-state/src/remote_hosts/link.rs",
    "crates/lumen-state/src/remote_hosts/state.rs",
    "crates/lumen-state/src/status_bar.rs",
    "crates/lumen-state/src/viewer_ext/media.rs",
    "crates/lumen-state/src/viewer_ext/mod.rs",
    "crates/lumen-state/src/workspace_info.rs",
    "crates/lumen-state/src/workspaces/port_forward.rs",
    "crates/lumen-state/src/workspaces/ports.rs",
    "crates/lumen-terminal/src/daemon/client.rs",
    "crates/lumen-terminal/src/terminal/cwd.rs",
    "crates/lumen-terminal/src/terminal/shell.rs",
    "crates/lumen-workspace/src/automations/zone/mod.rs",
    "crates/lumen-workspace/src/build_cache.rs",
    "crates/lumen-workspace/src/clipboard_files.rs",
    "crates/lumen-workspace/src/command_binding.rs",
    "crates/lumen-workspace/src/file_trash.rs",
    "crates/lumen-workspace/src/ports.rs",
    "crates/lumen-workspace/src/quick/mod.rs",
    "crates/lumen-workspace/src/search/rg.rs",
    "crates/lumen-workspace/src/watch/native.rs",
];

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

/// Each file that starts a program was looked at and stands in one of the lists. A new one does
/// not, and somebody has to say which it is.
#[test]
fn every_place_that_starts_a_program_is_known() {
    let started = users(&[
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
    ]);
    let lists: [&[&str]; 6] = [
        &STARTERS,
        &FORGE_TOOLS,
        &NEW_FOLDERS,
        &TOOLS,
        &OF_THE_PERSON,
        &SYSTEM_TOOLS,
    ];
    let mut known: Vec<&str> = lists.concat();
    known.sort_unstable();
    assert_eq!(started, known);
    let guarded = users(&["guard_tool("]);
    for path in FORGE_TOOLS {
        assert!(guarded.contains(&path.to_owned()), "{path}");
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
