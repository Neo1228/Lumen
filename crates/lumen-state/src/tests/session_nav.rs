//! Back/forward history over selected sessions.

use super::support::*;
use crate::*;
use lumen_core::tabs::TabKind;

fn state_with_sessions(name: &str, count: usize) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(name);
    for _ in 1..count {
        state.new_session();
    }
    (state, dir)
}

fn id_of(state: &State, index: usize) -> String {
    state.sessions[index].id.clone()
}

#[test]
fn back_and_forward_walk_the_selection_history() {
    let (mut state, _dir) = state_with_sessions("session-nav", 3);
    state.select_session(0);
    state.select_session(2);
    state.select_session(1);
    assert!(state.can_go_back_session() && !state.can_go_forward_session());
    let (a, b, c) = (id_of(&state, 0), id_of(&state, 1), id_of(&state, 2));
    state.go_back_session();
    assert_eq!(
        state.active_session().map(|s| s.id.clone()),
        Some(c.clone())
    );
    state.go_back_session();
    assert_eq!(state.active_session().map(|s| s.id.clone()), Some(a));
    assert!(state.can_go_forward_session());
    state.go_forward_session();
    state.go_forward_session();
    assert_eq!(state.active_session().map(|s| s.id.clone()), Some(b));
    assert!(!state.can_go_forward_session());
}

#[test]
fn a_new_selection_clears_forward_and_replay_is_not_recorded() {
    let (mut state, _dir) = state_with_sessions("session-nav-fork", 3);
    state.select_session(0);
    state.select_session(1);
    state.go_back_session();
    assert!(state.can_go_forward_session());
    state.select_session(2);
    assert!(!state.can_go_forward_session());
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
    assert!(state.session_nav.back.len() <= session_nav::MAX_HISTORY);
    // A history entry whose session is gone is skipped, not repointed.
    state.session_nav.back.insert(0, "gone".into());
    state.session_nav.back.push("also-gone".into());
    state.go_back_session();
    assert!(state.active_session().is_some());
}

#[test]
fn creating_or_forking_a_session_is_a_history_step() {
    let (mut state, _dir) = state_with_sessions("session-nav-new", 1);
    let first = id_of(&state, 0);
    assert!(!state.can_go_back_session());
    state.new_session();
    assert!(state.can_go_back_session(), "the + button must be undoable");
    state.go_back_session();
    assert_eq!(state.active_session().map(|s| s.id.clone()), Some(first));
    state.go_forward_session();
    let created = state.active_session().map(|s| s.id.clone());
    state.fork_session(None);
    assert!(state.can_go_back_session());
    state.go_back_session();
    assert_eq!(state.active_session().map(|s| s.id.clone()), created);
}

#[test]
fn activating_a_session_tab_is_a_history_step() {
    let (mut state, _dir) = state_with_sessions("session-nav-tab", 2);
    let target = id_of(&state, 1);
    state.select_session(0);
    state.select_session(1);
    state.go_back_session();
    state.go_forward_session();
    state.select_session(0);
    let before = state.session_nav.back.len();
    state.select_tab_kind(TabKind::Session(target));
    assert_eq!(state.session_nav.back.len(), before + 1);
}
