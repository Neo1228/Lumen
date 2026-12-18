//! How long the host may sleep between idle ticks (`State::idle_poll_interval`).

use std::time::{Duration, Instant};

use crate::persist::SAVE_DEBOUNCE;
use crate::*;

fn desktop_state(tag: &str) -> (State, lumen_core::testutil::TestDir) {
    let dir = lumen_core::testutil::TestDir::with_prefix("lumen-schedule", tag);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.store.save_debounce = SAVE_DEBOUNCE;
    (state, dir)
}

/// Tick until the startup reads (host name, extensions) and any save have landed.
fn settle(state: &mut State) {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        state.tick();
        if !state.has_open_source() && !state.has_pending_io() {
            return;
        }
        assert!(Instant::now() < end, "the state never went quiet");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_quiet_window_sleeps_to_the_next_timer_not_180_ms() {
    let (mut state, _dir) = desktop_state("quiet");
    state.show_settings();
    settle(&mut state);
    let wait = state.idle_poll_interval().expect("an idle interval");
    assert!(
        wait >= Duration::from_millis(500),
        "settings page, nothing in flight: {wait:?}"
    );
    assert!(wait <= Duration::from_millis(750), "{wait:?}");
}

#[test]
fn the_caret_blink_is_the_runtimes_timer_and_never_a_state_wake() {
    let (mut state, _dir) = desktop_state("blink");
    settle(&mut state);
    // The composer has the keyboard in the chat pane and draws a caret, yet the state asks for
    // no blink wake and no rebuild: the runtime flips the caret in the retained scene
    // (`Runtime::next_blink_in`) and the window host sleeps to that.
    let wait = state.idle_poll_interval().expect("an idle interval");
    assert!(wait >= Duration::from_millis(500), "{wait:?}");
    std::thread::sleep(Duration::from_millis(560));
    assert!(!state.tick(), "a blink period passing changes no state");
}

#[test]
fn a_pending_save_keeps_the_fast_poll_until_it_is_written() {
    let (mut state, _dir) = desktop_state("save");
    state.show_settings();
    settle(&mut state);
    state.save();
    assert_eq!(
        state.idle_poll_interval(),
        Some(Duration::from_millis(180)),
        "a requested save is flushed by a tick"
    );
    settle(&mut state);
    assert!(state.idle_poll_interval() >= Some(Duration::from_millis(500)));
}

#[test]
fn an_open_editor_wakes_at_least_twice_a_second_for_the_disk_check() {
    let (mut state, dir) = desktop_state("editor");
    let workspace = dir.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::write(workspace.join("x.txt"), "text\n").expect("file");
    state.set_workspace(&workspace);
    state.open_file("x.txt");
    let end = Instant::now() + Duration::from_secs(30);
    while state.viewer.is_none() {
        state.tick();
        assert!(Instant::now() < end, "the file never opened");
        std::thread::sleep(Duration::from_millis(5));
    }
    state.enter_edit_mode();
    assert!(state.edit_mode && state.editor.is_some());
    settle(&mut state);
    let wait = state.idle_poll_interval().expect("an idle interval");
    assert!(wait <= Duration::from_millis(500), "{wait:?}");
}
