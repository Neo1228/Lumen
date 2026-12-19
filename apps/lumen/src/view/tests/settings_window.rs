//! Settings as a full window: app chrome hidden, back and Esc restore the previous tab, links
//! between panes, group order and the new General rows.

use super::*;
use crate::state::{SettingsGroup, SettingsPane, SettingsSub, TabOrder};

fn fresh(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let state = State::new_with_data_dir(dir.to_path_buf());
    (dir, state)
}

fn has_key(runtime: &Runtime<State>, key: &str) -> bool {
    runtime.tree_text().contains(&format!("key={key} "))
}

#[test]
fn settings_replaces_the_whole_window_content() {
    let (_dir, mut state) = fresh("win-chrome");
    state.handle_resize(1512.0, 948.0);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert!(
        has_key(&runtime, "tab.new"),
        "the app chrome is there first"
    );
    runtime.state_mut().show_settings();
    runtime.frame(0.0);
    assert!(runtime.state().settings_fullscreen());
    for chrome in ["tab.new", "status.files", "resize.left", "resize.right"] {
        assert!(!has_key(&runtime, chrome), "{chrome} must be hidden");
    }
    assert!(has_key(&runtime, "settings.back"));
    assert!(has_key(&runtime, "settings.close"));
    let widths = runtime.state().layout_widths();
    assert_eq!(
        (widths.rail, widths.sidebar, widths.inspector, widths.main),
        (0.0, 0.0, 0.0, 1512.0)
    );
}

#[test]
fn back_and_escape_return_to_the_tab_settings_was_opened_from() {
    for use_escape in [false, true] {
        let (_dir, mut state) = fresh(&format!("win-back-{use_escape}"));
        state.handle_resize(1512.0, 948.0);
        state.open_inbox();
        let from = state.tabs().active.clone();
        state.show_settings();
        let mut runtime = runtime_for(state, (1512.0, 948.0));
        if use_escape {
            runtime
                .state_mut()
                .handle_key(lumen_framework::KeyInput::Escape);
            runtime.frame(0.0);
        } else {
            click(&mut runtime, "settings.back");
        }
        assert!(!runtime.state().settings_fullscreen());
        assert_eq!(runtime.state().tabs().active, from);
    }
}

#[test]
fn nav_groups_follow_the_agreed_order() {
    let titles: Vec<&str> = SettingsPane::ALL.iter().map(|pane| pane.title()).collect();
    assert_eq!(&titles[..2], ["General", "Plugins"]);
    let groups: Vec<SettingsGroup> = SettingsPane::ALL.iter().map(|pane| pane.group()).collect();
    let mut seen = Vec::new();
    for group in groups {
        if seen.last() != Some(&group) {
            assert!(!seen.contains(&group), "{group:?} appears in two runs");
            seen.push(group);
        }
    }
    assert_eq!(seen, SettingsGroup::ALL);
    assert_eq!(SettingsGroup::Connections.title(), Some("Connections"));
}

#[test]
fn general_links_open_their_panes() {
    let (_dir, mut state) = fresh("win-links");
    state.show_settings();
    state.handle_resize(1512.0, 2000.0);
    let mut runtime = runtime_for(state, (1512.0, 2000.0));
    // A General link opens a sub-page of General, and the round back button returns.
    click(&mut runtime, "settings.row.editor-link");
    assert_eq!(runtime.state().settings_ui().pane(), SettingsPane::General);
    assert_eq!(
        runtime.state().settings_ui().sub(),
        Some(SettingsSub::EditorDiffs)
    );
    click(&mut runtime, "settings.sub.back");
    assert_eq!(runtime.state().settings_ui().sub(), None);
    click(&mut runtime, "settings.row.workdir");
    assert_eq!(
        runtime.state().settings_ui().sub(),
        Some(SettingsSub::WorkspaceFolder)
    );
}

#[test]
fn general_rows_change_the_real_preferences() {
    let (_dir, mut state) = fresh("win-prefs");
    state.show_settings();
    state.handle_resize(1512.0, 2000.0);
    let mut runtime = runtime_for(state, (1512.0, 2000.0));
    click(&mut runtime, "settings.select.tab_order");
    click(&mut runtime, "settings.tab_order.position");
    assert_eq!(
        runtime.state().settings_ui().prefs().tab_order,
        TabOrder::Position
    );
    click(&mut runtime, "settings.auto_save");
    assert!(runtime.state().settings_ui().prefs().auto_save);
    click(&mut runtime, "settings.confirm.close_running");
    assert!(!runtime.state().settings_ui().prefs().confirm_close_running);
    click(&mut runtime, "settings.confirm.delete_workspace");
    assert!(!runtime.state().confirm_delete_workspace());
    click(&mut runtime, "settings.confirm.delete_automation");
    assert!(
        !runtime
            .state()
            .settings_ui()
            .prefs()
            .confirm_delete_automation
    );
}

#[test]
fn saving_feedback_shows_as_a_pill_because_the_status_bar_is_hidden() {
    let (_dir, mut state) = fresh("win-pill");
    state.show_settings_pane(SettingsPane::Appearance);
    state.handle_resize(1512.0, 2000.0);
    let mut runtime = runtime_for(state, (1512.0, 2000.0));
    assert!(
        !has_key(&runtime, "settings.status"),
        "idle line shows nothing"
    );
    runtime.state_mut().set_word_wrap(false);
    runtime.frame(0.0);
    assert!(has_key(&runtime, "settings.status"));
    assert!(
        runtime.tree_text().contains("Word wrap off"),
        "{}",
        runtime.tree_text()
    );
}
