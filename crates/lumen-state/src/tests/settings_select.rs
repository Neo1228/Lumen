//! The keyboard model of the compact Settings dropdown.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lumen_input::KeyInput;

use super::support::*;
use crate::*;

fn open_with(state: &mut State, labels: &[&str], selected: usize) -> Arc<AtomicUsize> {
    let picked = Arc::new(AtomicUsize::new(usize::MAX));
    state.show_settings();
    state.settings_toggle_select("test");
    let choices = labels
        .iter()
        .enumerate()
        .map(|(index, label)| {
            let picked = Arc::clone(&picked);
            let action: std::sync::Arc<dyn Fn(&mut State) + Send + Sync> =
                Arc::new(move |_: &mut State| picked.store(index, Ordering::SeqCst));
            ((*label).to_owned(), index == selected, action)
        })
        .collect();
    state.settings_ui().register_select_choices(choices);
    picked
}

#[test]
fn arrows_wrap_and_enter_applies_the_highlighted_choice() {
    let (mut state, _dir) = fresh_state("select-arrows");
    let picked = open_with(&mut state, &["One", "Two", "Three"], 0);
    assert_eq!(state.settings_ui().select_cursor(), Some(0));
    state.handle_key(KeyInput::Up);
    assert_eq!(state.settings_ui().select_cursor(), Some(2));
    state.handle_key(KeyInput::Down);
    state.handle_key(KeyInput::Down);
    assert_eq!(state.settings_ui().select_cursor(), Some(1));
    state.handle_key(KeyInput::Enter);
    assert!(state.settings_ui().open_select().is_none());
    assert_eq!(picked.load(Ordering::SeqCst), 1);
}

#[test]
fn home_end_and_space_work() {
    let (mut state, _dir) = fresh_state("select-home-end");
    let picked = open_with(&mut state, &["One", "Two", "Three"], 1);
    state.handle_key(KeyInput::End);
    assert_eq!(state.settings_ui().select_cursor(), Some(2));
    state.handle_key(KeyInput::Home);
    assert_eq!(state.settings_ui().select_cursor(), Some(0));
    state.handle_key(KeyInput::Text(" ".into()));
    assert_eq!(picked.load(Ordering::SeqCst), 0);
    assert!(state.settings_ui().open_select().is_none());
}

#[test]
fn typeahead_jumps_to_the_next_label_with_that_prefix() {
    let (mut state, _dir) = fresh_state("select-typeahead");
    let _picked = open_with(&mut state, &["Apple", "Banana", "Berry"], 0);
    state.handle_key(KeyInput::Text("b".into()));
    assert_eq!(state.settings_ui().select_cursor(), Some(1));
    state.handle_key(KeyInput::Text("b".into()));
    assert_eq!(state.settings_ui().select_cursor(), Some(2));
}

#[test]
fn tab_closes_without_applying() {
    let (mut state, _dir) = fresh_state("select-tab");
    let picked = open_with(&mut state, &["One", "Two"], 0);
    state.handle_key(KeyInput::Tab);
    assert!(state.settings_ui().open_select().is_none());
    assert_eq!(picked.load(Ordering::SeqCst), usize::MAX);
}
