//! Chat extras: find bar, message actions, link routing, queue/draft, unread and mentions.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::support::*;
use crate::model::Msg;
use crate::status::StatusKind;
use crate::*;
use lumen_input::KeyInput;

static OPENED_URLS: AtomicUsize = AtomicUsize::new(0);

fn record_open(url: &str) -> bool {
    OPENED_URLS.fetch_add(1, Ordering::Relaxed);
    url.starts_with("https://") || url.starts_with("http://")
}

fn chat_with_messages(tag: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    if let Some(session) = state.chats.sessions.first_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("alpha Beta"));
        session.messages.push(Msg::assistant("Beta gamma beta"));
    }
    state.select_center_chat();
    state.open_chat_find();
    (state, dir)
}

#[test]
fn chat_find_counts_steps_highlights_and_keeps_its_query() {
    let (mut state, _dir) = chat_with_messages("find");
    assert!(state.chat_find_is_open());
    assert_eq!(
        state.chat_find_bar().map(|bar| bar.summary),
        Some(String::new())
    );
    state.handle_key(KeyInput::Text("beta".into()));
    let bar = state.chat_find_bar().expect("bar open");
    assert_eq!(bar.query, "beta");
    assert_eq!(bar.match_count, 3);
    assert_eq!(bar.summary, "1/3");
    assert_eq!(state.chat_find_spans(0), vec![(6, 4, true)]);
    assert_eq!(
        state.chat_find_spans(1),
        vec![(0, 4, false), (11, 4, false)]
    );
    // Enter steps forward, Shift+Enter back (wraps), and each step asks for a reveal.
    let _ = state.take_chat_reveal(&state.active_session().expect("session").id);
    state.handle_key(KeyInput::Enter);
    assert_eq!(
        state.chat_find_bar().map(|bar| bar.summary),
        Some("2/3".into())
    );
    let session_id = state.active_session().expect("session").id.clone();
    assert_eq!(state.take_chat_reveal(&session_id), Some((1, 0)));
    assert_eq!(state.chat_find_spans(1), vec![(0, 4, true), (11, 4, false)]);
    state.handle_key(KeyInput::Newline);
    assert_eq!(
        state.chat_find_bar().map(|bar| bar.summary),
        Some("1/3".into())
    );
    state.handle_key(KeyInput::Down);
    state.handle_key(KeyInput::Down);
    state.handle_key(KeyInput::Up);
    assert_eq!(
        state.chat_find_bar().map(|bar| bar.summary),
        Some("2/3".into())
    );
    state.handle_key(KeyInput::Escape);
    assert!(!state.chat_find_is_open());
    assert!(state.chat_find_spans(0).is_empty());
    // Reopening selects the retained query and jumps to the first hit.
    state.open_chat_find();
    let bar = state.chat_find_bar().expect("bar open again");
    assert_eq!(bar.query, "beta");
    assert_eq!(bar.match_count, 3);
    assert_eq!(bar.summary, "1/3");
}

#[test]
fn open_chat_link_routes_web_files_and_refuses_other_schemes() {
    let (mut state, dir) = fresh_state("chat-links");
    state.transcript.chat_extras.link_opener = record_open;
    let before = OPENED_URLS.load(Ordering::Relaxed);
    state.open_chat_link("https://docs.invalid");
    assert_eq!(OPENED_URLS.load(Ordering::Relaxed), before + 1);
    assert!(state.status.contains("Opened"), "{}", state.status);
    let workspace = dir.join("workspace");
    let file = workspace.join("src").join("lib.rs");
    let _ = std::fs::create_dir_all(file.parent().expect("parent"));
    let _ = std::fs::write(&file, "one\ntwo\nthree\n");
    state.open_chat_link("src/lib.rs:2");
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path.ends_with("lib.rs"))
    });
    let viewer = state.preview.viewer.as_ref().expect("viewer opened");
    assert!(viewer.path.ends_with("lib.rs"), "{}", viewer.path);
    assert_eq!(viewer.selected_line, Some(1));
    let spaced = workspace.join("my file.txt");
    let _ = std::fs::write(&spaced, "hello\n");
    // The URL path starts with a slash; Windows paths start with a drive letter instead.
    let slash = if cfg!(windows) { "/" } else { "" };
    let encoded = format!(
        "file://{slash}{}",
        spaced.display().to_string().replace(' ', "%20")
    );
    state.open_chat_link(&encoded);
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path.ends_with("my file.txt"))
    });
    let viewer = state.preview.viewer.as_ref().expect("viewer opened");
    assert!(viewer.path.ends_with("my file.txt"), "{}", viewer.path);
    state.open_chat_link("mailto:someone@host.invalid");
    assert_eq!(state.status.kind(), StatusKind::Error);
    assert_eq!(OPENED_URLS.load(Ordering::Relaxed), before + 1);
}

