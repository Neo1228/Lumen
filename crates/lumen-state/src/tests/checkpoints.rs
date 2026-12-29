//! Undo, clear and checkpoint aliases.

use super::support::*;
use crate::model::Msg;
use crate::*;
use std::fs;

fn talk(state: &mut State, texts: &[&str]) {
    state.new_session();
    let index = state.active_index();
    state.chats.sessions[index].messages = texts
        .iter()
        .enumerate()
        .map(|(i, text)| {
            if i % 2 == 0 {
                Msg::user(*text)
            } else {
                Msg::assistant(*text)
            }
        })
        .collect();
}

fn transcript(state: &State) -> Vec<String> {
    state.active_session().map_or_else(Vec::new, |session| {
        session
            .messages
            .iter()
            .map(|message| message.text.clone())
            .collect()
    })
}

#[test]
fn undo_can_be_restored() {
    let (mut state, dir) = fresh_state("depth-undo");
    talk(&mut state, &["one", "answer one", "two", "answer two"]);
    state.handle_command("/undo");
    assert_eq!(transcript(&state), ["one", "answer one"]);
    assert_eq!(state.composer.draft, "two");
    state.handle_command("/rewind restore");
    assert_eq!(
        transcript(&state),
        ["one", "answer one", "two", "answer two"]
    );
    assert_eq!(state.composer.draft, "");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clear_keeps_a_copy_and_restore_puts_it_in_front_of_new_messages() {
    let (mut state, dir) = fresh_state("depth-clear");
    talk(&mut state, &["one", "answer one"]);
    state.handle_command("/clear");
    assert!(transcript(&state).is_empty());
    let index = state.active_index();
    state.chats.sessions[index]
        .messages
        .push(Msg::user("later"));
    state.composer.draft = "still typing".to_owned();
    state.handle_command("/rewind restore");
    assert_eq!(transcript(&state), ["one", "answer one", "later"]);
    assert_eq!(state.composer.draft, "still typing");
    let _ = fs::remove_dir_all(&dir);
}

fn last_message(state: &State) -> String {
    state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|message| message.text.clone())
        .unwrap_or_default()
}

#[test]
fn checkpoint_alias_says_no_files_were_saved() {
    let (mut state, dir) = fresh_state("depth-note");
    state.new_session();
    state.handle_command("/checkpoint before refactor");
    assert!(
        last_message(&state).contains("no files were saved"),
        "{}",
        last_message(&state)
    );
    state.handle_command("/status-note after refactor");
    assert!(
        last_message(&state).starts_with("Status note saved"),
        "{}",
        last_message(&state)
    );
    let _ = fs::remove_dir_all(&dir);
}
