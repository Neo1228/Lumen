//! In-window menu bar model: rows and shortcuts, keyboard navigation, Open Recent and the
//! About dialog / menu bar preference.

use lumen_input::KeyInput;

use super::support::*;
use crate::*;

fn item_index(state: &State, id: AppMenuId, label: &str) -> usize {
    state
        .app_menu_items(id)
        .iter()
        .position(|item| item.label == label)
        .unwrap_or_else(|| panic!("{id:?} menu has no row `{label}`"))
}

#[test]
fn every_menu_has_rows_and_shortcuts_come_from_the_keymap() {
    let (mut state, _dir) = fresh_state("app-menu-rows");
    state.recent_workspaces.clear();
    state.recent_files.clear();
    for id in AppMenuId::ALL {
        let items = state.app_menu_items(id);
        assert!(!items.is_empty(), "{id:?} menu is empty");
        for (index, item) in items.iter().enumerate() {
            assert!(!item.label.trim().is_empty(), "{id:?} row {index}");
            assert!(!item.key.is_empty());
        }
    }
    let file = state.app_menu_items(AppMenuId::File);
    let new_session = &file[item_index(&state, AppMenuId::File, "New Session")];
    assert_eq!(new_session.shortcut, state.shortcut_label("session.new"));
    assert!(
        new_session.shortcut.contains('N'),
        "{}",
        new_session.shortcut
    );
    let edit = state.app_menu_items(AppMenuId::Edit);
    let undo = &edit[item_index(&state, AppMenuId::Edit, "Undo")];
    assert_eq!(undo.shortcut, state.shortcut_label("edit.undo"));
    let find = &edit[item_index(&state, AppMenuId::Edit, "Find in Chat, Editor or Terminal")];
    assert_eq!(find.shortcut, state.shortcut_label("find"));
    let recent = &file[item_index(&state, AppMenuId::File, "Open Recent")];
    assert!(recent.submenu, "Open Recent opens a submenu");
    assert_eq!(
        recent.children.len(),
        1,
        "empty recent list has a disabled row"
    );
    assert!(!recent.children[0].enabled);
    assert_eq!(recent.children[0].label, "No recent items");
}

#[test]
fn keyboard_opens_runs_and_closes_menus_and_switches_titles() {
    let (mut state, _dir) = fresh_state("app-menu-keys");
    let before = state.sessions().len();
    state.toggle_app_menu_title(AppMenuId::File);
    assert_eq!(state.app_menu_open(), Some(AppMenuId::File));
    state.handle_key(KeyInput::Down);
    assert_eq!(state.app_menu_active(), Some(0), "Down selects New Session");
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.app_menu_open(), None, "activating closes the menu");
    assert_eq!(state.sessions().len(), before + 1, "New Session ran");

    state.toggle_app_menu_title(AppMenuId::File);
    state.handle_key(KeyInput::Right);
    assert_eq!(state.app_menu_open(), Some(AppMenuId::Edit));
    state.handle_key(KeyInput::Left);
    assert_eq!(state.app_menu_open(), Some(AppMenuId::File));
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.app_menu_open(), None, "Escape closes");

    let theme_index = item_index(&state, AppMenuId::View, "Toggle Dark / Light Theme");
    let theme_before = state.settings().theme_dark;
    state.toggle_app_menu_title(AppMenuId::View);
    for _ in 0..=theme_index {
        state.handle_key(KeyInput::Down);
    }
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.settings().theme_dark, !theme_before);
    assert_eq!(state.app_menu_open(), None);

    let help_index = item_index(&state, AppMenuId::Help, "Keyboard Shortcuts");
    state.toggle_app_menu_title(AppMenuId::Help);
    state.app_menu_click(&[help_index]);
    assert_eq!(state.settings_ui().pane(), SettingsPane::Shortcuts);
    assert_eq!(state.app_menu_open(), None);
}

#[test]
fn typing_in_a_menu_does_not_reach_the_composer() {
    let (mut state, _dir) = fresh_state("app-menu-swallow");
    state.draft = "keep".into();
    state.toggle_app_menu_title(AppMenuId::File);
    state.handle_key(KeyInput::Backspace);
    assert_eq!(state.draft, "keep", "editing key swallowed by the menu");
    assert_eq!(state.app_menu_open(), None);
}

