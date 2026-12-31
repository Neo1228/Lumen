//! Dropped links, answers in flight and local copies of host files, over the fake `ssh`.

use lumen_provider::ApprovalDecision;

use super::*;

/// A connected host with a chat on it.
fn host_chat(label: &str) -> (Fake, State) {
    let fake = Fake::new(label);
    let ws = fake.dir.join("ws");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut state = fake.state(&ws, &data);
    state.settings_remote_connect(0);
    settle(&mut state);
    state.remote_new_chat(0);
    (fake, state)
}

fn tick_until(state: &mut State, what: &str, mut done: impl FnMut(&State) -> bool) {
    lumen_common::testutil::wait_for(what, || {
        state.tick();
        done(state)
    });
}

fn reply(state: &State) -> (String, bool) {
    state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|msg| (msg.text.clone(), msg.error))
        .unwrap_or_default()
}

#[test]
fn an_answer_given_over_a_dead_link_still_reaches_remote_hosts() {
    let (fake, mut state) = host_chat("answer");
    assert!(state.send_prompt_text("card then drop"));
    tick_until(&mut state, "the card", |state| {
        !state.pending_approvals().is_empty()
    });
    let card = state.pending_approvals()[0].id;
    state.decide_approval(card, ApprovalDecision::Approve);
    finish_turn(&mut state);
    let answers = std::fs::read_to_string(fake.dir.join("answers.log")).unwrap_or_default();
    assert!(
        answers.contains(r#""op":"approve""#) && answers.contains(r#""approval":9"#),
        "{answers}"
    );
    assert_eq!(reply(&state), ("Built.".to_owned(), false));
}

#[test]
fn a_card_answered_elsewhere_on_remote_hosts_is_taken_down() {
    let (fake, mut state) = host_chat("elsewhere");
    assert!(state.send_prompt_text("answered elsewhere"));
    tick_until(&mut state, "the card", |state| {
        !state.pending_approvals().is_empty()
    });
    std::fs::write(fake.dir.join("close"), "1").expect("another surface answers");
    tick_until(&mut state, "no card", |state| {
        state.pending_approvals().is_empty()
    });
    // The card went because the host closed it, not because the turn ended.
    assert!(state.busy());
    std::fs::write(fake.dir.join("finish"), "1").expect("the turn goes on");
    finish_turn(&mut state);
    assert_eq!(reply(&state), ("Moved on.".to_owned(), false));
}

#[test]
fn a_failed_reattach_to_remote_hosts_keeps_the_reply_and_is_tried_again() {
    let (fake, mut state) = host_chat("reattach");
    assert!(state.send_prompt_text("lose the link"));
    finish_turn(&mut state);
    assert!(
        reply(&state).0.starts_with("Partial"),
        "{:?}",
        reply(&state)
    );

    // The next try cannot reach the host either: nothing on screen changes.
    let before = reply(&state);
    state.app.settings_ui.remote.turns.retry.clear();
    tick_until(&mut state, "a failed try", |state| {
        state.app.settings_ui.remote.turns.retry.contains_key("d2")
    });
    assert_eq!(reply(&state), before);
    assert!(!state.busy());

    std::fs::remove_file(fake.dir.join("offline")).expect("network back");
    state.app.settings_ui.remote.turns.retry.clear();
    tick_until(&mut state, "the replayed turn", |state| {
        !state.busy() && reply(state).0 == "Partial and the rest"
    });
    assert!(!reply(&state).1);
}

#[test]
fn files_of_remote_hosts_that_differ_in_case_keep_separate_copies() {
    let (_fake, mut state) = host_chat("case");
    let mut open = |name: &str| {
        state.remote_open_file(0, name);
        settle(&mut state);
        state.settle_for_snapshot(lumen_common::testutil::CEILING);
        state.inspector().viewer.expect("viewer").path.clone()
    };
    let lower = open("src/main.rs");
    let upper = open("src/Main.rs");
    assert_ne!(lower.to_lowercase(), upper.to_lowercase());
}
