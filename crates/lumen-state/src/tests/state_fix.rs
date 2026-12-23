//! Regressions of the destination model and folder projects.

use std::path::Path;

use super::support::*;
use crate::persist::WorkspaceSession;
use crate::session_nav::Place;
use crate::*;
use lumen_core::tabs::TabKind;

fn active_id(state: &State) -> String {
    state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default()
}

#[test]
fn an_older_workspace_snapshot_restores_no_destination_tabs() {
    let (mut state, _dir) = fresh_state("ghost-tabs");
    let snapshot: WorkspaceSession = serde_json::from_value(serde_json::json!({
        "tabs": { "tabs": ["Settings", "Inbox", "Tasks"], "active": "Settings" }
    }))
    .expect("snapshot");
    snapshot.restore(&mut state);
    let id = active_id(&state);
    assert_eq!(state.tabs().tabs, vec![TabKind::Session(id.clone())]);
    assert_eq!(state.tabs().active, TabKind::Session(id));
}

#[test]
fn opening_the_browser_leaves_the_page_that_covers_it() {
    browser::suppress_browser_ops();
    let (mut state, _dir) = fresh_state("browser-under-page");
    state.show_settings();
    state.browser_navigate_to("https://host.invalid/");
    assert_eq!(state.page(), None);
    assert_eq!(state.bench.center(), &TabKind::Browser);
    state.open_inbox();
    state.browser_open_tab("https://host.invalid/two", false, false);
    assert_eq!(state.page(), None);
}

#[test]
fn back_from_a_page_returns_to_the_tab_it_covered() {
    let (mut state, _dir) = fresh_state("back-covered");
    state.show_tab(TabKind::Terminal);
    state.open_inbox();
    state.go_back();
    assert_eq!(state.page(), None);
    assert_eq!(state.bench.center(), &TabKind::Terminal);
    assert!(state.can_go_forward());
}

#[test]
fn closing_a_page_does_not_leave_it_on_the_back_stack() {
    let (mut state, _dir) = fresh_state("close-history");
    state.show_settings();
    state.close_open_page();
    assert!(!state.can_go_back());
    assert!(state.can_go_forward());
    state.go_forward();
    assert_eq!(state.page(), Some(PageKind::Settings));
}

#[test]
fn forking_with_a_page_open_shows_the_fork() {
    let (mut state, _dir) = fresh_state("fork-page");
    let source = active_id(&state);
    state.open_inbox();
    state.execute_palette_command("fork");
    assert_eq!(state.page(), None);
    assert_ne!(active_id(&state), source);
    assert_eq!(
        state.session_nav.back.last(),
        Some(&Place::Page(PageKind::Inbox))
    );
}

#[test]
fn the_palette_finds_every_merged_pane_by_its_old_name() {
    let (mut state, _dir) = fresh_state("palette-alias");
    for &(slug, title, pane, _) in SETTINGS_ALIASES {
        let id = format!("settings.alias.{slug}");
        state.picker_query = title.to_owned();
        assert!(
            state.filtered_palette_commands().iter().any(|c| c.id == id),
            "{title}"
        );
        state.execute_palette_command(&id);
        assert_eq!(state.settings_ui.pane(), pane, "{title}");
        state.close_open_page();
    }
}

#[test]
fn cycling_a_split_pane_under_a_page_leaves_the_pane_alone() {
    let (mut state, _dir) = fresh_state("cycle-under-page");
    state.open_tab_in_split(TabKind::Terminal, lumen_core::dock::SplitAxis::Vertical);
    let group = state.focused_dock_group();
    assert_ne!(group, PRIMARY_GROUP);
    let shown = state.dock().group(group).map(|model| model.active.clone());
    state.open_inbox();
    state.handle_key(lumen_input::KeyInput::NextTab);
    assert_eq!(state.page(), None);
    assert_eq!(state.dock().group(group).map(|m| m.active.clone()), shown);
}

#[test]
fn the_home_directory_and_the_disk_root_are_no_folder_project() {
    let (mut state, _dir) = fresh_state("no-home-project");
    state.remember_folder_project(Path::new("/"));
    assert!(!state.is_folder_project(Path::new("/")));
    assert!(!workspaces::is_project_root(Path::new("/")));
    state.open_onboarding();
    state.onboarding_go(OnboardingStep::Folder);
    state.handle_key(lumen_input::KeyInput::SelectAll);
    state.handle_key(lumen_input::KeyInput::Text("/".to_owned()));
    state.onboarding_open_folder();
    assert_eq!(state.onboarding().step(), OnboardingStep::Folder);
    assert!(state.onboarding().folder_error().is_some());
}

#[test]
fn onboarding_steps_focus_the_button_that_enter_presses() {
    let (mut state, _dir) = fresh_state("onboarding-focus");
    state.open_onboarding();
    for step in [OnboardingStep::Provider, OnboardingStep::Approval] {
        state.onboarding_go(step);
        assert_eq!(state.pending_focus_key.as_deref(), Some("onboarding.next"));
    }
}
