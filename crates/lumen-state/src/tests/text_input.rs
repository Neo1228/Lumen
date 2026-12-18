//! Composer, editor and picker text input on the shared `TextField` model: selection, chords,
//! multi-line growth, recall, pointer placement, Cmd+S and the unsaved/conflict prompts.

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::support::*;
use crate::editor::{EditPrompt, PendingAction, PromptChoice};
use crate::*;

fn chord(key: ChordKey, shift: bool, alt: bool, cmd: bool) -> Chord {
    Chord {
        key,
        mods: ChordMods { shift, alt, cmd },
    }
}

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
    assert_eq!(state.draft, "one\ntwo\nthree\nfour");
    assert_eq!(state.cursor, state.draft.len());
}

#[test]
fn shift_arrows_select_and_typing_replaces_the_selection() {
    let (mut state, _dir) = fresh_state("ti-select");
    type_text(&mut state, "hello world");
    for _ in 0..5 {
        assert!(press(&mut state, chord(ChordKey::Left, true, false, false)));
    }
    assert_eq!(state.fields.draft.selection(), Some(6..11));
    type_text(&mut state, "there");
    assert_eq!(state.draft, "hello there");
    assert!(!state.fields.draft.has_selection());
}

#[test]
fn alt_backspace_removes_the_previous_word_and_cmd_backspace_the_line_start() {
    let (mut state, _dir) = fresh_state("ti-delete");
    type_text(&mut state, "alpha beta\ngamma delta");
    assert!(press(
        &mut state,
        chord(ChordKey::Backspace, false, true, false)
    ));
    assert_eq!(state.draft, "alpha beta\ngamma ");
    assert!(press(
        &mut state,
        chord(ChordKey::Backspace, false, false, true)
    ));
    assert_eq!(state.draft, "alpha beta\n");
    assert!(press(&mut state, chord(ChordKey::Left, false, false, true)));
    assert_eq!(state.cursor, "alpha beta\n".len());
    assert!(press(&mut state, chord(ChordKey::Up, false, false, true)));
    assert_eq!(state.cursor, 0);
    assert!(press(&mut state, chord(ChordKey::Down, false, false, true)));
    assert_eq!(state.cursor, state.draft.len());
}

#[test]
fn select_all_and_undo_redo_use_one_coalesced_history() {
    let (mut state, _dir) = fresh_state("ti-undo");
    type_text(&mut state, "first");
    state.handle_key(KeyInput::SelectAll);
    assert_eq!(state.fields.draft.selection(), Some(0..5));
    type_text(&mut state, "x");
    assert_eq!(state.draft, "x");
    state.handle_key(KeyInput::Undo);
    assert_eq!(state.draft, "first");
    state.handle_key(KeyInput::Redo);
    assert_eq!(state.draft, "x");
}

#[test]
fn up_down_move_between_lines_and_recall_only_from_an_empty_draft() {
    let (mut state, _dir) = fresh_state("ti-recall");
    let index = state.active_index();
    state.sessions[index]
        .messages
        .push(Msg::user("first prompt"));
    state.sessions[index]
        .messages
        .push(Msg::assistant("answer"));
    state.sessions[index]
        .messages
        .push(Msg::user("second prompt"));
    // Empty composer: Up walks back through sent prompts, Down walks forward and clears.
    state.handle_key(KeyInput::Up);
    assert_eq!(state.draft, "second prompt");
    state.handle_key(KeyInput::Up);
    assert_eq!(state.draft, "first prompt");
    state.handle_key(KeyInput::Up);
    assert_eq!(state.draft, "first prompt", "stops at the oldest");
    state.handle_key(KeyInput::Down);
    assert_eq!(state.draft, "second prompt");
    state.handle_key(KeyInput::Down);
    assert_eq!(state.draft, "");
    // A typed draft is never replaced: Up only moves the caret.
    type_text(&mut state, "typed\nlines");
    let before = state.draft.clone();
    state.handle_key(KeyInput::Up);
    assert_eq!(state.draft, before);
    assert!(
        (3..=5).contains(&state.cursor),
        "same visual column on the first line: {}",
        state.cursor
    );
    state.handle_key(KeyInput::Up);
    assert_eq!(state.cursor, 0, "first line: caret goes to the start");
    state.handle_key(KeyInput::Up);
    assert_eq!(state.draft, before, "no recall over a typed draft");
}

