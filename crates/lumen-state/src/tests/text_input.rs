//! Composer, editor and picker text input on the shared `TextField` model: selection, chords,
//! multi-line growth, recall, pointer placement, Cmd+S and the unsaved/conflict prompts.

use lumen_input::{Chord, ChordKey, KeyInput};

use super::support::*;
use crate::editor::{EditPrompt, PendingAction, PromptChoice};
use crate::*;

fn type_text(state: &mut State, text: &str) {
    state.handle_key(KeyInput::Text(text.into()));
}

fn press(state: &mut State, c: Chord) -> bool {
    state.handle_chord(c)
}

// ---- composer ---------------------------------------------------------------------------------

#[test]
fn shift_enter_inserts_a_real_newline_and_paste_keeps_lines() {
    let (mut state, _dir) = fresh_state("ti-newline");
    type_text(&mut state, "one");
    state.handle_key(KeyInput::Newline);
    type_text(&mut state, "two");
    type_text(&mut state, "\nthree\r\nfour");
    assert_eq!(state.composer.draft, "one\ntwo\nthree\nfour");
    assert_eq!(state.composer.cursor, state.composer.draft.len());
}

#[test]
fn shift_arrows_select_and_typing_replaces_the_selection() {
    let (mut state, _dir) = fresh_state("ti-select");
    type_text(&mut state, "hello world");
    for _ in 0..5 {
        assert!(press(&mut state, chord(ChordKey::Left, true, false, false)));
    }
    assert_eq!(state.composer.fields.draft.selection(), Some(6..11));
    type_text(&mut state, "there");
    assert_eq!(state.composer.draft, "hello there");
    assert!(!state.composer.fields.draft.has_selection());
}

#[test]
fn alt_backspace_removes_the_previous_word_and_cmd_backspace_the_line_start() {
    let (mut state, _dir) = fresh_state("ti-delete");
    type_text(&mut state, "alpha beta\ngamma delta");
    assert!(press(
        &mut state,
        chord(ChordKey::Backspace, false, true, false)
    ));
    assert_eq!(state.composer.draft, "alpha beta\ngamma ");
    assert!(press(
        &mut state,
        chord(ChordKey::Backspace, false, false, true)
    ));
    assert_eq!(state.composer.draft, "alpha beta\n");
    assert!(press(&mut state, chord(ChordKey::Left, false, false, true)));
    assert_eq!(state.composer.cursor, "alpha beta\n".len());
    assert!(press(&mut state, chord(ChordKey::Up, false, false, true)));
    assert_eq!(state.composer.cursor, 0);
    assert!(press(&mut state, chord(ChordKey::Down, false, false, true)));
    assert_eq!(state.composer.cursor, state.composer.draft.len());
}

#[test]
fn select_all_and_undo_redo_use_one_coalesced_history() {
    let (mut state, _dir) = fresh_state("ti-undo");
    type_text(&mut state, "first");
    state.handle_key(KeyInput::SelectAll);
    assert_eq!(state.composer.fields.draft.selection(), Some(0..5));
    type_text(&mut state, "x");
    assert_eq!(state.composer.draft, "x");
    state.handle_key(KeyInput::Undo);
    assert_eq!(state.composer.draft, "first");
    state.handle_key(KeyInput::Redo);
    assert_eq!(state.composer.draft, "x");
}

#[test]
fn up_down_move_between_lines_and_recall_only_from_an_empty_draft() {
    let (mut state, _dir) = fresh_state("ti-recall");
    let index = state.active_index();
    state.chats.sessions[index]
        .messages
        .push(Msg::user("first prompt"));
    state.chats.sessions[index]
        .messages
        .push(Msg::assistant("answer"));
    state.chats.sessions[index]
        .messages
        .push(Msg::user("second prompt"));
    // Empty composer: Up walks back through sent prompts, Down walks forward and clears.
    state.handle_key(KeyInput::Up);
    assert_eq!(state.composer.draft, "second prompt");
    state.handle_key(KeyInput::Up);
    assert_eq!(state.composer.draft, "first prompt");
    state.handle_key(KeyInput::Up);
    assert_eq!(state.composer.draft, "first prompt", "stops at the oldest");
    state.handle_key(KeyInput::Down);
    assert_eq!(state.composer.draft, "second prompt");
    state.handle_key(KeyInput::Down);
    assert_eq!(state.composer.draft, "");
    // A typed draft is never replaced: Up only moves the caret.
    type_text(&mut state, "typed\nlines");
    let before = state.composer.draft.clone();
    state.handle_key(KeyInput::Up);
    assert_eq!(state.composer.draft, before);
    assert!(
        (3..=5).contains(&state.composer.cursor),
        "same visual column on the first line: {}",
        state.composer.cursor
    );
    state.handle_key(KeyInput::Up);
    assert_eq!(
        state.composer.cursor, 0,
        "first line: caret goes to the start"
    );
    state.handle_key(KeyInput::Up);
    assert_eq!(state.composer.draft, before, "no recall over a typed draft");
}

