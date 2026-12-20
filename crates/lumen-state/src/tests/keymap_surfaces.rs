//! Keymap rows for the surfaces the reference app binds: scoped chords that share a key, the
//! sidebar and workspace actions, editor navigation, explorer operations and bot items.

use std::fs;
use std::time::Duration;

use super::support::*;
use crate::keymap::Scope;
use crate::keymap::chord::parse;
use crate::*;

fn press(state: &mut State, action: &str) -> bool {
    let chord = state.keys.map.chords(action)[0];
    state.handle_chord(chord)
}

#[test]
fn scoped_rows_share_a_chord_and_resolve_by_surface() {
    let (state, _dir) = fresh_state("keymap-scoped");
    let shared = parse("Mod+Alt+C").expect("chord");
    let in_explorer = state
        .keys
        .map
        .resolve_where(shared, |scope| scope == Scope::Explorer)
        .expect("explorer row");
    let in_editor = state
        .keys
        .map
        .resolve_where(shared, |scope| scope == Scope::Editor)
        .expect("editor row");
    assert_eq!(in_explorer.def.id, "fileExplorer.copyPath");
    assert_eq!(in_editor.def.id, "editor.copyContext");
    assert!(state.keys.map.diagnostics().is_empty());
}

#[test]
fn explorer_rows_fire_only_while_the_explorer_has_focus() {
    let (mut state, _dir) = fresh_state("keymap-explorer-scope");
    state.show_files();
    let before = state.file_show_dotfiles();
    assert!(press(&mut state, "fileExplorer.toggleDotfiles"));
    assert_ne!(state.file_show_dotfiles(), before);
    state.set_focus(FocusArea::Chat);
    let now = state.file_show_dotfiles();
    let chord = state.keys.map.chords("fileExplorer.toggleDotfiles")[0];
    state.handle_chord(chord);
    assert_eq!(
        state.file_show_dotfiles(),
        now,
        "the chord belongs to the explorer"
    );
}

#[test]
fn sleeping_toggle_and_worktree_list_focus() {
    let (mut state, _dir) = fresh_state("keymap-sidebar");
    state.run_keymap_action_id("sidebar.sleepingWorkspaces.toggle");
    assert_eq!(state.workspace_list_view().view, ViewFilter::Sleeping);
    state.run_keymap_action_id("sidebar.sleepingWorkspaces.toggle");
    assert_eq!(state.workspace_list_view().view, ViewFilter::Active);
    assert!(press(&mut state, "sidebar.focusWorktreeList"));
    let key = state.take_focus_key().expect("focus request");
    assert!(key.starts_with("ws.open."), "{key}");
    assert!(state.take_focus_key().is_none(), "a request fires once");
}

#[test]
fn workspace_delete_opens_the_confirmation() {
    let (mut state, _dir) = fresh_state("keymap-delete-workspace");
    assert!(press(&mut state, "workspace.delete"));
    assert!(state.confirm_state().is_some());
}

#[test]
fn browser_address_shortcut_requests_focus_only_with_the_browser_open() {
    let (mut state, _dir) = fresh_state("keymap-browser-address");
    let chord = state.keys.map.chords("browser.focusAddressBar")[0];
    state.handle_chord(chord);
    assert!(state.take_focus_key().is_none());
    state.browser_show_panel();
    assert!(state.handle_chord(chord));
    assert_eq!(state.take_focus_key().as_deref(), Some("browser.address"));
}

#[test]
fn picker_press_is_consumed_without_reaching_the_page() {
    let (mut state, _dir) = fresh_state("keymap-pick");
    state.browser_start_pick(browser::PickMode::Grab);
    assert!(state.browser().open);
    assert_eq!(state.browser().pick, Some(browser::PickMode::Grab));
    assert!(state.browser_cancel_pick());
    assert!(state.browser().pick.is_none());
    assert!(!state.browser_cancel_pick());
}