#[test]
fn recalled_multi_line_prompt_keeps_up_down_for_the_caret() {
    let (mut state, _dir) = fresh_state("ti-recall-multi");
    let index = state.active_index();
    state.sessions[index].messages.push(Msg::user("older"));
    state.sessions[index]
        .messages
        .push(Msg::user("line a\nline b"));
    state.handle_key(KeyInput::Up);
    assert_eq!(state.draft, "line a\nline b");
    state.handle_key(KeyInput::Up);
    assert_eq!(
        state.draft, "line a\nline b",
        "caret moves up inside the prompt"
    );
    assert!(state.cursor < "line a\n".len());
    state.handle_key(KeyInput::Up);
    assert_eq!(state.draft, "older", "first line: now it recalls");
}

#[test]
fn composer_pointer_places_the_caret_with_the_shared_geometry() {
    let (mut state, _dir) = fresh_state("ti-click");
    type_text(&mut state, "hello world\nsecond line");
    let (x, y, _) = state.composer_text_origin().expect("composer visible");
    let width = composer_measure("hello ");
    state.handle_pointer_down(x + width + 1.0, y + 5.0, Some("composer".into()));
    assert_eq!(state.cursor, "hello ".len());
    state.handle_pointer_up(x, y, Some("composer".into()));
    // Second row, far right: end of the row.
    state.handle_pointer_down(x + 400.0, y + 25.0, Some("composer".into()));
    assert_eq!(state.cursor, state.draft.len());
    state.handle_pointer_up(x, y, Some("composer".into()));
    // Left of the text: start of the row.
    state.handle_pointer_down(x - 3.0, y + 25.0, Some("composer".into()));
    assert_eq!(state.cursor, "hello world\n".len());
}

#[test]
fn dragging_in_the_composer_selects_and_a_double_click_selects_a_word() {
    let (mut state, _dir) = fresh_state("ti-drag");
    type_text(&mut state, "alpha beta gamma");
    let (x, y, _) = state.composer_text_origin().expect("composer visible");
    state.handle_pointer_down(
        x + composer_measure("alpha ") + 1.0,
        y + 5.0,
        Some("composer".into()),
    );
    state.handle_pointer_move(x + composer_measure("alpha beta") + 1.0, y + 5.0);
    state.handle_pointer_up(x, y, Some("composer".into()));
    assert_eq!(state.fields.draft.selection(), Some(6..10));
    // Double click on "gamma".
    let at = x + composer_measure("alpha beta ") + 8.0;
    state.handle_pointer_down(at, y + 5.0, Some("composer".into()));
    state.handle_pointer_up(at, y + 5.0, Some("composer".into()));
    state.handle_pointer_down(at, y + 5.0, Some("composer".into()));
    state.handle_pointer_up(at, y + 5.0, Some("composer".into()));
    assert_eq!(state.fields.draft.selection(), Some(11..16));
}

#[test]
fn composer_scrolls_to_keep_the_caret_line_visible() {
    let (mut state, _dir) = fresh_state("ti-scroll");
    type_text(&mut state, &"row\n".repeat(60));
    assert!(
        state.fields.scroll > 0.0,
        "caret at the end scrolls the field"
    );
    state.handle_chord(chord(ChordKey::Up, false, false, true));
    assert_eq!(state.fields.scroll, 0.0, "caret at the start scrolls back");
}

#[test]
fn wants_text_input_follows_the_focused_target() {
    let (mut state, _dir) = fresh_state("ti-wants");
    assert!(state.wants_text_input(), "composer with nothing focused");
    state.on_focus_key(Some("ctrl.mode"));
    assert!(
        !state.wants_text_input(),
        "a focused chip keeps Space for itself"
    );
    state.on_focus_key(Some("composer"));
    assert!(state.wants_text_input());
    state.set_picker(PickerKind::Commands);
    state.on_focus_key(Some("picker.row.0"));
    assert!(state.wants_text_input(), "a query picker is text input");
    state.handle_key(KeyInput::Escape);
    state.set_picker(PickerKind::Efforts);
    assert!(
        state.wants_text_input(),
        "a list picker needs Enter and Space too, or they press the focused button"
    );
}

// ---- picker query -----------------------------------------------------------------------------

