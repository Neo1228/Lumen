//! Rail folding and the menus of chrome elements.

use super::super::support::*;

#[test]
fn rail_keeps_the_fixed_buttons_and_folds_the_rest_from_the_end() {
    let (state, _dir) = fresh_state("rail-shown");
    let count = |height: f32| {
        state
            .rail_shown(height)
            .iter()
            .filter(|shown| **shown)
            .count()
    };
    // Four fixed buttons need 180px; every extra button adds 42px.
    assert_eq!(count(150.0), 0);
    assert_eq!(count(180.0), 0);
    assert!(count(222.0) <= 1);
    assert!(count(600.0) >= count(300.0));
    let shown = state.rail_shown(222.0);
    // The usage button is the first to fold, so it is never shown while an earlier one is not.
    assert!(!shown[6] || shown[5]);
}

#[test]
fn rail_auto_hide_hides_until_hover_or_focus() {
    let (mut state, _dir) = fresh_state("rail-auto-hide");
    assert_eq!(state.layout_widths().rail, lumen_core::layout::RAIL_W);
    state.toggle_rail_auto_hide();
    assert!(state.pane_prefs().rail_auto_hide);
    assert_eq!(state.layout_widths().rail, 0.0);
    state.set_hover(Some("rail.frame".to_owned()));
    assert_eq!(state.layout_widths().rail, lumen_core::layout::RAIL_W);
    state.set_hover(None);
    state.on_focus_key(Some("rail.workspaces"));
    assert_eq!(state.layout_widths().rail, lumen_core::layout::RAIL_W);
    state.on_focus_key(None);
    assert_eq!(state.layout_widths().rail, 0.0);
}

#[test]
fn rail_account_menu_has_milestones_settings_help_actions() {
    use crate::menus::MenuAction;
    let (mut state, _dir) = fresh_state("rail-account-menu");
    let rows = state.context_menu_entries("rail.account");
    let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
    assert!(
        labels.iter().any(|label| label.starts_with("Milestones ")),
        "{labels:?}"
    );
    assert!(labels.contains(&"Settings"), "{labels:?}");
    assert!(labels.contains(&"Help"), "{labels:?}");
    assert!(
        rows.iter()
            .any(|row| row.action == MenuAction::OpenSetupGuide)
    );
    assert!(rows.iter().any(|row| row.action == MenuAction::OpenHelp));
    let setup = rows
        .iter()
        .find(|row| row.action == MenuAction::OpenSetupGuide)
        .unwrap()
        .action
        .clone();
    state.run_menu_action(setup);
    assert!(state.setup_guide_view().is_some());
    let shortcuts = menu_action_for(&state, "rail.account", &MenuAction::OpenShortcutsSheet);
    state.run_menu_action(shortcuts);
    let settings = menu_action_for(&state, "rail.account", &MenuAction::OpenSettings);
    state.run_menu_action(settings);
    let help = menu_action_for(&state, "rail.account", &MenuAction::OpenHelp);
    state.run_menu_action(help);
    assert!(
        state
            .context_menu_entries("rail.account")
            .iter()
            .all(|row| row.enabled)
    );
}

fn menu_action_for(
    state: &crate::State,
    key: &str,
    wanted: &crate::menus::MenuAction,
) -> crate::menus::MenuAction {
    state
        .context_menu_entries(key)
        .into_iter()
        .find(|row| &row.action == wanted)
        .unwrap_or_else(|| panic!("missing menu action {wanted:?}"))
        .action
}

#[test]
fn chrome_elements_open_no_menu_and_project_headers_open_their_own() {
    let (mut state, _dir) = fresh_state("chrome-menu");
    for key in [
        "section.agents.toggle",
        "nav.search",
        "rail.usage",
        "status.files",
    ] {
        state.handle_context(50.0, 50.0, Some(key.to_owned()));
        assert!(state.input().context_menu.is_none(), "{key} opened a menu");
    }
    state.handle_context(50.0, 50.0, Some("rail.more".to_owned()));
    assert!(state.input().context_menu.is_some());
    let settings = state
        .context_menu_entries("rail.more")
        .into_iter()
        .filter(|row| row.action == crate::menus::MenuAction::OpenSettings)
        .count();
    assert_eq!(settings, 1);
}
