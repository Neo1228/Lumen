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
    if let Some(session) = state.sessions.first_mut() {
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
fn chat_find_reports_no_results_and_resets_on_session_change() {
    let (mut state, _dir) = chat_with_messages("find-empty");
    state.handle_key(KeyInput::Text("zzzz".into()));
    let bar = state.chat_find_bar().expect("bar open");
    assert_eq!(bar.match_count, 0);
    assert_eq!(bar.summary, "No results");
    state.handle_key(KeyInput::Backspace);
    state.handle_key(KeyInput::Backspace);
    state.handle_key(KeyInput::Backspace);
    state.handle_key(KeyInput::Backspace);
    state.handle_key(KeyInput::Text("alpha".into()));
    assert_eq!(
        state.chat_find_bar().map(|bar| bar.summary),
        Some("1/1".into())
    );
    state.new_session();
    let bar = state.chat_find_bar().expect("bar open");
    assert_eq!(bar.match_count, 0);
    assert_eq!(bar.summary, "No results");
    state.close_chat_find();
}

#[test]
fn open_chat_link_routes_web_files_and_refuses_other_schemes() {
    let (mut state, dir) = fresh_state("chat-links");
    state.chat_extras.link_opener = record_open;
    let before = OPENED_URLS.load(Ordering::Relaxed);
    state.open_chat_link("https://example.com/docs");
    assert_eq!(OPENED_URLS.load(Ordering::Relaxed), before + 1);
    assert!(state.status.contains("Opened"), "{}", state.status);
    let workspace = dir.join("workspace");
    let file = workspace.join("src").join("lib.rs");
    let _ = std::fs::create_dir_all(file.parent().expect("parent"));
    let _ = std::fs::write(&file, "one\ntwo\nthree\n");
    state.open_chat_link("src/lib.rs:2");
    wait_for(&mut state, |s| {
        s.viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path.ends_with("lib.rs"))
    });
    let viewer = state.viewer.as_ref().expect("viewer opened");
    assert!(viewer.path.ends_with("lib.rs"), "{}", viewer.path);
    assert_eq!(viewer.selected_line, Some(1));
    let spaced = workspace.join("my file.txt");
    let _ = std::fs::write(&spaced, "hello\n");
    let encoded = format!(
        "file://{}",
        spaced.display().to_string().replace(' ', "%20")
    );
    state.open_chat_link(&encoded);
    wait_for(&mut state, |s| {
        s.viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path.ends_with("my file.txt"))
    });
    let viewer = state.viewer.as_ref().expect("viewer opened");
    assert!(viewer.path.ends_with("my file.txt"), "{}", viewer.path);
    state.open_chat_link("mailto:someone@example.com");
    assert_eq!(state.status.kind(), StatusKind::Error);
    assert_eq!(OPENED_URLS.load(Ordering::Relaxed), before + 1);
}

#[test]
fn copy_feedback_tracks_the_pressed_button_and_clipboard() {
    let clipboard = install_clipboard_double();
    let (mut state, _dir) = fresh_state("copy-feedback");
    state.copy_with_feedback("hello", "message", "msg.act.0.s.copy");
    assert!(state.copy_feedback("msg.act.0.s.copy"));
    assert!(!state.copy_feedback("msg.act.1.s.copy"));
    assert_eq!(clipboard.copied(), vec!["hello".to_owned()]);
}

#[test]
fn busy_composer_queues_plain_prompts_and_marks_the_pending_draft() {
    let (mut state, _dir) = fresh_state("queue");
    state.simulate_turn(None);
    assert!(state.busy());
    state.handle_key(KeyInput::Text("next question".into()));
    assert!(state.chat_draft_pending());
    assert_eq!(state.chat_queued_count(), 0);
    state.submit_from_composer();
    assert_eq!(state.chat_queued_count(), 1);
    assert_eq!(
        state.chat_queued_preview().as_deref(),
        Some("next question")
    );
    assert!(state.draft.is_empty());
    assert!(!state.chat_draft_pending());
    state.end_simulated_turn();
}