// ---- picker query -----------------------------------------------------------------------------

// ---- terminal ---------------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn escape_in_a_live_terminal_reaches_the_shell() {
    let (mut state, dir) = fresh_state("ti-term-esc");
    let out = dir.join("typed.bin");
    let script = dir.join("sink.sh");
    let ready = dir.join("ready");
    // `ready` is touched after `stty`: keys sent earlier would arrive in cooked mode and never reach `cat`.
    let body = format!(
        "#!/bin/sh\nstty raw -echo\n: > '{}'\ncat > '{}'\n",
        ready.display(),
        out.display()
    );
    std::fs::write(&script, body).expect("write sink script");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("chmod sink script");
    let path = script.to_str().expect("utf-8 script path");
    let session =
        match lumen_terminal::terminal::TerminalSession::spawn_program(&state.ws.cwd, path, 20, 80)
        {
            Ok(session) => session,
            Err(error) => panic!("cannot spawn a pty (is /dev/ptmx available?): {error}"),
        };
    state.terms.term.session = Some(session);
    state.show_center(CenterTab::Terminal);
    assert!(
        wait_until(|| ready.exists()),
        "the sink script never reached raw mode"
    );
    state.handle_key(KeyInput::Escape);
    state.handle_key(KeyInput::Text("q".into()));
    assert_eq!(
        state.center_tab(),
        CenterTab::Terminal,
        "Esc must not leave the terminal"
    );
    assert!(wait_until(
        || std::fs::read(&out).is_ok_and(|bytes| bytes == b"\x1bq")
    ));
    // Readline-style chords reach the shell too.
    assert!(press(&mut state, chord(ChordKey::Left, false, true, false)));
}

// ---- editor -----------------------------------------------------------------------------------

#[test]
fn editor_types_space_enter_and_indents_like_a_text_editor() {
    let (mut state, _dir) = editing_state("ti-editor-keys", "fn main() {}\n");
    type_text(&mut state, "// edited ");
    assert!(state.wants_text_input());
    assert_eq!(
        state.code.editor.as_ref().map(|e| e.text.as_str()),
        Some("// edited fn main() {}\n")
    );
    state.handle_key(KeyInput::Newline);
    state.handle_key(KeyInput::Enter);
    type_text(&mut state, "a b");
    assert_eq!(
        state.code.editor.as_ref().map(|e| e.text.as_str()),
        Some("// edited \n\na bfn main() {}\n")
    );
    assert!(state.code.editor.as_ref().is_some_and(|e| e.dirty));
}

#[test]
fn escape_with_unsaved_edits_asks_instead_of_dropping_them() {
    let (mut state, _dir) = editing_state("ti-editor-esc", "one\n");
    type_text(&mut state, "X");
    state.handle_key(KeyInput::Escape);
    assert_eq!(
        state.edit_prompt(),
        Some(&EditPrompt::Unsaved(PendingAction::LeaveEdit))
    );
    state.resolve_edit_prompt(PromptChoice::Cancel);
    assert!(state.code.edit_mode && state.edit_prompt().is_none());
    state.handle_key(KeyInput::Escape);
    state.resolve_edit_prompt(PromptChoice::Discard);
    assert!(!state.code.edit_mode && state.code.editor.is_none());
    assert_eq!(
        state
            .preview
            .viewer
            .as_ref()
            .map(|v| v.lines.as_ref().clone()),
        Some(vec!["one".to_owned()].into())
    );
}