#[test]
fn retry_message_restores_the_transcript_when_no_turn_starts() {
    let (mut state, _dir) = fresh_state("retry-message");
    if let Some(session) = state.chats.sessions.first_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("first"));
        session.messages.push(Msg::assistant("answer one"));
        session.messages.push(Msg::user("second"));
        session.messages.push(Msg::assistant("answer two"));
    }
    assert!(!state.retry_message(0), "user message is not retryable");
    assert!(state.can_retry_message(3));
    assert!(!state.retry_message(3), "no provider in the test setup");
    let session = state.active_session().expect("session");
    let texts: Vec<&str> = session
        .messages
        .iter()
        .map(|message| message.text.as_str())
        .collect();
    assert_eq!(texts, vec!["first", "answer one", "second", "answer two"]);
}

#[test]
fn edit_and_resend_moves_the_user_message_back_to_the_composer() {
    let (mut state, _dir) = fresh_state("edit-resend");
    if let Some(session) = state.chats.sessions.first_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("first"));
        session.messages.push(Msg::assistant("answer one"));
        session.messages.push(Msg::user("second"));
        session.messages.push(Msg::assistant("answer two"));
    }
    assert!(
        !state.edit_and_resend(1),
        "assistant message cannot be edited"
    );
    assert!(state.edit_and_resend(2));
    assert_eq!(state.composer.draft, "second");
    let texts: Vec<&str> = state
        .active_session()
        .expect("session")
        .messages
        .iter()
        .map(|message| message.text.as_str())
        .collect();
    assert_eq!(texts, vec!["first", "answer one"]);
}

#[test]
fn retry_sends_the_prompts_images_and_keeps_the_staged_ones() {
    let (mut state, _dir) = fresh_state("retry-images");
    assert!(state.add_fake_model("fake", "fake-model", |_, emit| {
        emit(lumen_provider::ChatEvent::Done { text: "ok".into() });
    }));
    state.models.provider = "fake".into();
    state.models.model = "fake-model".into();
    let image =
        |name: &str, body: &[u8]| lumen_provider::attachment_from_bytes(name, body).expect("png");
    let original = state.persist_turn_images(&[image("old.png", b"\x89PNG\r\n\x1a\nold")]);
    if state.chats.sessions.is_empty() {
        state.new_session();
    }
    let index = state.active_index();
    let mut prompt = Msg::user("look");
    prompt.images = original.clone();
    state.chats.sessions[index].messages = vec![prompt, Msg::assistant("seen")];
    state
        .composer
        .pending_images
        .push(image("staged.png", b"\x89PNG\r\n\x1a\nstaged"));
    assert!(state.retry_message(1));
    assert_eq!(state.chats.sessions[index].messages[0].images, original);
    assert_eq!(state.pending_images().len(), 1);
    assert_eq!(state.pending_images()[0].name, "staged.png");
}

/// `/retry` and the Retry button of a failed reply send the prompt again as it was sent: with
/// its own images, and without what is staged in the composer for the next message.
#[test]
fn retrying_a_failed_turn_sends_the_prompts_images_and_keeps_the_staged_ones() {
    let (mut state, _dir) = fresh_state("retry-last-images");
    assert!(state.add_fake_model("fake", "fake-model", |_, emit| {
        emit(lumen_provider::ChatEvent::Done { text: "ok".into() });
    }));
    state.models.provider = "fake".into();
    state.models.model = "fake-model".into();
    let image =
        |name: &str, body: &[u8]| lumen_provider::attachment_from_bytes(name, body).expect("png");
    let original = state.persist_turn_images(&[image("old.png", b"\x89PNG\r\n\x1a\nold")]);
    if state.chats.sessions.is_empty() {
        state.new_session();
    }
    let index = state.active_index();
    let mut prompt = Msg::user("look");
    prompt.images = original.clone();
    let mut failed = Msg::assistant("The provider refused the request.");
    failed.error = true;
    state.chats.sessions[index].messages = vec![prompt, failed];
    state
        .composer
        .pending_images
        .push(image("staged.png", b"\x89PNG\r\n\x1a\nstaged"));
    assert!(state.can_retry_last_turn());
    assert!(state.retry_last_turn());
    assert_eq!(
        state.chats.sessions[index].messages[0].images, original,
        "the retried prompt must carry the images of the first attempt"
    );
    assert_eq!(
        state.pending_images().len(),
        1,
        "the retry must not take the images staged for the next message"
    );
    assert_eq!(state.pending_images()[0].name, "staged.png");
}
