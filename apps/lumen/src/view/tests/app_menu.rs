//! In-window menu bar, Open Recent submenu, About dialog and the Settings toggle.

use super::*;
use crate::state::{AppMenuId, SettingsPane};

fn fresh(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let state = State::new_with_data_dir(dir.join("data"));
    (dir, state)
}

#[test]
fn menu_bar_lists_six_titles_and_file_menu_runs_actions() {
    let (_dir, state) = fresh("appmenu-bar");
    let mut state = state;
    state.handle_resize(1512.0, 948.0);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    for slug in ["file", "edit", "view", "go", "window", "help"] {
        assert!(
            runtime
                .tree_text()
                .contains(&format!("key=appmenu.title.{slug} ")),
            "missing {slug}: {}",
            runtime.tree_text()
        );
    }
    click(&mut runtime, "appmenu.title.file");
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=appmenu.panel.file"), "{tree}");
    assert!(tree.contains("Open Recent"), "{tree}");
    let shortcut = runtime.state().shortcut_label("session.new");
    assert!(
        tree.contains(&shortcut),
        "shortcut {shortcut} visible: {tree}"
    );
    let before = runtime.state().sessions().len();
    click(&mut runtime, "appmenu.item.file.0");
    assert_eq!(runtime.state().sessions().len(), before + 1);
    assert!(
        !runtime.tree_text().contains("key=appmenu.panel.file"),
        "choosing a row closes the menu"
    );
}

#[test]
fn open_recent_submenu_and_about_dialog_render() {
    let dir = temp_dir("appmenu-recent");
    let workspace = dir.join("workspace");
    let _ = std::fs::create_dir_all(&workspace);
    let file = workspace.join("a.rs");
    let _ = std::fs::write(&file, "fn main() {}\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.handle_resize(1512.0, 948.0);
    state.set_workspace(&workspace);
    state.open_file("a.rs");
    for _ in 0..400 {
        state.tick();
        if state.inspector().viewer.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(state.inspector().viewer.is_some(), "file opened");
    let recent_index = state
        .app_menu_items(AppMenuId::File)
        .iter()
        .position(|item| item.label == "Open Recent")
        .expect("Open Recent row");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "appmenu.title.file");
    click(&mut runtime, &format!("appmenu.item.file.{recent_index}"));
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=appmenu.subpanel"), "{tree}");
    assert!(tree.contains("a.rs"), "{tree}");
    assert!(tree.contains("Clear Recently Opened"), "{tree}");
    click(&mut runtime, "appmenu.title.help");
    let about_index = runtime
        .state()
        .app_menu_items(AppMenuId::Help)
        .iter()
        .position(|item| item.label == "About Lumen")
        .expect("About Lumen row");
    click(&mut runtime, &format!("appmenu.item.help.{about_index}"));
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=about.dialog"), "{tree}");
    assert!(tree.contains("key=about.close"), "{tree}");
    assert!(tree.contains("About Lumen"), "{tree}");
    click(&mut runtime, "about.close");
    assert!(!runtime.tree_text().contains("key=about.dialog"));
}

#[test]
fn settings_toggle_hides_the_menu_bar() {
    let (_dir, mut state) = fresh("appmenu-setting");
    state.show_settings_pane(SettingsPane::General);
    state.handle_resize(1512.0, 948.0);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert!(runtime.tree_text().contains("key=appmenu.bar"));
    click(&mut runtime, "settings.menu-bar");
    assert!(!runtime.state().menu_bar_visible());
    assert!(
        !runtime.tree_text().contains("key=appmenu.bar"),
        "menu bar hidden after the switch"
    );
    click(&mut runtime, "settings.menu-bar");
    assert!(runtime.tree_text().contains("key=appmenu.bar"));
}
