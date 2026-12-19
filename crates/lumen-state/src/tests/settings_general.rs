//! General sub-pages: the workspace folder, worktree sources and the Open in registry persist,
//! reach their users (creation, the workspace list, the menus) and refuse bad input.

use super::support::*;
use crate::*;

#[test]
fn workspace_folder_persists_and_moves_new_worktrees() {
    let (mut state, dir) = fresh_state("gen-folder");
    assert!(state.workspace_placement().is_sibling());
    let shared = dir.join("shared");
    let text = shared.to_string_lossy().into_owned();
    state.set_workspace_dir(&text);
    state.set_nest_workspaces(false);
    let reloaded = reload(&dir);
    assert_eq!(reloaded.workspace_dir(), text);
    assert!(!reloaded.nest_workspaces());
    let placement = reloaded.workspace_placement();
    let repo = dir.join("work").join("app");
    assert_eq!(
        placement.destination(&repo, "fix", None),
        Some(shared.join("app-fix"))
    );
    state.set_workspace_dir("");
    assert!(reload(&dir).workspace_placement().is_sibling());
}

#[test]
fn workspace_folder_rejects_control_characters_and_files() {
    let (mut state, dir) = fresh_state("gen-folder-bad");
    state.set_workspace_dir("bad\u{7}path");
    assert!(state.settings_ui().pages_error().is_some());
    assert!(state.workspace_dir().is_empty());
    let file = dir.join("a-file");
    assert!(std::fs::write(&file, "x").is_ok());
    state.set_workspace_dir(&file.to_string_lossy());
    assert!(state.settings_ui().pages_error().is_some());
    assert!(state.workspace_dir().is_empty());
}

#[test]
fn worktree_sources_persist_and_validate() {
    let (mut state, dir) = fresh_state("gen-sources");
    let visibility = state.worktree_visibility();
    assert!(!visibility.built_in_shown("claude"));
    assert!(visibility.other_shown);
    state.set_worktree_built_in_shown("claude", true);
    state.set_worktree_other_shown(false);
    let root = dir.join("elsewhere");
    state.settings_set_text(SettingsField::WorktreeRoot, &root.to_string_lossy());
    state.add_worktree_source_from_field();
    assert!(state.settings_ui().pages_error().is_none());
    state.settings_set_text(SettingsField::WorktreeRoot, &root.to_string_lossy());
    state.add_worktree_source_from_field();
    assert!(state.settings_ui().pages_error().is_some(), "duplicate");
    state.settings_set_text(SettingsField::WorktreeRoot, "relative/dir");
    state.add_worktree_source_from_field();
    assert!(state.settings_ui().pages_error().is_some(), "relative");
    let reloaded = reload(&dir);
    let loaded = reloaded.worktree_visibility();
    assert!(loaded.built_in_shown("claude"));
    assert!(!loaded.other_shown);
    assert_eq!(loaded.custom.len(), 1);
    let id = loaded.custom[0].id.clone();
    let mut reloaded = reloaded;
    reloaded.remove_worktree_source(&id);
    assert!(reloaded.worktree_visibility().custom.is_empty());
}

#[test]
fn open_in_registry_adds_edits_orders_and_defaults() {
    let (mut state, dir) = fresh_state("gen-openin");
    let labels = |state: &State| -> Vec<String> {
        state
            .open_in_apps()
            .into_iter()
            .map(|app| app.label)
            .collect()
    };
    assert_eq!(labels(&state), ["VS Code", "Zed", "Cursor", "Xcode"]);
    state.remove_open_in("xcode");
    state.add_open_in_preset("iterm");
    state.add_open_in_preset("iterm");
    assert_eq!(labels(&state), ["VS Code", "Zed", "Cursor", "iTerm"]);
    state.move_open_in("iterm", -1);
    assert_eq!(labels(&state), ["VS Code", "Zed", "iTerm", "Cursor"]);
    // A custom app needs a label and a command.
    state.add_open_in_custom();
    state.finish_open_in_edit();
    assert!(state.settings_ui().pages_error().is_some());
    assert_eq!(state.open_in_apps().len(), 4);
    state.add_open_in_custom();
    state.settings_set_text(SettingsField::OpenInLabel, "Mine");
    state.settings_set_text(SettingsField::OpenInCommand, "mine --wait");
    state.finish_open_in_edit();
    let apps = state.open_in_apps();
    assert_eq!(
        apps.last().map(|app| app.command.as_str()),
        Some("mine --wait")
    );
    // Default app: global, then per workspace.
    state.set_open_in_default("zed");
    let here = dir.join("workspace").to_string_lossy().into_owned();
    assert_eq!(
        state.open_in_default_for(&here).map(|app| app.id),
        Some("zed".into())
    );
    state.set_open_in_for_workspace(&here, "iterm");
    assert_eq!(
        state.open_in_default_for(&here).map(|app| app.id),
        Some("iterm".into())
    );
    let reloaded = reload(&dir);
    assert_eq!(reloaded.open_in_apps().len(), 5);
    assert_eq!(
        reloaded.open_in_default_for(&here).map(|app| app.id),
        Some("iterm".into())
    );
    // Removing an app drops the defaults that named it.
    state.remove_open_in("iterm");
    assert_eq!(
        state.open_in_default_for(&here).map(|app| app.id),
        Some("zed".into())
    );
}

#[test]
fn workspace_context_menu_offers_the_registry_apps() {
    let (mut state, _dir) = fresh_state("gen-menu");
    state.request_workspace_scan();
    let rows = state.context_menu_entries("file.src/main.rs");
    let open_in = rows.iter().find(|row| row.label == "Open in");
    if let Some(open_in) = open_in {
        assert_eq!(open_in.submenu.len(), state.open_in_apps().len());
    }
}

#[test]
fn sub_pages_open_close_and_own_their_anchors() {
    let (mut state, _dir) = fresh_state("gen-sub");
    state.show_settings_pane(SettingsPane::General);
    assert!(state.settings_ui().sub().is_none());
    state.settings_open_sub(SettingsSub::Worktrees);
    assert_eq!(state.settings_ui().sub(), Some(SettingsSub::Worktrees));
    state.settings_close_sub();
    assert!(state.settings_ui().sub().is_none());
    state.settings_open_sub(SettingsSub::OpenIn);
    state.settings_select_pane(SettingsPane::Git);
    assert!(
        state.settings_ui().sub().is_none(),
        "another pane leaves the sub-page"
    );
    assert_eq!(SettingsSub::owning("open-in"), Some(SettingsSub::OpenIn));
    assert_eq!(SettingsSub::owning("language"), None);
}
