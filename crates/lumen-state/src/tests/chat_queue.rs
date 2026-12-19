//! Queued-prompt cards: summaries, reorder, remove, edit and send-now.

use super::support::*;
use crate::chat::PendingPrompt;
use crate::*;

fn queued(tag: &str, prompts: &[&str]) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    for text in prompts {
        state.turn.queue.push_back(PendingPrompt {
            text: (*text).to_owned(),
            workspace: None,
            session: None,
        });
    }
    (state, dir)
}

fn texts(state: &State) -> Vec<String> {
    state
        .chat_queue_cards()
        .into_iter()
        .map(|card| card.full)
        .collect()
}

#[test]
fn cards_summarise_first_line_and_count_the_rest() {
    let (state, _dir) = queued("queue-cards", &["first\n\nsecond\nthird", "solo"]);
    let cards = state.chat_queue_cards();
    assert_eq!(cards[0].preview, "first");
    assert_eq!(cards[0].extra_lines, 2);
    assert_eq!(cards[1].extra_lines, 0);
}

#[test]
fn move_swaps_neighbours_and_stops_at_the_ends() {
    let (mut state, _dir) = queued("queue-move", &["a", "b", "c"]);
    assert!(state.move_queued(2, true));
    assert_eq!(texts(&state), ["a", "c", "b"]);
    assert!(!state.move_queued(0, true));
    assert!(!state.move_queued(2, false));
    assert!(state.move_queued(0, false));
    assert_eq!(texts(&state), ["c", "a", "b"]);
}

#[test]
fn remove_and_edit_take_the_row_out() {
    let (mut state, _dir) = queued("queue-remove", &["a", "b", "c"]);
    assert!(state.remove_queued(1));
    assert!(!state.remove_queued(5));
    assert_eq!(texts(&state), ["a", "c"]);
    state.draft = "typing".into();
    assert!(state.edit_queued(0));
    assert_eq!(state.draft, "a\n\ntyping");
    assert_eq!(texts(&state), ["c"]);
}

#[test]
fn send_now_stops_the_running_turn_and_fronts_the_row() {
    let (mut state, _dir) = queued("queue-now", &["a", "b"]);
    state.simulate_turn(None);
    assert!(state.busy());
    assert!(state.send_queued_now(1));
    assert_eq!(texts(&state), ["b", "a"]);
    assert!(!state.send_queued_now(9));
    state.end_simulated_turn();
}
