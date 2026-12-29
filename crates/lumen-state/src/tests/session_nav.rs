//! The destination model: one route at a time, and one back/forward history over all of them.

use super::support::*;
use crate::i18n::{Language, text};
use crate::session_nav::Place;
use crate::*;

fn state_with_sessions(name: &str, count: usize) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(name);
    for _ in 1..count {
        state.new_session();
    }
    (state, dir)
}

fn id_of(state: &State, index: usize) -> String {
    state.chats.sessions[index].id.clone()
}

#[test]
fn back_and_forward_walk_the_selection_history() {
    let (mut state, _dir) = state_with_sessions("session-nav", 3);
    state.select_session(0);
    state.select_session(2);
    state.select_session(1);
    assert!(state.can_go_back() && !state.can_go_forward());
    let (a, b, c) = (id_of(&state, 0), id_of(&state, 1), id_of(&state, 2));
    state.go_back();
    assert_eq!(
        state.active_session().map(|s| s.id.clone()),
        Some(c.clone())
    );
    state.go_back();
    assert_eq!(state.active_session().map(|s| s.id.clone()), Some(a));
    assert!(state.can_go_forward());
    state.go_forward();
    state.go_forward();
    assert_eq!(state.active_session().map(|s| s.id.clone()), Some(b));
    assert!(!state.can_go_forward());
}

#[test]
fn history_is_bounded_and_skips_deleted_sessions() {
    let (mut state, _dir) = state_with_sessions("session-nav-bound", 2);
    // This test is about the history list, not disk writes: keep 400 selections off the fsync path.
    state.store.save_debounce = Duration::from_secs(60);
    for _ in 0..200 {
        state.select_session(0);
        state.select_session(1);
    }
    assert!(state.chats.session_nav.back.len() <= session_nav::MAX_HISTORY);
    // A history entry whose session is gone is skipped, not repointed.
    state
        .chats
        .session_nav
        .back
        .insert(0, Place::Chat("gone".into()));
    state
        .chats
        .session_nav
        .back
        .push(Place::Chat("also-gone".into()));
    state.go_back();
    assert!(state.active_session().is_some());
}

#[test]
fn every_route_is_exclusive_and_history_returns_through_it() {
    let (mut state, _dir) = state_with_sessions("routes", 2);
    let chat = state.place();
    for kind in PageKind::ALL {
        state.open_page(kind);
        assert_eq!(
            state.page(),
            Some(kind),
            "{kind:?} replaces the previous route"
        );
        assert!(
            !state.tabs().tabs.iter().any(|tab| matches!(
                tab,
                lumen_core::tabs::TabKind::Settings
                    | lumen_core::tabs::TabKind::Inbox
                    | lumen_core::tabs::TabKind::Tasks
            )),
            "{kind:?} is not a tab"
        );
    }
    state.go_back();
    assert_eq!(state.page(), Some(PageKind::Tasks), "back walks the pages");
    state.go_forward();
    assert_eq!(state.page(), Some(PageKind::Settings));
    // Choosing a chat leaves the route, and back returns to it.
    state.select_session(1);
    assert_eq!(state.page(), None);
    state.go_back();
    assert_eq!(state.page(), Some(PageKind::Settings));
    state.close_open_page();
    assert_eq!(state.page(), None);
    assert_ne!(state.place(), chat, "the second session stays selected");
}

#[test]
fn settings_is_not_restored_after_a_restart() {
    let (mut state, dir) = fresh_state("route-restart");
    state.show_settings();
    state.save();
    drop(state);
    let reloaded = State::new_with_data_dir(dir.join("data"));
    assert_eq!(reloaded.page(), None);
}

#[test]
fn merged_pane_names_still_resolve() {
    for &(slug, title, pane, anchor) in SETTINGS_ALIASES {
        assert_eq!(SettingsPane::parse_link(slug), Some((pane, Some(anchor))));
        assert_eq!(SettingsPane::parse(title), Some(pane));
        assert!(
            SETTINGS_ENTRIES
                .iter()
                .any(|entry| entry.pane == pane && entry.anchor == anchor),
            "{slug}: {anchor} is not a searchable row of {pane:?}"
        );
    }
}

#[test]
fn inbox_has_one_name_across_rail_and_page() {
    let english = |id| text(Language::En, id);
    assert_eq!(english("shell.rail.inbox"), PageKind::Inbox.title());
    assert_eq!(english("inbox.title"), PageKind::Inbox.title());
}
