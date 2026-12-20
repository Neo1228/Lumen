//! Round 7 live-QA regressions (state side).

use std::fs;
use std::sync::mpsc;

use lumen_provider::{ChatEvent, HarnessMode};

use super::support::*;
use crate::model::{Msg, RoleKind};
use crate::status::StatusMessage;
use crate::types::PickerKind;
use crate::*;

fn streaming_state(tag: &str) -> (State, TestDir, mpsc::Sender<ChatEvent>) {
    let (mut state, dir) = fresh_state(tag);
    state.new_session();
    let index = state.active_index();
    if let Some(session) = state.sessions.get_mut(index) {
        session.messages.push(Msg::user("hello"));
        session.messages.push(Msg::assistant(""));
    }
    let msg_index = state.sessions[index].messages.len() - 1;
    let (tx, rx) = mpsc::channel::<ChatEvent>();
    state.script_turn((index, msg_index), rx);
    (state, dir, tx)
}

fn last_msg(state: &State) -> Msg {
    state
        .active_session()
        .and_then(|s| s.messages.last().cloned())
        .expect("last message")
}

#[test]
fn error_turn_shows_friendly_cause_without_thought_label() {
    let (mut state, dir, tx) = streaming_state("r7-error");
    let _ = tx.send(ChatEvent::Error(
        "API error: HTTP 500: upstream boom".into(),
    ));
    state.tick();
    let msg = last_msg(&state);
    assert!(msg.error);
    assert!(msg.text.contains("service is busy"), "{}", msg.text);
    assert!(msg.text.contains("HTTP 500"), "{}", msg.text);
    assert!(!msg.text.contains("401"));
    assert_eq!(
        msg.thought_secs, None,
        "no `Thought for` on an errored turn"
    );
    assert!(state.can_retry_last_turn());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn error_after_reasoning_keeps_the_thought_label() {
    let (mut state, dir, tx) = streaming_state("r7-error-thought");
    let _ = tx.send(ChatEvent::Thought("hmm".into()));
    let _ = tx.send(ChatEvent::Error("HTTP 429: slow down".into()));
    state.tick();
    let msg = last_msg(&state);
    assert!(msg.text.contains("rate-limited"));
    assert!(msg.thought_secs.is_some());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn retry_without_a_model_keeps_the_failed_turn_and_reports() {
    let (mut state, dir, tx) = streaming_state("r7-retry");
    let _ = tx.send(ChatEvent::Error("HTTP 402: usage_limit".into()));
    state.tick();
    assert!(state.can_retry_last_turn());
    assert!(!state.retry_last_turn());
    let roles: Vec<RoleKind> = state
        .active_session()
        .map(|s| s.messages.iter().map(|m| m.role).collect())
        .unwrap_or_default();
    assert_eq!(
        roles,
        [RoleKind::User, RoleKind::Assistant, RoleKind::Assistant]
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn retry_is_unavailable_for_a_clean_transcript() {
    let (mut state, dir) = fresh_state("r7-noretry");
    state.new_session();
    assert!(!state.can_retry_last_turn());
    state.handle_command("/retry");
    assert_eq!(state.status, "Nothing to retry");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn command_palette_closes_the_worker_sheet() {
    let (mut state, dir) = fresh_state("r7-sheet-palette");
    state.open_worker_sheet(2);
    state.handle_key(lumen_input::KeyInput::CommandPalette);
    assert_eq!(state.picker, PickerKind::Commands);
    assert!(
        state.worker_sheet.is_none(),
        "sheet must not cover the palette"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn export_goes_to_the_data_dir_not_the_workspace_and_notes_once() {
    let (mut state, dir) = fresh_state("r7-export");
    state.new_session();
    state.push_system("hello");
    state.handle_command("/export");
    assert!(
        state.has_pending_io(),
        "the write runs off the UI thread; the note arrives on tick"
    );
    settle(&mut state);
    let notes = state
        .active_session()
        .map(|s| {
            s.messages
                .iter()
                .filter(|m| m.text.starts_with("Exported "))
                .count()
        })
        .unwrap_or(0);
    assert_eq!(notes, 1);
    let exported = dir.join("data").join("exports");
    let files: Vec<_> = fs::read_dir(&exported)
        .map(|rd| rd.flatten().collect())
        .unwrap_or_default();
    assert_eq!(files.len(), 1, "one export in the data dir");
    let workspace_files: Vec<_> = fs::read_dir(dir.join("workspace"))
        .map(|rd| rd.flatten().collect())
        .unwrap_or_default();
    assert!(workspace_files.is_empty(), "workspace stays clean");
    state.handle_command("/export notes/out.md");
    settle(&mut state);
    assert!(dir.join("workspace/notes/out.md").is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn quitting_mid_turn_persists_the_partial_answer_as_interrupted() {
    let (state, dir, tx) = streaming_state("r7-quit");
    let data = dir.join("data");
    let _ = tx.send(ChatEvent::Delta("partial answer".into()));
    drop(state); // the exit path: `Drop` interrupts the turn and flushes
    let reopened = State::new_with_data_dir(data);
    let msg = reopened
        .sessions
        .iter()
        .flat_map(|s| s.messages.iter())
        .find(|m| m.role == RoleKind::Assistant)
        .cloned()
        .expect("assistant message");
    assert!(msg.text.starts_with("partial answer"), "{}", msg.text);
    assert!(msg.text.contains("/retry"));
    assert!(msg.error);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn load_marks_a_prompt_without_reply_as_interrupted() {
    let (mut state, dir) = fresh_state("r7-repair");
    let data = dir.join("data");
    state.new_session();
    if let Some(session) = state.active_session_mut() {
        session.messages.push(Msg::user("SLOW quitmid"));
        session.messages.push(Msg::assistant(""));
    }
    state.save_now();
    state.flush_saves();
    let reopened = State::new_with_data_dir(data);
    let last = reopened
        .sessions
        .iter()
        .find_map(|s| s.messages.last().filter(|m| m.role == RoleKind::Assistant))
        .cloned()
        .expect("assistant row");
    assert!(last.error);
    assert!(last.text.contains("/retry"));
    let _ = fs::remove_dir_all(&dir);
}

fn labels(rows: &[MenuEntry]) -> Vec<&str> {
    rows.iter().map(|row| row.label.as_str()).collect()
}

#[test]
fn session_menu_follows_thread_menu_order() {
    let (mut state, dir) = fresh_state("r7-session-menu");
    state.new_session();
    let rows = state.context_menu_entries("session.0");
    assert_eq!(
        labels(&rows),
        [
            "Open",
            "Copy Path",
            "Copy Title",
            "Mark Unread",
            "Fork Session",
            "Rename",
            "Delete Session"
        ]
    );
    assert!(rows[1].separator_before && rows[3].separator_before && rows[6].destructive);
    // A session that no longer exists falls back to the app menu, like any unknown key.
    assert_eq!(
        labels(&state.context_menu_entries("session.99")),
        labels(&state.context_menu_entries("viewer.line.3"))
    );
    state.run_menu_action(MenuAction::ToggleSessionRead(0));
    let rows = state.context_menu_entries("session.0");
    assert_eq!(rows[3].label, "Mark Read");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn deleting_another_session_keeps_the_active_one() {
    let (mut state, dir) = fresh_state("r7-delete-other");
    state.new_session();
    state.new_session();
    state.new_session();
    state.select_session(2);
    let keep = state.active_session().map(|s| s.id.clone());
    state.run_menu_action(MenuAction::DeleteSession(0));
    assert_eq!(state.active_session().map(|s| s.id.clone()), keep);
    state.run_menu_action(MenuAction::DeleteSession(2));
    assert_eq!(state.active_session().map(|s| s.id.clone()), keep);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn file_and_folder_menus_follow_explorer_order() {
    let (state, dir) = fresh_state("r7-file-menu");
    let file = state.context_menu_entries("file.docs/a.md");
    let reveal = if cfg!(target_os = "macos") {
        "Reveal in Finder"
    } else if cfg!(windows) {
        "Reveal in File Explorer"
    } else {
        "Open Containing Folder"
    };
    assert_eq!(
        labels(&file),
        [
            "New File",
            "New Folder",
            "Copy Path",
            "Copy Relative Path",
            "Copy File to Clipboard",
            "Duplicate",
            "View File",
            "Open Markdown Preview",
            "Open in",
            reveal,
            "Rename",
            "Delete"
        ]
    );
    assert_eq!(file[0].action, MenuAction::NewFile("docs".into()));
    let folder = state.context_menu_entries("dir.docs");
    assert_eq!(
        labels(&folder),
        [
            "New File",
            "New Folder",
            "Copy Path",
            "Copy Relative Path",
            "Open in Terminal",
            "Open in",
            reveal,
            "Rename",
            "Delete"
        ]
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn file_operations_stay_inside_the_workspace() {
    let (mut state, dir) = fresh_state("r7-fileops");
    let ws = dir.join("workspace");
    state.handle_command("/newfile notes/a.txt");
    settle(&mut state);
    assert!(ws.join("notes/a.txt").is_file());
    state.handle_command("/newfile notes/a.txt");
    settle(&mut state);
    assert!(state.status.contains("already exists"), "{}", state.status);
    state.handle_command("/mv notes/a.txt notes/b.txt");
    settle(&mut state);
    assert!(ws.join("notes/b.txt").is_file() && !ws.join("notes/a.txt").exists());
    state.run_menu_action(MenuAction::DuplicateFile("notes/b.txt".into()));
    assert!(wait_until(|| {
        state.tick();
        !state.has_pending_io()
    }));
    assert!(ws.join("notes/b copy.txt").is_file());
    state.handle_command("/rm notes");
    settle(&mut state);
    assert!(ws.join("notes").is_dir(), "non-empty folder needs -r");
    state.handle_command("/rm -r notes");
    settle(&mut state);
    assert!(!ws.join("notes").exists());
    state.handle_command("/rm ../outside");
    settle(&mut state);
    assert!(
        state.status.contains("inside the workspace"),
        "{}",
        state.status
    );
    state.handle_command("/mv a /etc/x");
    settle(&mut state);
    assert!(
        state.status.contains("inside the workspace"),
        "{}",
        state.status
    );
    state.run_menu_action(MenuAction::DeletePath {
        path: "x.txt".into(),
        is_dir: false,
    });
    assert_eq!(state.draft, "/rm x.txt");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn selection_pickers_start_on_the_current_value() {
    let (mut state, dir) = fresh_state("r7-picker-index");
    state.mode = HarnessMode::Full;
    state.set_picker(PickerKind::Modes);
    assert_eq!(state.picker_index, 2);
    state.set_picker(PickerKind::Modes);
    state.set_picker(PickerKind::Commands);
    assert_eq!(state.picker_index, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn finished_turn_in_the_watched_session_is_not_unread() {
    let (mut state, dir, tx) = streaming_state("r7-watched");
    let _ = tx.send(ChatEvent::Done { text: "ok".into() });
    state.tick();
    assert_eq!(state.unread_count(), 0, "watched turn leaves no unread dot");
    assert!(!state.inbox.is_empty(), "record is kept");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stale_status_text_returns_to_ready() {
    let (mut state, dir) = fresh_state("r7-status-age");
    state.status = StatusMessage::info("Scout #1 running · task");
    state.tick();
    assert_eq!(state.status, "Scout #1 running · task");
    state.backdate_status(60);
    assert!(state.tick());
    assert_eq!(state.status, "Ready");
    state.simulate_turn(None);
    state.status = StatusMessage::info("Thinking…");
    state.tick();
    state.backdate_status(60);
    state.tick();
    assert_eq!(state.status, "Thinking…", "busy turns keep their status");
    state.end_simulated_turn();
    let _ = fs::remove_dir_all(&dir);
}

/// One line of 10px-wide chars starting at x=100, `top`..`top+20`.
pub(super) fn line(msg: usize, start: usize, len: usize, top: f32) -> SelectableLine {
    SelectableLine {
        msg,
        start,
        len,
        top,
        bottom: top + 20.0,
        edges: (0..=len).map(|i| 100.0 + 10.0 * i as f32).collect(),
    }
}

pub(super) fn selection_state(tag: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    state.new_session();
    if let Some(session) = state.active_session_mut() {
        session.messages.push(Msg::user("hello world"));
        session
            .messages
            .push(Msg::assistant("**bold** text\n\nsecond _para_"));
    }
    // Plain: msg0 "hello world"; msg1 "bold text\n\nsecond para".
    state.report_selectable_lines(vec![
        line(0, 0, 11, 0.0),
        line(1, 0, 9, 40.0),
        line(1, 11, 11, 60.0),
    ]);
    (state, dir)
}

#[test]
fn drag_selects_rendered_text_within_a_message() {
    let (mut state, dir) = selection_state("r7-select-one");
    assert_eq!(
        state.message_plain_text(1).as_deref(),
        Some("bold text\n\nsecond para")
    );
    assert!(state.selection_pointer_down(124.0, 5.0)); // before char 2
    assert!(state.selection_pointer_move(174.0, 5.0)); // after char 7
    state.selection_pointer_up();
    assert_eq!(state.chat_selection_text().as_deref(), Some("llo w"));
    assert_eq!(state.selection_columns(0, 0, 11), Some((2, 7)));
    assert_eq!(state.selection_columns(1, 0, 9), None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn drag_across_messages_and_lines_copies_in_document_order() {
    let (mut state, dir) = selection_state("r7-select-many");
    // Start inside msg1 line 2, drag up into msg0: reversed anchor/head still copies in order.
    assert!(state.selection_pointer_down(140.0, 65.0)); // "seco|nd"
    assert!(state.selection_pointer_move(150.0, 5.0)); // msg0 col 5
    assert_eq!(
        state.chat_selection_text().as_deref(),
        Some(" world\n\nbold text\n\nseco")
    );
    assert_eq!(state.selection_columns(1, 0, 9), Some((0, 9)));
    assert_eq!(state.selection_columns(1, 11, 11), Some((0, 4)));
    // Dragging below the last line clamps to its end.
    assert!(state.selection_pointer_move(500.0, 900.0));
    assert_eq!(state.chat_selection_text().as_deref(), Some("nd para"));
    state.selection_pointer_up();
    // A new press away from text clears it.
    assert!(!state.selection_pointer_down(5.0, 500.0));
    assert!(!state.has_chat_selection());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn click_without_drag_clears_and_select_all_covers_everything() {
    let (mut state, dir) = selection_state("r7-select-all");
    assert!(state.selection_pointer_down(125.0, 5.0));
    state.selection_pointer_up();
    assert!(!state.has_chat_selection(), "a plain click selects nothing");
    state.chat_select_all();
    assert_eq!(
        state.chat_selection_text().as_deref(),
        Some("hello world\n\nbold text\n\nsecond para")
    );
    state.select_session(0);
    assert!(!state.has_chat_selection(), "switching sessions drops it");
    let _ = fs::remove_dir_all(&dir);
}