#[test]
fn navigate_back_and_forward_walk_jump_positions() {
    let (mut state, dir) = fresh_state("keymap-navigate");
    let file = dir.join("workspace").join("a.txt");
    fs::write(&file, "one\ntwo\nthree\nfour\n").expect("file");
    state.open_file("a.txt");
    for _ in 0..400 {
        state.tick();
        if state.viewer.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    state.enter_edit_mode();
    assert!(state.editor.is_some());
    state.set_caret(0);
    state.note_navigation_point();
    state.set_caret(9);
    assert!(state.can_navigate(false));
    state.editor_navigate(false);
    assert_eq!(state.editor.as_ref().map(|e| e.cursor), Some(0));
    assert!(state.can_navigate(true));
    state.editor_navigate(true);
    assert_eq!(state.editor.as_ref().map(|e| e.cursor), Some(9));
    state.editor_navigate(true);
    assert!(
        state.status.text().contains("forward"),
        "{}",
        state.status.text()
    );
}

#[test]
fn bot_item_shortcuts_step_and_clear_the_selected_card() {
    let (mut state, _dir) = fresh_state("keymap-bot-items");
    let id = state.bots_create("").expect("bot");
    state.bots_open(Some(&id));
    for title in ["first", "second", "third"] {
        state.settings_set_text(SettingsField::BotItemAdd, title);
        state.bots_add_item();
    }
    let items = state.bots_items();
    assert_eq!(items.len(), 3);
    state.bots_step_item(1);
    assert_eq!(state.bots_selected_item(), Some(items[0].id.clone()));
    state.bots_step_item(1);
    state.bots_step_item(1);
    state.bots_step_item(1);
    assert_eq!(
        state.bots_selected_item(),
        Some(items[2].id.clone()),
        "stops at the last card"
    );
    state.bots_step_item(-1);
    assert_eq!(state.bots_selected_item(), Some(items[1].id.clone()));
    state.run_keymap_action_id("botItem.back");
    assert!(state.bots_selected_item().is_none());
}

#[test]
fn every_new_surface_row_has_a_handler() {
    let (mut state, _dir) = fresh_state("keymap-handlers");
    for id in [
        "tab.newMarkdown",
        "sourceControl.sendReviewNotes",
        "app.forceReload",
        "editor.copyContext",
        "terminal.focusNextPane",
        "fileExplorer.undo",
    ] {
        assert!(state.run_surface_action(id), "{id}");
    }
    assert!(!state.run_surface_action("not.an.action"));
}

#[test]
fn editor_keeps_the_ime_composition_until_the_text_commits() {
    let (mut state, dir) = fresh_state("editor-preedit");
    fs::write(dir.join("workspace").join("k.txt"), "ab\n").expect("file");
    state.open_file("k.txt");
    for _ in 0..400 {
        state.tick();
        if state.viewer.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    state.enter_edit_mode();
    state.set_caret(1);
    assert!(state.editor_preedit().is_none());
    state.handle_key(lumen_input::KeyInput::Preedit("한".into()));
    assert_eq!(state.editor_preedit(), Some((0, 1, "한")));
    state.handle_key(lumen_input::KeyInput::Text("한".into()));
    assert!(state.editor_preedit().is_none());
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("a한b\n")
    );
}

#[test]
fn appearance_menu_toggles_status_bar_and_rail_buttons() {
    let (mut state, _dir) = fresh_state("appearance-menu");
    let full = state.status_bar_h();
    assert!(full > 0.0);
    let view = state.app_menu_items(AppMenuId::View);
    let appearance = view.iter().find(|i| i.label == "Appearance").expect("row");
    let status = appearance
        .children
        .iter()
        .find(|i| i.label == "Show Status Bar")
        .expect("status row");
    assert!(status.checked);
    let action = status.action.clone().expect("action");
    state.run_app_menu_action(action);
    assert_eq!(state.status_bar_h(), 0.0);
    assert!(!state.pane_prefs().status_bar_visible);
    state.set_show_tasks_button(false);
    assert!(!state.pane_prefs().show_tasks_button);
}
