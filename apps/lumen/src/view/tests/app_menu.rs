//! In-window menu bar, Open Recent submenu, About dialog and the Settings toggle.

use super::*;
use crate::state::{MenuBarMode, SettingsPane};

fn fresh(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let state = State::new_with_data_dir(dir.join("data"));
    (dir, state)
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
    state.show_settings_anchor(SettingsPane::Appearance, "window-translucency");
    state.handle_resize(1512.0, 948.0);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let shown = runtime
        .tree_text()
        .contains("key=settings.window-translucency");
    // Linux has no window translucency, so it has no switch.
    assert_eq!(shown, !cfg!(target_os = "linux"));
    if !shown {
        return;
    }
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
        let message = lumen_i18n::lookup(&id)
            .unwrap_or_else(|| panic!("{status:?}: no catalogue message `{id}`"));
        assert!(!message.source.is_empty(), "{id}");
        assert!(
            !lumen_i18n::text(crate::state::Language::Ko, &id).is_empty(),
            "{id}"
        );
    }
}
