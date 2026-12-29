//! Slow work reachable from a command or a task result (user hooks run shell commands) must run
//! off the UI thread: the call returns with the work still pending, and its outcome arrives on tick.

use std::fs;

use super::support::*;
use crate::*;

/// Hooks run in the platform shell (`sh`, or `cmd` on Windows).
const PARKED_HOOK: &str = if cfg!(windows) {
    "for /l %i in (0,0,1) do @if exist release exit 3"
} else {
    "while [ ! -e release ]; do sleep 0.01; done; exit 3"
};

/// A workspace with its own git directory so `git push` fails here and never reaches an
/// enclosing repository (the temp root may sit inside one).
fn isolate_git(state: &State) {
    let status = lumen_common::proc::command("git")
        .args(["init", "-q"])
        .current_dir(&state.ws.cwd)
        .status();
    assert!(status.is_ok_and(|status| status.success()), "git init");
}

fn write_hook(state: &State, event: &str) {
    fs::create_dir_all(state.ws.cwd.join(".lumen")).expect("hooks dir");
    fs::write(
        state.ws.cwd.join(".lumen/hooks.json"),
        serde_json::json!({ event: [{
            "command": PARKED_HOOK,
            // The default 3 s limit would kill the parked hook on a loaded machine, while the
            // test still waits for the other jobs before it releases it.
            "timeoutSeconds": CEILING.as_secs(),
        }] })
        .to_string(),
    )
    .expect("write hooks.json");
    trust_workspace_hooks(state, &state.ws.cwd);
}

/// `has_pending_io` alone is also true for a save or a git job, so ask about the hook itself.
fn hook_running(state: &State) -> bool {
    state
        .chat
        .approval
        .hooks_running
        .load(std::sync::atomic::Ordering::SeqCst)
        > 0
}

#[test]
fn worktree_checkpoint_hook_runs_off_the_ui_thread() {
    let (mut state, _dir) = fresh_state("uio-checkpoint");
    write_hook(&state, "on_worktree_checkpoint");
    state.handle_command("/worktree set --comment parked");
    assert!(
        state.has_pending_io() && hook_running(&state),
        "the hook must still be running when the command returns"
    );
    assert!(!state.status.starts_with("Hook failed"), "hook ran inline");
    release(&state.ws.cwd.clone());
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
        state.has_pending_io() && hook_running(&state),
        "the hook must still be running after the push result was applied"
    );
    release(&state.ws.cwd.clone());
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

const RECORD_HOOK: &str = if cfg!(windows) {
    // `set /p` writes its prompt without a line end; `more` copies standard input.
    "<nul set /p \"=%LUMEN_EVENT%\" > plugin-event.txt & more > plugin-payload.txt"
} else {
    "printf '%s' \"$LUMEN_EVENT\" > plugin-event.txt; cat > plugin-payload.txt"
};

#[test]
fn plugin_hooks_get_the_event_environment_and_the_json_payload() {
    let (mut state, _dir) = fresh_state("uio-plugin-env");
    state.ext.plugins = vec![plugin_declaring("on_turn_complete", RECORD_HOOK)];
    let id = state.chats.sessions[0].id.clone();
    let cwd = state.ws.cwd.clone();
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
