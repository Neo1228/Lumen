//! Inline terminal rename, shell integration status and pane equalize / expand.

use lumen_input::KeyInput;

use super::TerminalAction;
use super::tests::Harness;
use crate::State;

const MARKED_SCRIPT: &str = "\
stty -echo;
printf '\\033]133;A\\007P> \\033]133;B\\007echo ready\\n';
printf '\\033]133;C\\007ready\\n\\033]133;D;0\\007';
echo READY;
sleep 60";

#[test]
fn inline_rename_edits_cancels_and_commits_without_the_composer() {
    let mut h = Harness::run("sleep 60");
    h.state.terminal_set_title("old");
    h.state.terminal_rename_open();
    let view = h
        .state
        .terminal_view()
        .and_then(|view| view.rename)
        .expect("rename field");
    assert_eq!(view.text, "old");
    assert!(h.state.terminal_rename_key(&KeyInput::Backspace));
    assert!(
        h.state
            .terminal_rename_key(&KeyInput::Text("new name".into()))
    );
    assert!(h.state.terminal_rename_key(&KeyInput::Enter));
    assert_eq!(h.state.terminal_tab_label(), "new name");
    assert!(h.state.draft.is_empty());
    assert!(h.state.term.rename.view().is_none());
    // Escape discards the edit.
    h.state.terminal_rename_open();
    assert!(
        h.state
            .terminal_rename_key(&KeyInput::Text("ignored".into()))
    );
    assert!(h.state.terminal_rename_key(&KeyInput::Escape));
    assert_eq!(h.state.terminal_tab_label(), "new name");
    // An empty commit restores the default label.
    h.state.terminal_rename_open();
    assert!(h.state.terminal_rename_key(&KeyInput::SelectAll));
    assert!(h.state.terminal_rename_key(&KeyInput::Backspace));
    assert!(h.state.terminal_rename_key(&KeyInput::Enter));
    assert_eq!(h.state.terminal_tab_label(), "Terminal");
}

#[test]
fn equalize_and_expand_reset_and_isolate_split_panes() {
    let dir = crate::terminal::tests::fresh_dir();
    let mut state = State::new_with_data_dir(dir.0.clone());
    state.set_terminal_shell("/bin/sh");
    state.handle_resize(1400.0, 900.0);
    state.open_terminal();
    state.toggle_split_terminal();
    assert!(state.dock().is_split());
    let seam = state
        .dock_geometry_abs()
        .seams
        .first()
        .cloned()
        .expect("split seam");
    assert!(state.bench.set_split_ratio(seam.id, 0.2));
    state.equalize_pane_sizes();
    assert_eq!(
        state.dock().split_ratio(seam.id),
        Some(0.5),
        "equalize sets every split to half"
    );
    // Expand the focused pane: one full-card group and no draggable seams.
    state.toggle_expand_pane();
    let group = state.expanded_group().expect("expanded pane");
    let geometry = state.dock_geometry_abs();
    assert!(geometry.seams.is_empty());
    assert_eq!(geometry.groups.len(), 1);
    assert_eq!(geometry.groups[0].0, group);
    let rect = geometry.groups[0].1;
    assert!(rect.w > 600.0 && rect.h > 500.0, "full card: {rect:?}");
    let local = state.dock_geometry_local(800.0, 500.0);
    assert_eq!(local.groups.len(), 1);
    let full = local.groups[0].1;
    assert_eq!((full.x, full.y, full.w, full.h), (0.0, 0.0, 800.0, 500.0));
    // Collapse restores the split geometry and the 50/50 ratio.
    state.toggle_expand_pane();
    assert!(state.expanded_group().is_none());
    assert!(!state.dock_geometry_abs().seams.is_empty());
    assert_eq!(state.dock().split_ratio(seam.id), Some(0.5));
    // Closing the split clears the expanded flag.
    state.toggle_expand_pane();
    assert!(state.expanded_group.is_some());
    state.close_split_dock();
    assert!(state.expanded_group.is_none());
    let _ = std::fs::remove_dir_all(&dir.0);
}

#[test]
fn context_menu_lists_equalize_and_expand_only_while_split() {
    let dir = crate::terminal::tests::fresh_dir();
    let mut state = State::new_with_data_dir(dir.0.clone());
    state.set_terminal_shell("/bin/sh");
    state.handle_resize(1400.0, 900.0);
    state.open_terminal();
    assert!(
        !state
            .context_menu_entries("terminal.body")
            .iter()
            .any(|entry| entry.label == "Equalize pane sizes")
    );
    state.toggle_split_terminal();
    let labels: Vec<String> = state
        .context_menu_entries("terminal.body")
        .into_iter()
        .map(|entry| entry.label)
        .collect();
    assert!(
        labels.contains(&"Equalize pane sizes".to_owned()),
        "{labels:?}"
    );
    assert!(labels.contains(&"Expand pane".to_owned()), "{labels:?}");
    state.run_terminal_action(TerminalAction::ToggleExpandPane);
    let labels: Vec<String> = state
        .context_menu_entries("terminal.body")
        .into_iter()
        .map(|entry| entry.label)
        .collect();
    assert!(labels.contains(&"Collapse pane".to_owned()), "{labels:?}");
    let _ = std::fs::remove_dir_all(&dir.0);
}

#[test]
fn shell_integration_status_follows_osc_133_marks() {
    let mut h = Harness::run(MARKED_SCRIPT);
    h.wait_text("READY");
    assert!(
        h.state
            .terminal_view()
            .is_some_and(|view| view.shell_integration)
    );
    let mut plain = Harness::run("echo PLAIN; sleep 60");
    plain.wait_text("PLAIN");
    assert!(
        !plain
            .state
            .terminal_view()
            .is_some_and(|view| view.shell_integration)
    );
}