#[test]
fn recent_workspaces_and_files_persist_and_open_from_the_submenu() {
    let dir = fresh_dir("app-menu-recent");
    let data = dir.join("data");
    let first = dir.join("first");
    let second = dir.join("second");
    std::fs::create_dir_all(&first).expect("first");
    std::fs::create_dir_all(&second).expect("second");
    let file = second.join("main.rs");
    std::fs::write(&file, "fn main() {}\n").expect("file");
    {
        let mut state = State::new_with_data_dir(data.clone());
        state.set_workspace(&first);
        state.set_workspace(&second);
        state.open_file("main.rs");
        wait_for(&mut state, |state| state.viewer.is_some());
        assert!(
            state.recent_files.iter().any(|path| path == "main.rs"),
            "recent files: {:?}",
            state.recent_files
        );
        state.save();
    }
    let mut state = State::new_with_data_dir(data.clone());
    assert!(
        state
            .recent_workspaces
            .iter()
            .any(|path| path.contains("second"))
    );
    assert!(state.recent_files.iter().any(|path| path == "main.rs"));
    let file_menu = state.app_menu_items(AppMenuId::File);
    let recent = file_menu
        .iter()
        .find(|item| item.label == "Open Recent")
        .expect("Open Recent");
    assert!(
        recent
            .children
            .iter()
            .any(|item| item.label == "main.rs" && item.enabled),
        "recent rows: {:?}",
        recent
            .children
            .iter()
            .map(|c| (&c.label, c.enabled))
            .collect::<Vec<_>>()
    );
    let first_index = recent
        .children
        .iter()
        .position(|item| item.label.contains("first"))
        .expect("recent workspace row");
    let file_index = recent
        .children
        .iter()
        .position(|item| item.label == "main.rs")
        .expect("recent file row");
    let open_index = file_menu
        .iter()
        .position(|item| item.label == "Open Recent")
        .expect("recent root");
    state.toggle_app_menu_title(AppMenuId::File);
    state.app_menu_open_submenu(open_index);
    assert!(state.app_menu_submenu_open());
    state.app_menu_click(&[open_index, file_index]);
    assert_eq!(state.app_menu_open(), None);
    wait_for(&mut state, |state| state.viewer.is_some());

    state.toggle_app_menu_title(AppMenuId::File);
    state.app_menu_open_submenu(open_index);
    state.app_menu_click(&[open_index, first_index]);
    assert_eq!(
        std::fs::canonicalize(state.cwd()).ok(),
        std::fs::canonicalize(&first).ok(),
        "Open Recent workspace switched"
    );

    state.recent_files.push("stale.rs".into());
    let clear_index = state
        .app_menu_items(AppMenuId::File)
        .iter()
        .find(|item| item.label == "Open Recent")
        .and_then(|item| {
            item.children
                .iter()
                .position(|c| c.label == "Clear Recently Opened")
        })
        .expect("Clear Recently Opened");
    state.toggle_app_menu_title(AppMenuId::File);
    state.app_menu_click(&[open_index, clear_index]);
    assert!(state.recent_files.is_empty(), "clear emptied files");
    assert!(
        state.recent_workspaces.is_empty(),
        "clear emptied workspaces"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn about_dialog_and_menu_bar_preference_persist() {
    let dir = fresh_dir("app-menu-prefs");
    let data = dir.join("data");
    let mut state = State::new_with_data_dir(data.clone());
    assert!(state.menu_bar_visible(), "menu bar defaults on");
    state.toggle_app_menu_title(AppMenuId::File);
    state.open_about_dialog();
    assert!(state.about_dialog_open());
    assert_eq!(state.app_menu_open(), None, "opening About closes the menu");
    state.handle_key(KeyInput::Escape);
    assert!(!state.about_dialog_open());
    state.open_about_dialog();
    state.handle_key(KeyInput::Text("x".into()));
    assert!(state.about_dialog_open(), "typing under About is consumed");
    state.handle_key(KeyInput::Enter);
    assert!(!state.about_dialog_open());

    state.set_menu_bar_mode(MenuBarMode::Hidden);
    assert!(!state.menu_bar_visible());
    state.set_menu_bar_mode(MenuBarMode::Hidden);
    assert!(!state.menu_bar_visible());
    let help_about = item_index(&state, AppMenuId::Help, "About Lumen");
    state.toggle_app_menu_title(AppMenuId::Help);
    state.app_menu_click(&[help_about]);
    assert!(state.about_dialog_open());
    state.close_about_dialog();
    drop(state);
    let reloaded = State::new_with_data_dir(data);
    assert!(!reloaded.menu_bar_visible(), "preference persisted");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn help_menu_opens_crash_report_feature_tour_and_setup_guide() {
    let (mut state, _dir) = fresh_state("app-menu-help-actions");
    let help = |state: &State, label: &str| item_index(state, AppMenuId::Help, label);

    state.toggle_app_menu_title(AppMenuId::Help);
    state.app_menu_click(&[help(&state, "Report Crash…")]);
    assert!(
        state.status().contains("No crash reports recorded."),
        "status: {}",
        state.status()
    );

    state.toggle_app_menu_title(AppMenuId::Help);
    state.app_menu_click(&[help(&state, "Explore Lumen")]);
    assert!(
        state.feature_wall_open(),
        "Explore Lumen opens the feature tour"
    );
    state.close_feature_wall();

    state.toggle_app_menu_title(AppMenuId::Help);
    state.app_menu_click(&[help(&state, "Getting Started with Lumen")]);
    assert!(
        state.setup_guide_view().is_some(),
        "Getting Started opens the checklist"
    );
    state.close_nav_overlay();

    // The same rows are reachable from the native bar by their stable ids.
    state.toggle_app_menu_title(AppMenuId::Help);
    state.native_menu_activate("help/tour.feature");
    assert!(state.feature_wall_open());
    state.close_feature_wall();
    state.native_menu_activate("help/updates");
    assert_eq!(state.app_menu_open(), None);
}

#[test]
fn report_crash_reopens_the_newest_stored_report() {
    let dir = fresh_dir("crash-reopen");
    let data = dir.join("data");
    let mut state = State::new_with_data_dir(data.clone());
    state.open_latest_crash_report();
    assert!(state.crash_report().is_none());
    assert!(state.crash_dialog().is_none());

    let report = lumen_platform::crash::Report::new(
        "thread panicked at test",
        "src/main.rs:10:5",
        "main",
        "",
        Vec::new(),
        1_700_000_000,
    );
    let stored = lumen_platform::crash::Store::new(&data)
        .add(report.clone())
        .expect("report stored");
    assert!(stored);

    state.open_latest_crash_report();
    let shown = state.crash_report().expect("report shown");
    assert_eq!(shown.message, report.message);
    assert_eq!(shown.location, report.location);
    let dialog = state.crash_dialog().expect("dialog content");
    assert_eq!(dialog.report.id, report.id);
    assert!(dialog.text().contains("thread panicked at test"));

    state.delete_crash_report();
    assert!(state.crash_report().is_none());
    assert!(state.crash_dialog().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
