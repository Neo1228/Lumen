//! Chat extras UI: find bar, reveal scroll, links, actions, queued/draft chip, mentions and export.

use super::*;
use crate::state::{Clipboard, Msg};
use std::cell::RefCell;
use std::rc::Rc;

const SIZE: (f32, f32) = (1512.0, 948.0);

#[derive(Clone, Default)]
struct Recorder(Rc<RefCell<Vec<String>>>);

impl Clipboard for Recorder {
    fn set_text(&self, text: &str) -> bool {
        self.0.borrow_mut().push(text.to_owned());
        true
    }
}

#[test]
fn chat_find_reveals_a_match_in_an_unmeasured_row() {
    let dir = temp_dir("chat-find-unmeasured");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.clear();
        for index in 0..80 {
            if index % 2 == 0 {
                session
                    .messages
                    .push(Msg::user(format!("question {index} about the stream")));
            } else {
                let text = if index == 41 {
                    "Middle answer with unique needle-xyz in it.".to_owned()
                } else {
                    format!(
                        "answer {index} with several words so it wraps across lines in the chat lane"
                    )
                };
                session.messages.push(Msg::assistant(text));
            }
        }
    }
    let session_id = state.active_session().expect("session").id.clone();
    state.open_chat_find();
    state.handle_key(lumen_framework::KeyInput::Text("needle-xyz".into()));
    let runtime = runtime_for(state, SIZE);
    let text = runtime.tree_text();
    assert!(text.contains("needle-xyz"), "target row drawn:\n{text}");
    assert!(
        runtime.state().chat_scroll_peek(&session_id) > 0.5,
        "transcript scrolled to the match"
    );
}

fn action_state(dir: &TempDir) -> (State, Recorder) {
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let recorder = Recorder::default();
    state.set_clipboard_backend(Box::new(recorder.clone()));
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("first prompt"));
        session.messages.push(Msg::assistant("answer one"));
    }
    (state, recorder)
}

#[test]
fn message_actions_offer_copy_feedback_and_no_edit() {
    let dir = temp_dir("chat-actions");
    let (state, recorder) = action_state(&dir);
    let sid = state.sessions()[0].id.clone();
    let mut runtime = runtime_for(state, SIZE);
    let copy_key = format!("msg.act.1.{sid}.copy");
    assert!(
        runtime.tree_text().contains(&copy_key),
        "latest actions visible"
    );
    assert!(
        !runtime
            .tree_text()
            .contains(&format!("msg.act.1.{sid}.retry")),
        "retry stays out of the settled controls"
    );
    click(&mut runtime, &copy_key);
    assert!(runtime.state().copy_feedback(&copy_key));
    assert_eq!(recorder.0.borrow().as_slice(), ["answer one"]);
    assert!(
        runtime.tree_text().contains("Copied"),
        "copy feedback names the copied state"
    );

    let dir = temp_dir("chat-actions-hover");
    let (mut state, _recorder) = action_state(&dir);
    let sid = state.sessions()[0].id.clone();
    *state.raw().hovered = Some(format!("msg.act.1.{sid}.retry"));
    let runtime = runtime_for(state, SIZE);
    assert!(
        !runtime
            .tree_text()
            .contains(&format!("msg.act.1.{sid}.retry")),
        "retry is not a hover action"
    );

    let dir = temp_dir("chat-actions-edit");
    let (mut state, _recorder) = action_state(&dir);
    let sid = state.sessions()[0].id.clone();
    *state.raw().hovered = Some(format!("msg.act.0.{sid}.edit"));
    let runtime = runtime_for(state, SIZE);
    assert!(
        !runtime
            .tree_text()
            .contains(&format!("msg.act.0.{sid}.edit")),
        "user meta has no edit action"
    );
}
