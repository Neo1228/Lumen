//! In-window menu bar model: rows and shortcuts, keyboard navigation, Open Recent and the
//! About dialog / menu bar preference.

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
    state.ws.recent_workspaces.clear();
    state.ws.recent_files.clear();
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