#[test]
fn picker_query_uses_the_model_for_words_and_undo() {
    let (mut state, _dir) = fresh_state("ti-picker");
    state.set_picker(PickerKind::Commands);
    type_text(&mut state, "open the file");
    assert!(press(
        &mut state,
        chord(ChordKey::Backspace, false, true, false)
    ));
    assert_eq!(state.picker_query, "open the ");
    assert!(press(
        &mut state,
        chord(ChordKey::Backspace, false, false, true)
    ));
    assert_eq!(state.picker_query, "");
    state.handle_key(KeyInput::Undo);
    assert_eq!(state.picker_query, "open the ");
    type_text(&mut state, "a\nb");
    assert_eq!(
        state.picker_query, "open the ab",
        "control characters never enter a query"
    );
}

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
        match lumen_terminal::terminal::TerminalSession::spawn_program(&state.cwd, path, 20, 80) {
            Ok(session) => session,
            Err(error) => panic!("cannot spawn a pty (is /dev/ptmx available?): {error}"),
        };
    state.term.session = Some(session);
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
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("// edited fn main() {}\n")
    );
    state.handle_key(KeyInput::Newline);
    state.handle_key(KeyInput::Enter);
    type_text(&mut state, "a b");
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("// edited \n\na bfn main() {}\n")
    );
    assert!(state.editor.as_ref().is_some_and(|e| e.dirty));
}

#[test]
fn editor_enter_keeps_the_indent() {
    let (mut state, _dir) = editing_state("ti-editor-indent", "    body\n");
    state.handle_chord(chord(ChordKey::End, false, false, false));
    state.handle_key(KeyInput::Enter);
    type_text(&mut state, "x");
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("    body\n    x\n")
    );
}

#[test]
fn editor_selection_chords_and_cmd_a() {
    let (mut state, _dir) = editing_state("ti-editor-sel", "one two three\n");
    assert!(press(&mut state, chord(ChordKey::Right, true, true, false)));
    assert_eq!(state.editor.as_ref().and_then(|e| e.anchor), Some(0));
    assert_eq!(state.editor.as_ref().map(|e| e.cursor), Some(3));
    type_text(&mut state, "1");
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("1 two three\n")
    );
    state.handle_key(KeyInput::SelectAll);
    let marks = state.editor_marks().expect("marks");
    assert_eq!(marks.selection, Some(((0, 0), (1, 0))));
    state.handle_key(KeyInput::Backspace);
    assert_eq!(state.editor.as_ref().map(|e| e.text.as_str()), Some(""));
    state.handle_key(KeyInput::Undo);
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("1 two three\n")
    );
}

#[test]
fn editor_click_places_the_caret_and_cmd_s_saves() {
    let (mut state, dir) = editing_state("ti-editor-click", "alpha\nbeta gamma\n");
    let widths = state.layout_widths();
    let left = state.viewport.0 - widths.inspector + 50.0;
    // Click on line 1 ("beta gamma"), after "beta ".
    let x = left + editor::editor_measure("beta ") + 1.0;
    state.handle_pointer_down(x, 100.0, Some("edit.1.0.10".into()));
    state.handle_pointer_up(x, 100.0, Some("edit.1.0.10".into()));
    assert_eq!(
        state.editor.as_ref().map(|e| e.cursor),
        Some("alpha\nbeta ".len())
    );
    type_text(&mut state, "X ");
    assert!(press(
        &mut state,
        chord(ChordKey::Char('s'), false, false, true)
    ));
    assert!(state.status.starts_with("Saved"), "status={}", state.status);
    let on_disk = std::fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default();
    assert_eq!(on_disk, "alpha\nbeta X gamma\n");
    assert!(state.edit_mode, "saving keeps editing");
}