#[test]
fn retry_message_restores_the_transcript_when_no_turn_starts() {
    let (mut state, _dir) = fresh_state("retry-message");
    if let Some(session) = state.sessions.first_mut() {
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
    if let Some(session) = state.sessions.first_mut() {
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
    assert_eq!(state.draft, "second");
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
fn unread_count_tracks_messages_arrived_while_scrolled_up() {
    let (mut state, _dir) = fresh_state("unread");
    state.mark_chat_at_bottom();
    state.scroll_up = 80.0;
    state.mark_chat_scrolled_away();
    if let Some(session) = state.sessions.first_mut() {
        session.messages.push(Msg::user("new one"));
        session.messages.push(Msg::assistant("new two"));
    }
    assert_eq!(state.chat_unread_count(), 2);
    state.jump_latest();
    assert_eq!(state.chat_unread_count(), 0);
}

#[test]
fn message_navigation_steps_through_non_empty_messages_and_requests_reveal() {
    let (mut state, _dir) = fresh_state("nav");
    if let Some(session) = state.sessions.first_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("first"));
        session.messages.push(Msg::assistant(""));
        session.messages.push(Msg::assistant("second"));
    }
    let session_id = state.active_session().expect("session").id.clone();
    let _ = state.take_chat_reveal(&session_id);
    state.step_chat_message(1);
    assert_eq!(state.chat_focused_message(), Some(0));
    assert_eq!(state.take_chat_reveal(&session_id), Some((0, 0)));
    state.step_chat_message(1);
    assert_eq!(state.chat_focused_message(), Some(2));
    assert_eq!(state.take_chat_reveal(&session_id), Some((2, 0)));
    state.step_chat_message(-1);
    assert_eq!(state.chat_focused_message(), Some(0));
    assert_eq!(state.take_chat_reveal(&session_id), Some((0, 0)));
}

#[test]
fn navigation_chords_run_the_step_actions_and_move_the_focus() {
    let (mut state, _dir) = fresh_state("nav-chord");
    if let Some(session) = state.sessions.first_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("one"));
        session.messages.push(Msg::assistant("two"));
        session.messages.push(Msg::assistant("three"));
    }
    let next = state.keys.map.chords("chat.nextMessage")[0];
    let previous = state.keys.map.chords("chat.previousMessage")[0];
    assert!(state.handle_chord(next));
    assert_eq!(state.chat_focused_message(), Some(0));
    assert!(state.handle_chord(next));
    assert_eq!(state.chat_focused_message(), Some(1));
    assert!(state.handle_chord(previous));
    assert_eq!(state.chat_focused_message(), Some(0));
}

#[test]
fn dropped_paths_are_attached_as_composer_mentions() {
    let (mut state, dir) = fresh_state("drop-mentions");
    let workspace = dir.join("workspace");
    let file = workspace.join("src").join("lib.rs");
    let _ = std::fs::create_dir_all(file.parent().expect("parent"));
    let _ = std::fs::write(&file, "fn main() {}\n");
    state.set_workspace(&workspace);
    state.handle_key(KeyInput::Text("check".into()));
    state.attach_dropped_path(&file);
    assert_eq!(state.draft, "check @src/lib.rs ");
    assert_eq!(draft_mentions(&state.draft), vec!["src/lib.rs".to_owned()]);
    assert!(state.status.contains("Attached"), "{}", state.status);
    state.attach_dropped_path(&file);
    assert_eq!(draft_mentions(&state.draft).len(), 2);
}

#[test]
fn export_transcript_is_reachable_from_the_palette_and_the_slash_command() {
    let (mut state, dir) = fresh_state("export-reach");
    state.select_center_chat();
    let command = state
        .filtered_palette_commands()
        .into_iter()
        .find(|command| command.id == "export")
        .expect("palette export command");
    assert_eq!(command.label, "Export transcript");
    state.execute_palette_command("export");
    assert!(state.has_pending_io());
    settle(&mut state);
    let exported = dir.join("data").join("exports");
    let files: Vec<_> = std::fs::read_dir(&exported)
        .map(|entries| entries.flatten().collect())
        .unwrap_or_default();
    assert_eq!(files.len(), 1, "palette export wrote the transcript");
    state.handle_command("/export notes/out.md");
    assert!(state.has_pending_io());
    settle(&mut state);
    assert!(dir.join("workspace").join("notes").join("out.md").is_file());
}
