//! Per-workspace session snapshots: tabs, editor buffers and inspector tab survive switching
//! workspaces and a restart.

use super::support::*;
use crate::approvals::Owner;
use crate::approvals::PendingApproval;
use crate::git::InspectorTab;
use crate::workspaces::AgentMarkState;
use crate::*;
use lumen_core::session::Msg;
use lumen_core::tabs::TabKind;
use std::fs;

fn has_editor(state: &State, path: &str) -> bool {
    state
        .tabs()
        .tabs
        .iter()
        .any(|tab| matches!(tab, TabKind::Editor(open) if open == path))
}

#[test]
fn switching_workspaces_saves_and_restores_each_tabs_buffers_and_inspector_tab() {
    let dir = fresh_dir("ws-sessions-switch");
    let data = dir.join("data");
    let alpha = dir.join("alpha");
    let beta = dir.join("beta");
    fs::create_dir_all(&alpha).unwrap();
    fs::create_dir_all(&beta).unwrap();
    fs::write(alpha.join("a.txt"), "alpha file\n").unwrap();
    fs::write(beta.join("b.txt"), "beta file\n").unwrap();

    let mut state = State::new_with_data_dir(data.clone());
    state.models.provider = "missing-provider".into();
    state.models.model = "missing-model".into();
    state.set_workspace(&alpha);
    state.open_file("a.txt");
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path == "a.txt")
    });
    assert!(has_editor(&state, "a.txt"), "alpha tab open");
    state.set_inspector_tab(InspectorTab::Notes);
    assert_eq!(state.scm.tab, InspectorTab::Notes);

    // Beta starts with a fresh session tab: alpha's editor tab does not leak across.
    state.set_workspace(&beta);
    assert!(state.preview.viewer.is_none());
    assert!(!has_editor(&state, "a.txt"));
    state.open_file("b.txt");
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path == "b.txt")
    });
    assert!(has_editor(&state, "b.txt"));

    // Back to alpha: its tab, viewer and inspector tab return.
    state.set_workspace(&alpha);
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path == "a.txt")
    });
    assert!(has_editor(&state, "a.txt"));
    assert!(!has_editor(&state, "b.txt"));
    assert_eq!(
        state.scm.tab,
        InspectorTab::Notes,
        "alpha's inspector tab was saved"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_sessions_and_checks_tabs_take_the_panel_and_give_it_back() {
    let dir = fresh_dir("inspector-tabs");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_inspector_tab(InspectorTab::Agents);
    assert_eq!(state.inspector_tab(), InspectorTab::Agents);
    assert_eq!(
        InspectorTab::parse(InspectorTab::Agents.key()),
        Some(InspectorTab::Agents)
    );
    state.open_forge_checks("feature/x");
    assert!(state.forge_checks().open);
    state.set_inspector_tab(InspectorTab::Files);
    assert!(
        !state.forge_checks().open,
        "choosing a tab leaves the checks"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn workspace_snapshots_survive_a_restart() {
    let dir = fresh_dir("ws-sessions-restart");
    let data = dir.join("data");
    let alpha = dir.join("alpha");
    let beta = dir.join("beta");
    fs::create_dir_all(&alpha).unwrap();
    fs::create_dir_all(&beta).unwrap();
    fs::write(alpha.join("a.txt"), "alpha file\n").unwrap();
    fs::write(beta.join("b.txt"), "beta file\n").unwrap();

    {
        let mut state = State::new_with_data_dir(data.clone());
        state.models.provider = "missing-provider".into();
        state.models.model = "missing-model".into();
        state.set_workspace(&alpha);
        state.open_file("a.txt");
        wait_for(&mut state, |s| {
            s.preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == "a.txt")
        });
        state.set_workspace(&beta);
        state.open_file("b.txt");
        wait_for(&mut state, |s| {
            s.preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == "b.txt")
        });
        state.save();
    }

    // Restart in beta (the active workspace): its own tab is restored.
    let mut state = State::new_with_data_dir(data.clone());
    state.models.provider = "missing-provider".into();
    state.models.model = "missing-model".into();
    assert_eq!(
        lumen_common::paths::canonicalize(&state.ws.cwd).unwrap(),
        lumen_common::paths::canonicalize(&beta).unwrap()
    );
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path == "b.txt")
    });
    assert!(has_editor(&state, "b.txt"));

    // Switching to alpha after the restart restores alpha's persisted snapshot.
    state.set_workspace(&alpha);
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path == "a.txt")
    });
    assert!(has_editor(&state, "a.txt"));
    assert!(!has_editor(&state, "b.txt"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_stopped_agent_screen_keeps_its_agent_and_offers_resume() {
    let (mut state, _dir) = fresh_state("agent-restore");
    state.show_restored(lumen_terminal::terminal_store::TerminalSnapshot {
        tab_id: "main".into(),
        cwd: state.ws.cwd.display().to_string(),
        rows: 24,
        cols: 80,
        scrollback: Vec::new(),
        cursor: (0, 0),
        source: "restored-stopped".into(),
        pid: None,
        daemon_socket: String::new(),
        updated_unix: 0,
        remote: None,
        agent: Some(lumen_terminal::terminal_store::RestoredAgent {
            id: "claude".into(),
            session: Some("abc".into()),
            pane_key: "pane:primary:a1".into(),
        }),
    });
    assert_eq!(state.terminal_resume_agent(), Some("Claude"));
}

#[test]
fn a_session_row_says_waiting_or_failed_and_nothing_when_idle() {
    let (mut state, _dir) = fresh_state("row-state");
    let index = state.active_index();
    assert_eq!(state.session_state(index), None);
    let mut failed = Msg::assistant("no");
    failed.error = true;
    state.chats.sessions[index].messages.push(failed);
    assert_eq!(state.session_state(index), Some(AgentMarkState::Failed));
    state
        .fleet
        .bind_chat(7, state.chats.sessions[index].id.clone());
    if let Ok(mut inner) = state.chat.approval.gate.inner.lock() {
        inner.pending.push(Arc::new(PendingApproval {
            id: 1,
            tool: "Bash".into(),
            detail: "ls".into(),
            preview: None,
            owner: Owner::Agent(7),
        }));
    }
    assert_eq!(state.session_state(index), Some(AgentMarkState::Waiting));
}

#[test]
fn the_sessions_search_matches_title_and_last_message() {
    let (mut state, _dir) = fresh_state("session-search");
    let entry = |id: &str, title: &str, preview: &str| AgentSessionEntry {
        agent: "claude",
        id: id.to_owned(),
        title: title.to_owned(),
        updated: 1,
        tokens: 0,
        model: String::new(),
        preview: preview.to_owned(),
    };
    state.set_agent_sessions_for_scene(vec![
        entry("a", "Fix totals", "rounding is right now"),
        entry("b", "Fix totals", "the cart page renders"),
    ]);
    state.set_agent_session_query("CART");
    let shown: Vec<&str> = state
        .agent_sessions_shown()
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    assert_eq!(shown, ["b"]);
}
