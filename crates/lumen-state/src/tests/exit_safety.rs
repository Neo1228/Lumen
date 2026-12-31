use super::support::streaming_state;
use super::support::*;
use crate::model::Msg;
use crate::model::RoleKind;
use crate::*;
use lumen_provider::ChatEvent;
use std::fs;

#[test]
fn close_asks_about_unsaved_text_and_save_all_writes_it() {
    let (mut state, dir) = editing_state("exit-safety", "old\n");
    let editor = state.code.editor.as_mut().expect("editor");
    editor.text = "new\n".to_owned();
    editor.dirty = true;

    assert!(!state.allow_close(), "dirty text must veto the close");
    assert!(matches!(
        state.confirm_state().map(|confirm| &confirm.kind),
        Some(ConfirmKind::QuitUnsaved)
    ));
    state.quit_saving_all();
    let file = dir.join("workspace/note.rs");
    assert_eq!(fs::read_to_string(file).expect("read"), "new\n");
    assert!(state.allow_close());
}

#[test]
fn close_asks_before_stopping_a_running_turn() {
    let (mut state, _dir) = fresh_state("exit-turn");
    assert!(state.allow_close(), "nothing is running yet");

    state.new_session();
    state.simulate_turn(None);
    assert!(!state.allow_close(), "a running turn must veto the close");
    assert!(matches!(
        state.confirm_state().map(|confirm| &confirm.kind),
        Some(ConfirmKind::QuitBusy)
    ));
    state.confirm_cancel();
    state.end_simulated_turn();
    assert!(state.allow_close());
}

#[test]
fn switching_workspace_asks_about_a_dirty_background_tab() {
    let (mut state, dir) = editing_state("switch-safety", "old\n");
    let other_file = dir.join("workspace/other.rs");
    fs::write(&other_file, "x\n").expect("write");
    state.open_file("other.rs");
    settle(&mut state);
    state.switch_editor_tab(0);
    let editor = state.code.editor.as_mut().expect("editor");
    editor.text = "new\n".to_owned();
    editor.dirty = true;
    state.switch_editor_tab(1);
    assert!(
        state
            .editor_tabs()
            .iter()
            .any(|tab| tab.dirty && !tab.active)
    );
    let other = dir.join("elsewhere");
    fs::create_dir_all(&other).expect("dir");
    let before = state.ws.cwd.clone();

    state.set_workspace(&other);
    assert_eq!(state.ws.cwd, before, "the switch must wait for an answer");
    assert!(matches!(
        state.confirm_state().map(|confirm| &confirm.kind),
        Some(ConfirmKind::SwitchUnsaved { .. })
    ));
    state.switch_saving_all();
    assert_ne!(state.ws.cwd, before);
    let saved = fs::read_to_string(dir.join("workspace/note.rs")).expect("read");
    assert_eq!(saved, "new\n");
}

#[test]
fn a_deleted_session_comes_back_in_place() {
    let (mut state, _dir) = fresh_state("delete-undo");
    state.new_session();
    state.new_session();
    let ids =
        |state: &State| -> Vec<String> { state.sessions().iter().map(|s| s.id.clone()).collect() };
    let before = ids(&state);
    state.delete_session_at(1);
    assert_eq!(ids(&state).len(), before.len() - 1);
    assert!(state.undo_session_delete());
    assert_eq!(ids(&state), before);
    assert!(!state.undo_session_delete());
}

#[test]
fn quitting_mid_turn_persists_the_partial_answer_as_interrupted() {
    let (state, dir, tx) = streaming_state("r7-quit");
    let data = dir.join("data");
    let _ = tx.send(ChatEvent::Delta("partial answer".into()));
    drop(state); // the exit path: `Drop` interrupts the turn and flushes
    let reopened = State::new_with_data_dir(data);
    let msg = reopened
        .chats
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
        .chats
        .sessions
        .iter()
        .find_map(|s| s.messages.last().filter(|m| m.role == RoleKind::Assistant))
        .cloned()
        .expect("assistant row");
    assert!(last.error);
    assert!(last.text.contains("/retry"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn quitting_with_jobs_in_flight_drops_them_cleanly() {
    let (mut state, dir) = editing_state("quit-jobs", "let a = 1;\n");
    state.code.tools.format_runner = gated_upper;
    state.palette.index_runner = gated_index;
    state.handle_command("/format");
    state.open_quick_picker_query("zzz");
    assert!(state.has_pending_io());
    // Workers finish on their own threads.
    state.quit_as_the_app_does();
    release(&dir.join("workspace"));
    assert_eq!(
        lumen_core::jobs::wait_idle(lumen_common::testutil::CEILING),
        Ok(())
    );
}

#[test]
fn jobs_of_the_launch_that_outlive_the_quit_do_not_remake_the_data_folder() {
    let dir = TestDir::new("exit-late-jobs");
    let data = dir.join("data");
    lumen_core::jobs::hold_workers(true);
    let state = State::new_with_data_dir(data.clone());
    assert!(state.terms.term.restore_job.is_some(), "a job is held");
    state.quit_as_the_app_does();
    fs::remove_dir_all(&data).expect("the data folder goes");
    lumen_core::jobs::hold_workers(false);
    assert_eq!(
        lumen_core::jobs::wait_idle(lumen_common::testutil::CEILING),
        Ok(())
    );
    assert!(!data.exists(), "a late job made the data folder again");
}
