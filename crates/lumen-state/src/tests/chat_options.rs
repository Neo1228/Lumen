//! Composer chips and send intents: goal, plan mode, steering, the draft mark and the effort slider.

use super::support::*;
use crate::chat_context::base_system_prompt;
use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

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
    let prompt = base_system_prompt(&state.ws.cwd, state.models.mode(), state.goal());
    assert!(prompt.contains("Standing goal"));
    assert!(prompt.contains("Ship the retry fix"));
    state.exit_goal_mode();
    assert_eq!(state.goal(), None);
    let prompt = base_system_prompt(&state.ws.cwd, state.models.mode(), state.goal());
    assert!(!prompt.contains("Standing goal"));
    state.handle_command("/goal clear");
    assert_eq!(state.goal(), None);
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
    assert!(state.composer.draft.is_empty());
    state.end_simulated_turn();
}
