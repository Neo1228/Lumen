//! Per-workspace session snapshots: tabs, editor buffers and inspector tab survive switching
//! workspaces and a restart.

use std::fs;

use lumen_core::tabs::TabKind;

use super::support::*;
use crate::git::InspectorTab;
use crate::*;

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
    state.provider = "missing-provider".into();
    state.model = "missing-model".into();
    state.set_workspace(&alpha);
    state.open_file("a.txt");
    wait_for(&mut state, |s| {
        s.viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path == "a.txt")
    });
    assert!(has_editor(&state, "a.txt"), "alpha tab open");
    state.set_inspector_tab(InspectorTab::Notes);
    assert_eq!(state.scm.tab, InspectorTab::Notes);

    // Beta starts with a fresh session tab: alpha's editor tab does not leak across.
    state.set_workspace(&beta);
    assert!(state.viewer.is_none());
    assert!(!has_editor(&state, "a.txt"));
    state.open_file("b.txt");
    wait_for(&mut state, |s| {
        s.viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path == "b.txt")
    });
    assert!(has_editor(&state, "b.txt"));

    // Back to alpha: its tab, viewer and inspector tab return.
    state.set_workspace(&alpha);
    wait_for(&mut state, |s| {
        s.viewer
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
        state.provider = "missing-provider".into();
        state.model = "missing-model".into();
        state.set_workspace(&alpha);
        state.open_file("a.txt");
        wait_for(&mut state, |s| {
            s.viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == "a.txt")
        });
        state.set_workspace(&beta);
        state.open_file("b.txt");
        wait_for(&mut state, |s| {
            s.viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == "b.txt")
        });
        state.save();
    }

    // Restart in beta (the active workspace): its own tab is restored.
    let mut state = State::new_with_data_dir(data.clone());
    state.provider = "missing-provider".into();
    state.model = "missing-model".into();
    assert_eq!(
        fs::canonicalize(&state.cwd).unwrap(),
        fs::canonicalize(&beta).unwrap()
    );
    wait_for(&mut state, |s| {
        s.viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path == "b.txt")
    });
    assert!(has_editor(&state, "b.txt"));

    // Switching to alpha after the restart restores alpha's persisted snapshot.
    state.set_workspace(&alpha);
    wait_for(&mut state, |s| {
        s.viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path == "a.txt")
    });
    assert!(has_editor(&state, "a.txt"));
    assert!(!has_editor(&state, "b.txt"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_single_workspace_store_keeps_its_format_without_snapshots() {
    let dir = fresh_dir("ws-sessions-format");
    let data = dir.join("data");
    let alpha = dir.join("alpha");
    fs::create_dir_all(&alpha).unwrap();
    fs::write(alpha.join("a.txt"), "alpha file\n").unwrap();
    let mut state = State::new_with_data_dir(data.clone());
    state.provider = "missing-provider".into();
    state.model = "missing-model".into();
    state.set_workspace(&alpha);
    state.open_file("a.txt");
    wait_for(&mut state, |s| {
        s.viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path == "a.txt")
    });
    state.save();
    let text = fs::read_to_string(data.join("sessions.json")).unwrap_or_default();
    assert!(
        !text.contains("workspace_sessions"),
        "single-workspace store keeps the old shape"
    );
    let _ = fs::remove_dir_all(&dir);
}
