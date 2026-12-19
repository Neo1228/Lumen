//! Slow work reachable from a command or a task result (user hooks run shell commands) must run
//! off the UI thread: the call returns with the work still pending, and its outcome arrives on tick.

use std::fs;

use super::support::*;
use crate::*;

const PARKED_HOOK: &str = "while [ ! -e release ]; do sleep 0.01; done; exit 3";

/// A workspace with its own git directory so `git push` fails here and never reaches an
/// enclosing repository (the temp root may sit inside one).
fn isolate_git(state: &State) {
    let status = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&state.cwd)
        .status();
    assert!(status.is_ok_and(|status| status.success()), "git init");
}

fn write_hook(state: &State, event: &str) {
    fs::create_dir_all(state.cwd.join(".lumen")).expect("hooks dir");
    fs::write(
        state.cwd.join(".lumen/hooks.json"),
        format!(r#"{{"{event}":["{PARKED_HOOK}"]}}"#),
    )
    .expect("write hooks.json");
    trust_workspace_hooks(state, &state.cwd);
}

#[test]
fn worktree_checkpoint_hook_runs_off_the_ui_thread() {
    let (mut state, _dir) = fresh_state("uio-checkpoint");
    write_hook(&state, "on_worktree_checkpoint");
    state.handle_command("/worktree set --comment parked");
    assert!(
        state.has_pending_io(),
        "the hook must still be running when the command returns"
    );
    assert!(!state.status.starts_with("Hook failed"), "hook ran inline");
    release(&state.cwd.clone());
    assert!(wait_until(|| {
        state.tick();
        state.status.starts_with("Hook failed")
    }));
}

#[test]
fn failed_push_hook_runs_off_the_ui_thread() {
    let (mut state, _dir) = fresh_state("uio-push");
    isolate_git(&state);
    write_hook(&state, "on_git_output");
    state.handle_command("/git push");
    settle(&mut state);
    assert!(
        state.has_pending_io(),
        "the hook must still be running after the push result was applied"
    );
    release(&state.cwd.clone());
    assert!(wait_until(|| {
        state.tick();
        state.status.starts_with("Hook failed")
    }));
}

fn plugin_declaring(event: &str, command: &str) -> lumen_workspace::plugins::Plugin {
    lumen_workspace::plugins::Plugin {
        id: "recorder".into(),
        manifest: lumen_workspace::plugins::PluginManifest {
            name: "recorder".into(),
            version: "1".into(),
            description: String::new(),
            commands: Vec::new(),
            hooks: vec![(event.to_owned(), vec![command.to_owned()])],
            mcp: Vec::new(),
            permissions: Vec::new(),
        },
        dir: PathBuf::new(),
        trusted: true,
        enabled: true,
        source: String::new(),
        manifest_hash: String::new(),
        changed: false,
        v2: None,
    }
}

const RECORD_HOOK: &str =
    "printf '%s' \"$LUMEN_EVENT\" > plugin-event.txt; cat > plugin-payload.txt";

#[test]
fn plugin_hooks_get_the_event_environment_and_the_json_payload() {
    let (mut state, _dir) = fresh_state("uio-plugin-env");
    state.plugins = vec![plugin_declaring("on_turn_complete", RECORD_HOOK)];
    let id = state.sessions[0].id.clone();
    let cwd = state.cwd.clone();
    state.complete_attention_in(&id, &cwd, "Turn complete", "done", "turn");
    assert!(wait_until(|| {
        state.tick();
        !state.has_pending_io()
    }));
    assert_eq!(
        fs::read_to_string(cwd.join("plugin-event.txt")).unwrap_or_default(),
        "on_turn_complete"
    );
    let payload = fs::read_to_string(cwd.join("plugin-payload.txt")).unwrap_or_default();
    assert!(payload.contains("\"event\""), "{payload}");
}

#[test]
fn plugins_can_hook_git_output_and_worktree_checkpoints() {
    let (mut state, _dir) = fresh_state("uio-plugin-events");
    isolate_git(&state);
    state.plugins = vec![plugin_declaring("on_worktree_checkpoint", RECORD_HOOK)];
    state.handle_command("/worktree set --comment noted");
    assert!(wait_until(|| {
        state.tick();
        !state.has_pending_io()
    }));
    assert_eq!(
        fs::read_to_string(state.cwd.join("plugin-event.txt")).unwrap_or_default(),
        "on_worktree_checkpoint"
    );
    state.plugins = vec![plugin_declaring("on_git_output", RECORD_HOOK)];
    state.handle_command("/git push");
    settle(&mut state);
    assert!(wait_until(|| {
        state.tick();
        !state.has_pending_io()
    }));
    assert_eq!(
        fs::read_to_string(state.cwd.join("plugin-event.txt")).unwrap_or_default(),
        "on_git_output"
    );
}

#[test]
fn closing_the_split_dock_says_so() {
    let (mut state, _dir) = fresh_state("uio-split-off");
    state.handle_command("/split on");
    state.handle_command("/split off");
    assert_eq!(state.status, "Split terminal closed");
}

#[test]
fn project_status_without_a_project_explains_how_to_open_one() {
    let (mut state, _dir) = fresh_state("uio-project-status");
    state.handle_command("/projects status");
    assert_eq!(state.status, "No active project · /projects open <name>");
}

#[test]
fn send_prompt_text_is_chat_only_and_leaves_the_draft_alone() {
    let (mut state, _dir) = fresh_state("uio-send-prompt");
    state.draft = "typing".into();
    state.cursor = 3;
    // `!cmd` and `/cmd` are plain prompt text here, never the composer's routing.
    assert!(
        !state.send_prompt_text("!echo routed"),
        "no model: not sent"
    );
    assert!(state.tasks.is_empty(), "`!` must not start a shell command");
    assert!(!state.send_prompt_text("/new"), "no model: not sent");
    assert_eq!(state.sessions.len(), 1, "`/new` must not run");
    assert!(!state.send_prompt_text("   "));
    assert_eq!(state.draft, "typing");
    assert_eq!(state.cursor, 3);
    state.simulate_turn(None);
    assert!(!state.send_prompt_text("hello"));
    assert!(state.status.starts_with("Busy"), "{}", state.status);
}

#[test]
fn terminal_scroll_without_a_shell_does_nothing() {
    let (mut state, _dir) = fresh_state("uio-term-scroll");
    assert!(!state.terminal_scroll(5));
}

#[test]
fn lsp_diagnostics_command_prints_one_based_positions_and_named_severity() {
    let (mut state, _dir) = fresh_state("uio-lsp-diag");
    state.lsp_diagnostics = vec![lumen_editor::editor_tools::LspDiagnostic {
        path: "src/main.rs".into(),
        line: 1,
        character: 4,
        severity: 2,
        message: "fake warning".into(),
        ..Default::default()
    }];
    state.handle_command("/lsp diagnostics");
    assert_eq!(
        last_system_text(&state),
        "src/main.rs:2:5 warning fake warning"
    );
}