#[test]
fn opening_another_file_while_dirty_offers_save_discard_cancel() {
    let (mut state, dir) = editing_state("ti-editor-open", "one\n");
    let _ = std::fs::write(dir.join("workspace/other.rs"), "other\n");
    type_text(&mut state, "X");
    state.open_file("other.rs");
    assert!(state.status.contains("Unsaved edits"), "{}", state.status);
    assert_eq!(
        state.edit_prompt(),
        Some(&EditPrompt::Unsaved(PendingAction::Open("other.rs".into())))
    );
    // Cancel keeps everything.
    state.resolve_edit_prompt(PromptChoice::Cancel);
    assert!(state.code.editor.as_ref().is_some_and(|e| e.dirty));
    // Save writes the file, then opens the other one.
    state.open_file("other.rs");
    state.resolve_edit_prompt(PromptChoice::Save);
    assert_eq!(
        std::fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default(),
        "Xone\n"
    );
    assert!(wait_until(|| {
        state.tick();
        state
            .preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.path.ends_with("other.rs"))
    }));
    // Discard drops the edits then opens.
    state.open_file("note.rs");
    assert!(wait_until(|| {
        state.tick();
        state
            .preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.path.ends_with("note.rs"))
    }));
    state.enter_edit_mode();
    type_text(&mut state, "Y");
    state.open_file("other.rs");
    state.resolve_edit_prompt(PromptChoice::Discard);
    assert_eq!(
        std::fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default(),
        "Xone\n"
    );
    assert!(state.code.editor.is_none());
}

#[test]
fn back_to_files_with_dirty_edits_prompts_and_discard_closes() {
    let (mut state, _dir) = editing_state("ti-editor-back", "one\n");
    type_text(&mut state, "X");
    state.close_viewer();
    assert!(
        state.preview.viewer.is_some(),
        "viewer stays until the user decides"
    );
    assert_eq!(
        state.edit_prompt(),
        Some(&EditPrompt::Unsaved(PendingAction::CloseViewer))
    );
    state.resolve_edit_prompt(PromptChoice::Discard);
    assert!(state.preview.viewer.is_none() && state.code.editor.is_none());
}

#[test]
fn disk_conflict_raises_a_banner_with_overwrite_and_reload() {
    let (mut state, dir) = editing_state("ti-editor-conflict", "one\n");
    type_text(&mut state, "mine ");
    let file = dir.join("workspace/note.rs");
    let _ = std::fs::write(&file, "theirs changed on disk\n");
    assert!(press(
        &mut state,
        chord(ChordKey::Char('s'), false, false, true)
    ));
    assert_eq!(state.edit_prompt(), Some(&EditPrompt::Conflict));
    assert!(state.status.contains("changed on disk"));
    state.resolve_edit_prompt(PromptChoice::Reload);
    assert_eq!(
        state.code.editor.as_ref().map(|e| e.text.as_str()),
        Some("theirs changed on disk\n")
    );
    assert!(state.edit_prompt().is_none());
    state.handle_chord(chord(ChordKey::Up, false, false, true));
    type_text(&mut state, "mine ");
    let _ = std::fs::write(&file, "theirs again, longer\n");
    state.save_editor(false);
    assert_eq!(state.edit_prompt(), Some(&EditPrompt::Conflict));
    state.resolve_edit_prompt(PromptChoice::Overwrite);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap_or_default(),
        "mine theirs changed on disk\n"
    );
}

// ---- Korean composition (macOS 2-set: ㅁㅜ → 무, ㅅㅡ → 스) ----------------------------------

#[test]
fn korean_preedit_and_commit_compose_without_stray_jamo() {
    let (mut state, _dir) = fresh_state("ti-hangul");
    for (preedit, commit) in [(["ㅁ", "무"], "무"), (["ㅅ", "스"], "스")] {
        for step in preedit {
            state.handle_key(KeyInput::Preedit(step.into()));
            assert_eq!(state.composer.preedit, step);
        }
        state.handle_key(KeyInput::Text(commit.into()));
        assert_eq!(state.composer.preedit, "");
    }
    assert_eq!(state.composer.draft, "무스");
    assert_eq!(state.composer.cursor, "무스".len());
}

// ---- shared dialog / panel fields -------------------------------------------------------------
