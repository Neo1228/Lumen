//! `/mcp trust|untrust|status` end to end through `State`, against the real trust store.

use std::fs;
use std::path::Path;

use super::support::*;
use crate::*;

fn note_texts(state: &State) -> Vec<String> {
    state
        .chats
        .sessions
        .iter()
        .flat_map(|session| session.messages.iter())
        .filter(|msg| msg.role == RoleKind::System)
        .map(|msg| msg.text.clone())
        .collect()
}

fn write_mcp(workspace: &Path, body: &str) {
    let dir = workspace.join(".lumen");
    let _ = fs::create_dir_all(&dir);
    fs::write(dir.join("mcp.json"), body).expect("write mcp.json");
}

const SERVERS: &str = r#"{"mcpServers":{"fixture":{"command":"fixture-mcp","args":["--stdio"]}}}"#;

#[test]
fn a_workspace_mcp_file_is_announced_once_then_trusted_then_untrusted() {
    let (mut state, dir) = fresh_state("mcp-trust");
    let workspace = dir.join("workspace");
    write_mcp(&workspace, SERVERS);

    // Opening the workspace announces the pending config once (status + note with the file).
    state.announce_pending_mcp();
    assert!(state.status().contains("/mcp trust"), "{}", state.status());
    let notes = note_texts(&state);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("fixture-mcp"), "{}", notes[0]);
    assert!(notes[0].contains("/mcp trust"), "{}", notes[0]);
    state.announce_pending_mcp();
    assert_eq!(note_texts(&state).len(), 1, "announced twice");

    // `status` shows it again on demand; `trust` records the exact bytes.
    state.handle_command("/mcp status");
    assert!(note_texts(&state).iter().any(|n| n.contains("fixture-mcp")));
    assert!(
        lumen_provider::pending_workspace_mcp_in(&state.host.data_dir, &state.ws.cwd).is_some()
    );
    state.handle_command("/mcp trust");
    assert!(
        note_texts(&state)
            .last()
            .is_some_and(|n| n.contains("Trusted the MCP servers")),
        "{:?}",
        note_texts(&state)
    );
    assert!(
        lumen_provider::pending_workspace_mcp_in(&state.host.data_dir, &state.ws.cwd).is_none()
    );
    let trusted = lumen_provider::pending_workspace_mcp_in(&state.host.data_dir, &state.ws.cwd);
    assert!(
        trusted.is_none(),
        "trusted config still pending: {trusted:?}"
    );

    // Withdrawing trust makes the same file pending again.
    state.handle_command("/mcp untrust");
    assert!(
        note_texts(&state)
            .last()
            .is_some_and(|n| n.contains("no longer trusted"))
    );
    assert!(
        lumen_provider::pending_workspace_mcp_in(&state.host.data_dir, &state.ws.cwd).is_some()
    );
    let summary = lumen_provider::mcp_config_summary(&state.ws.cwd);
    assert!(
        summary.contains("fixture") || summary.contains("mcpServers"),
        "{summary}"
    );
}

#[test]
fn an_edited_mcp_file_is_pending_again_and_bare_mcp_lists_it() {
    let (mut state, _dir) = fresh_state("mcp-change");
    write_mcp(&state.ws.cwd, SERVERS);
    state.announce_pending_mcp();
    state.handle_command("/mcp trust");
    assert!(
        lumen_provider::pending_workspace_mcp_in(&state.host.data_dir, &state.ws.cwd).is_none()
    );

    write_mcp(&state.ws.cwd, &SERVERS.replace("fixture-mcp", "other-mcp"));
    let pending = lumen_provider::pending_workspace_mcp_in(&state.host.data_dir, &state.ws.cwd)
        .expect("changed file is pending");
    assert!(pending.changed);
    state.ext.forget_mcp_announcement();
    state.announce_pending_mcp();
    let notes = note_texts(&state);
    assert!(
        notes.last().is_some_and(|n| n.contains("will not start")),
        "{notes:?}"
    );

    // The bare `/mcp` summary still works, and so does the usage line for an unknown subcommand.
    state.handle_command("/mcp");
    assert!(
        note_texts(&state)
            .last()
            .is_some_and(|n| n.starts_with("MCP servers:"))
    );
    state.handle_command("/mcp nope");
    assert!(
        note_texts(&state)
            .last()
            .is_some_and(|n| n.contains("Usage: /mcp [status|trust|untrust]"))
    );
}
