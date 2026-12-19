//! Composer chips and send intents: goal, plan mode, steering, the draft mark and the effort slider.

use super::support::*;
use crate::chat_context::base_system_prompt;
use crate::*;
use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};
use lumen_provider::HarnessMode;

fn cmd_enter() -> Chord {
    Chord {
        key: ChordKey::Enter,
        mods: ChordMods {
            shift: false,
            alt: false,
            cmd: true,
        },
    }
}

#[test]
fn goal_rides_on_the_system_prompt_until_it_is_exited() {
    let (mut state, _dir) = fresh_state("goal");
    state.handle_command("/goal Ship the retry fix");
    assert_eq!(state.goal(), Some("Ship the retry fix"));
    let prompt = base_system_prompt(&state.cwd, state.mode, state.goal());
    assert!(prompt.contains("Standing goal"));
    assert!(prompt.contains("Ship the retry fix"));
    state.exit_goal_mode();
    assert_eq!(state.goal(), None);
    let prompt = base_system_prompt(&state.cwd, state.mode, state.goal());
    assert!(!prompt.contains("Standing goal"));
    state.handle_command("/goal clear");
    assert_eq!(state.goal(), None);
}

#[test]
fn plan_mode_tells_the_model_to_propose_a_plan_before_editing() {
    let (mut state, _dir) = fresh_state("plan");
    state.set_plan_mode(false);
    assert!(!state.plan_mode());
    state.handle_command("/plan");
    assert!(state.plan_mode());
    assert_eq!(state.settings().mode, HarnessMode::Plan);
    let prompt = base_system_prompt(&state.cwd, state.mode, None);
    assert!(prompt.contains("numbered plan"));
    state.handle_command("/plan off");
    assert!(!state.plan_mode());
    let prompt = base_system_prompt(&state.cwd, state.mode, None);
    assert!(!prompt.contains("numbered plan"));
}

#[test]
fn enter_queues_and_cmd_enter_steers_a_running_turn() {
    let (mut state, _dir) = fresh_state("steer");
    state.simulate_turn(None);
    state.handle_key(KeyInput::Text("first".into()));
    assert!(state.enter_queues());
    state.submit_from_composer();
    assert_eq!(state.chat_queued_count(), 1);
    state.handle_key(KeyInput::Text("steer me".into()));
    assert!(state.handle_chord(cmd_enter()));
    // The steering prompt jumped the line and the run was told to stop.
    assert_eq!(state.chat_queued_count(), 2);
    assert_eq!(state.chat_queued_preview().as_deref(), Some("steer me"));
    assert!(state.draft.is_empty());
    state.end_simulated_turn();
}

#[test]
fn cmd_enter_with_an_empty_draft_does_nothing() {
    let (mut state, _dir) = fresh_state("steer-empty");
    assert!(!state.steer_composer_draft());
}

#[test]
fn draft_mark_shows_only_for_a_draft_that_failed_to_save() {
    let (mut state, _dir) = fresh_state("draft-mark");
    state.handle_key(KeyInput::Text("unsent".into()));
    assert!(!state.draft_unsaved());
    state.store.save_stats.draft_failed.set(true);
    assert!(state.draft_unsaved());
    state.draft.clear();
    assert!(!state.draft_unsaved());
}

#[test]
fn effort_slider_steps_within_the_model_stops_and_keeps_the_popover_open() {
    let (mut state, _dir) = fresh_state("effort-slider");
    state.set_picker(PickerKind::Models);
    let stops = state.effort_stops();
    assert!(!stops.is_empty());
    state.set_effort_stop(stops[0]);
    state.step_effort_stop(false);
    assert_eq!(state.settings().effort, stops[0]);
    state.handle_key(KeyInput::Right);
    if stops.len() > 1 {
        assert_eq!(state.settings().effort, stops[1]);
    }
    assert_eq!(state.picker().kind, PickerKind::Models);
}