#[test]
fn editor_drag_extends_the_selection_over_hovered_rows() {
    let (mut state, _dir) = editing_state("ti-editor-drag", "alpha\nbeta gamma\n");
    let widths = state.layout_widths();
    let left = state.viewport.0 - widths.inspector + 50.0;
    state.handle_pointer_down(left + 1.0, 100.0, Some("edit.0.0.5".into()));
    state.set_hover(Some("edit.1.0.10".into()));
    state.handle_pointer_move(left + editor::editor_measure("beta") + 1.0, 120.0);
    state.handle_pointer_up(left, 120.0, Some("edit.1.0.10".into()));
    assert_eq!(state.editor.as_ref().and_then(|e| e.anchor), Some(0));
    assert_eq!(
        state.editor.as_ref().map(|e| e.cursor),
        Some("alpha\nbeta".len())
    );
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
    assert!(state.edit_mode && state.edit_prompt().is_none());
    state.handle_key(KeyInput::Escape);
    state.resolve_edit_prompt(PromptChoice::Discard);
    assert!(!state.edit_mode && state.editor.is_none());
    assert_eq!(
        state.viewer.as_ref().map(|v| v.lines.clone()),
        Some(vec!["one".to_owned()])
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
    assert!(state.editor.as_ref().is_some_and(|e| e.dirty));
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
            .viewer
            .as_ref()
            .is_some_and(|v| v.path.ends_with("other.rs"))
    }));
    // Discard drops the edits then opens.
    state.open_file("note.rs");
    assert!(wait_until(|| {
        state.tick();
        state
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
    assert!(state.editor.is_none());
}

#[test]
fn back_to_files_with_dirty_edits_prompts_and_discard_closes() {
    let (mut state, _dir) = editing_state("ti-editor-back", "one\n");
    type_text(&mut state, "X");
    state.close_viewer();
    assert!(
        state.viewer.is_some(),
        "viewer stays until the user decides"
    );
    assert_eq!(
        state.edit_prompt(),
        Some(&EditPrompt::Unsaved(PendingAction::CloseViewer))
    );
    state.resolve_edit_prompt(PromptChoice::Discard);
    assert!(state.viewer.is_none() && state.editor.is_none());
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
        state.editor.as_ref().map(|e| e.text.as_str()),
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

fn press_ext(state: &mut State, x: f32, y: f32, key: &str, shift: bool, clicks: u8) {
    state.handle_pointer_down_ext(lumen_input::PointerDown {
        x,
        y,
        key: Some(key.into()),
        mods: ChordMods {
            shift,
            alt: false,
            cmd: false,
        },
        clicks,
    });
    state.handle_pointer_up(x, y, Some(key.into()));
}

#[test]
fn shift_click_extends_the_composer_selection() {
    let (mut state, _dir) = fresh_state("ti-shift-click");
    type_text(&mut state, "alpha beta gamma");
    let (x, y, _) = state.composer_text_origin().expect("composer visible");
    press_ext(
        &mut state,
        x + composer_measure("alpha ") + 1.0,
        y + 5.0,
        "composer",
        false,
        1,
    );
    assert_eq!(state.cursor, "alpha ".len());
    press_ext(
        &mut state,
        x + composer_measure("alpha beta") + 1.0,
        y + 5.0,
        "composer",
        true,
        1,
    );
    assert_eq!(state.fields.draft.selection(), Some(6..10));
}

#[test]
fn shift_click_extends_the_editor_selection() {
    let (mut state, _dir) = editing_state("ti-editor-shift", "alpha\nbeta gamma\n");
    let widths = state.layout_widths();
    let left = state.viewport.0 - widths.inspector + 50.0;
    press_ext(&mut state, left + 1.0, 100.0, "edit.0.0.5", false, 1);
    let x = left + editor::editor_measure("beta") + 1.0;
    press_ext(&mut state, x, 120.0, "edit.1.0.10", true, 1);
    assert_eq!(state.editor.as_ref().and_then(|e| e.anchor), Some(0));
    assert_eq!(
        state.editor.as_ref().map(|e| e.cursor),
        Some("alpha\nbeta".len())
    );
}

// ---- Korean composition (macOS 2-set: ㅁㅜ → 무, ㅅㅡ → 스) ----------------------------------

#[test]
fn korean_preedit_and_commit_compose_without_stray_jamo() {
    let (mut state, _dir) = fresh_state("ti-hangul");
    for (preedit, commit) in [(["ㅁ", "무"], "무"), (["ㅅ", "스"], "스")] {
        for step in preedit {
            state.handle_key(KeyInput::Preedit(step.into()));
            assert_eq!(state.preedit, step);
        }
        state.handle_key(KeyInput::Text(commit.into()));
        assert_eq!(state.preedit, "");
    }
    assert_eq!(state.draft, "무스");
    assert_eq!(state.cursor, "무스".len());
}

// ---- shared dialog / panel fields -------------------------------------------------------------

fn report_box(state: &State, key: &str, x: f32, y: f32, w: f32, font: f32) {
    state.report_field_box(
        key,
        FieldBox {
            x,
            y,
            w,
            h: 18.0,
            font,
        },
    );
}

fn measure_at(text: &str, font: f32) -> f32 {
    lumen_input::measure_text(text, font, false, false)
}

#[test]
fn settings_field_click_drag_double_click_and_preedit() {
    let (mut state, _dir) = fresh_state("ti-settings-field");
    state.show_settings();
    state.settings_focus_field(SettingsField::Search);
    report_box(&state, "settings.field.search", 100.0, 50.0, 200.0, 13.0);
    type_text(&mut state, "alpha beta gamma");
    assert_eq!(state.settings_ui().query(), "alpha beta gamma");
    let x = 100.0 + measure_at("alpha ", 13.0) + 1.0;
    press_ext(&mut state, x, 58.0, "settings.field.search", false, 1);
    assert_eq!(
        state
            .settings_ui()
            .field(SettingsField::Search)
            .map(|f| f.caret()),
        Some("alpha ".len())
    );
    // Drag-select "beta": move with the pointer while the button is down.
    state.handle_pointer_down_ext(lumen_input::PointerDown {
        x,
        y: 58.0,
        key: Some("settings.field.search".into()),
        mods: ChordMods::default(),
        clicks: 1,
    });
    let end = 100.0 + measure_at("alpha beta", 13.0) + 1.0;
    state.handle_pointer_move(end, 58.0);
    state.handle_pointer_up(end, 58.0, Some("settings.field.search".into()));
    assert_eq!(
        state
            .settings_ui()
            .field(SettingsField::Search)
            .and_then(|f| f.selection()),
        Some(6..10)
    );
    // Double click on "gamma" selects the word.
    let gamma = 100.0 + measure_at("alpha beta ", 13.0) + 6.0;
    press_ext(&mut state, gamma, 58.0, "settings.field.search", false, 1);
    press_ext(&mut state, gamma, 58.0, "settings.field.search", false, 2);
    assert_eq!(
        state
            .settings_ui()
            .field(SettingsField::Search)
            .and_then(|f| f.selection()),
        Some(11..16)
    );
    // Korean composition stays inside the field and commits at the caret.
    state.settings_focus_field(SettingsField::McpName);
    report_box(&state, "settings.field.mcp-name", 100.0, 90.0, 200.0, 13.0);
    press_ext(&mut state, 100.0, 98.0, "settings.field.mcp-name", false, 1);
    for step in ["ㅁ", "무"] {
        state.handle_key(KeyInput::Preedit(step.into()));
        assert_eq!(state.settings_ui().preedit(), step);
    }
    assert_eq!(state.preedit, "", "the composer keeps no composition");
    state.handle_key(KeyInput::Text("무".into()));
    assert_eq!(state.settings_ui().text(SettingsField::McpName), "무");
    assert_eq!(state.settings_ui().preedit(), "");
}

#[test]
fn agent_field_click_places_caret_and_shows_preedit() {
    let (mut state, _dir) = fresh_state("ti-agent-field");
    state.open_agent_catalog();
    state.begin_agent_edit("claude", AgentField::Args);
    report_box(&state, "agents.claude.field.args", 100.0, 40.0, 200.0, 12.0);
    type_text(&mut state, "alpha beta");
    let x = 100.0 + measure_at("alpha ", 12.0) + 1.0;
    press_ext(&mut state, x, 48.0, "agents.claude.field.args", false, 1);
    assert_eq!(
        state
            .field_by_key("agents.claude.field.args")
            .map(|f| f.caret()),
        Some("alpha ".len())
    );
    state.handle_key(KeyInput::Preedit("스".into()));
    assert_eq!(state.agent_edit_preedit(), "스");
    let display = field_display(
        state
            .field_by_key("agents.claude.field.args")
            .expect("field"),
        true,
    );
    assert_eq!(display.text, "alpha 스beta");
    assert_eq!(display.caret, "alpha 스".len());
    state.handle_key(KeyInput::Text("스".into()));
    assert_eq!(state.agent_edit_preedit(), "");
    assert_eq!(
        state.agent_editing().map(|(_, _, text)| text.to_owned()),
        Some("alpha 스beta".to_owned())
    );
}

#[test]
fn new_workspace_and_onboarding_fields_click_and_compose() {
    let (mut state, dir) = fresh_state("ti-dialog-field");
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    let _ = std::process::Command::new("git")
        .args(["init", "-q"])
        .arg(&repo)
        .status();
    state.set_workspace(&repo);
    state.open_new_workspace();
    assert_eq!(state.nav_overlay(), NavOverlay::NewWorkspace);
    type_text(&mut state, "feature-name");
    report_box(&state, "newws.name", 60.0, 100.0, 300.0, 13.0);
    let x = 60.0 + measure_at("feature", 13.0) + 1.0;
    press_ext(&mut state, x, 108.0, "newws.name", false, 1);
    state.handle_key(KeyInput::Preedit("ㅈ".into()));
    let name = state.field_by_key("newws.name").expect("name field");
    assert_eq!(name.preedit(), "ㅈ");
    let display = field_display(name, true);
    assert_eq!(display.text, "featureㅈ-name");
    assert_eq!(display.caret, "featureㅈ".len());
    state.handle_key(KeyInput::Text("지".into()));
    assert_eq!(
        state
            .field_by_key("newws.name")
            .map(|f| f.text().to_owned()),
        Some("feature지-name".to_owned())
    );
    state.close_nav_overlay();

    // Onboarding folder field: preedit at the caret, Backspace drops the composition.
    state.open_onboarding();
    state.onboarding_go(OnboardingStep::Folder);
    report_box(&state, "onboarding.folder", 40.0, 80.0, 300.0, 13.0);
    state.handle_key(KeyInput::Preedit("무".into()));
    assert_eq!(
        state.field_by_key("onboarding.folder").map(|f| f.preedit()),
        Some("무")
    );
    state.handle_key(KeyInput::Backspace);
    assert_eq!(
        state.field_by_key("onboarding.folder").map(|f| f.preedit()),
        Some("")
    );
    assert_eq!(
        state
            .field_by_key("onboarding.folder")
            .map(|f| f.text().to_owned()),
        Some(state.cwd.to_string_lossy().into_owned())
    );
    let _ = dir;
}

#[test]
fn focused_field_caret_rect_follows_the_reported_box() {
    let (mut state, _dir) = fresh_state("ti-field-ime");
    state.show_settings();
    state.settings_focus_field(SettingsField::McpName);
    report_box(&state, "settings.field.mcp-name", 100.0, 90.0, 200.0, 13.0);
    type_text(&mut state, "abc");
    let (x, y, w, h) = state.focused_field_caret_rect().expect("caret rect");
    assert!((x - (100.0 + measure_at("abc", 13.0))).abs() < 0.5);
    assert_eq!((y, w, h), (90.0, 1.5, 18.0));
    assert_ne!(
        state.composer_caret_rect().map(|r| r.0),
        Some(x),
        "the candidate window follows the field, not the composer"
    );
}

#[test]
fn editor_click_hit_metrics_follow_editor_font_size() {
    let (mut state, _dir) = editing_state("ti-editor-font-hit", "alpha\nbeta gamma\n");
    let widths = state.layout_widths();
    let left = state.viewport.0 - widths.inspector + 50.0;
    let after_space = "alpha\nbeta ".len();
    // At 20 px the space after "beta" sits at 20px metrics; clicking there places the caret
    // after the space instead of using the fixed 13px metric.
    state.set_editor_font_size(20.0);
    let x = left + editor::editor_measure_at("beta ", 20.0) + 1.0;
    state.handle_pointer_down(x, 100.0, Some("edit.1.0.10".into()));
    state.handle_pointer_up(x, 100.0, Some("edit.1.0.10".into()));
    assert_eq!(state.editor.as_ref().map(|e| e.cursor), Some(after_space));

    // At the same x the 13 px metric lands after the space; at 20 px the wider glyphs put the
    // caret earlier inside "beta".
    let x13 = left + editor::editor_measure_at("beta ", 13.0) + 1.0;
    state.set_editor_font_size(20.0);
    state.handle_pointer_down(x13, 100.0, Some("edit.1.0.10".into()));
    state.handle_pointer_up(x13, 100.0, Some("edit.1.0.10".into()));
    let at20 = state.editor.as_ref().map(|e| e.cursor).unwrap_or(0);
    assert!(at20 < after_space, "20 px click lands inside beta: {at20}");

    // A fresh state at the default 13 px places the caret after the space at the same x.
    let (mut state13, _dir13) = editing_state("ti-editor-font-hit-13", "alpha\nbeta gamma\n");
    let widths13 = state13.layout_widths();
    let left13 = state13.viewport.0 - widths13.inspector + 50.0;
    let x13_default = left13 + editor::editor_measure_at("beta ", 13.0) + 1.0;
    state13.handle_pointer_down(x13_default, 100.0, Some("edit.1.0.10".into()));
    state13.handle_pointer_up(x13_default, 100.0, Some("edit.1.0.10".into()));
    assert_eq!(state13.editor.as_ref().map(|e| e.cursor), Some(after_space));
}
