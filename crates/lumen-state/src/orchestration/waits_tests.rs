//! A run that waits for a person is told outside the page, once.

use crate::State;
use lumen_common::testutil::TestDir;

#[test]
fn a_waiting_run_reaches_the_inbox_once_and_leaves_when_answered() {
    let dir = TestDir::with_prefix("lumen-waits", "inbox");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.orchestration_seed_held_run().unwrap();
    assert!(state.orchestration_note_waits());
    assert!(!state.orchestration_note_waits(), "nothing new");
    let unread = |state: &State| state.attention_items().len();
    assert_eq!(state.unread_count(), 1);
    assert_eq!(unread(&state), 1, "counted once");

    for task in ["first", "joined", "paid"] {
        state.orchestration_cancel_waiting_for_test(task);
    }
    state.orchestration_note_waits();
    assert_eq!(state.unread_count(), 0);
}
