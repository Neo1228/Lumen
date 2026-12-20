//! In-window menu bar, Open Recent submenu, About dialog and the Settings toggle.

use super::*;
use crate::state::{AppMenuId, MenuBarMode, SettingsPane};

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
fn settings_choice_moves_or_hides_the_menu_bar() {
    let (_dir, mut state) = fresh("appmenu-setting");
    state.show_settings_pane(SettingsPane::General);
    state.handle_resize(1512.0, 1800.0);
    let mut runtime = runtime_for(state, (1512.0, 1800.0));
    assert!(runtime.tree_text().contains("key=appmenu.bar"));
    click(&mut runtime, "settings.menu_bar.hidden");
    assert!(!runtime.state().menu_bar_visible());
    assert!(
        !runtime.tree_text().contains("key=appmenu.bar"),
        "menu bar hidden after the choice"
    );
    click(&mut runtime, "settings.menu_bar.in_window");
    assert!(runtime.tree_text().contains("key=appmenu.bar"));
}

#[test]
fn the_native_choice_hides_the_window_bar_only_when_the_system_bar_is_installed() {
    let (_dir, mut state) = fresh("appmenu-native");
    state.set_menu_bar_mode(MenuBarMode::Native);
    state.handle_resize(1512.0, 948.0);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert!(
        runtime.tree_text().contains("key=appmenu.bar"),
        "no system bar yet (headless): the window bar is the fallback"
    );
    runtime.state_mut().set_native_menu_active(true);
    runtime.frame(0.0);
    assert!(
        !runtime.tree_text().contains("key=appmenu.bar"),
        "the system bar replaces the window bar"
    );
}

#[test]
fn the_translucency_switch_is_an_appearance_row_and_changes_only_the_preference() {
    let (_dir, mut state) = fresh("appmenu-glass-row");
    state.show_settings_pane(SettingsPane::Appearance);
    state.handle_resize(1512.0, 948.0);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert!(
        runtime
            .tree_text()
            .contains("key=settings.window-translucency")
    );
    assert!(!runtime.state().window_translucency());
    click(&mut runtime, "settings.window-translucency");
    assert!(runtime.state().window_translucency());
    assert!(
        !runtime.state().window_glass_active(),
        "the window host, not the view, turns the glass on"
    );
}

#[test]
fn every_status_the_window_host_can_report_has_a_catalogue_message() {
    use lumen_framework::{GLASS_BACKEND_CODES, GLASS_BLOCKER_CODES, GlassPhase, GlassStatus};

    let (_dir, mut state) = fresh("appmenu-glass-codes");
    let mut cases: Vec<GlassStatus> = Vec::new();
    for code in GLASS_BACKEND_CODES {
        for phase in [
            GlassPhase::Available,
            GlassPhase::Active,
            GlassPhase::NeedsRestart,
        ] {
            cases.push(GlassStatus::new(phase, code));
        }
    }
    for code in GLASS_BLOCKER_CODES {
        cases.push(GlassStatus::new(GlassPhase::Unavailable, code));
    }
    for status in cases {
        state.set_window_glass_status(status);
        let id = state.window_translucency_description_id();
        let message = crate::state::i18n::lookup(&id)
            .unwrap_or_else(|| panic!("{status:?}: no catalogue message `{id}`"));
        assert!(!message.source.is_empty(), "{id}");
        assert!(
            !crate::state::i18n::text(crate::state::Language::Ko, &id).is_empty(),
            "{id}"
        );
    }
}

#[test]
fn the_translucency_row_says_why_it_cannot_work() {
    use lumen_framework::{GlassPhase, GlassStatus};

    let (_dir, mut state) = fresh("appmenu-glass-why");
    state.show_settings_pane(SettingsPane::Appearance);
    state.handle_resize(1512.0, 948.0);
    state.set_window_glass_status(GlassStatus::new(
        GlassPhase::Unavailable,
        "wayland-ext-only",
    ));
    let runtime = runtime_for(state, (1512.0, 948.0));
    let tree = runtime.tree_text();
    assert!(
        tree.contains("ext-background-effect"),
        "the row names the missing protocol: {tree}"
    );
    assert!(
        !tree.contains("Blur the desktop behind the sidebar"),
        "an unavailable status replaces the plain description"
    );
}
