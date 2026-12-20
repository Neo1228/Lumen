//! The non-Vim editor from the key path: find / replace, go to line, comment toggle, auto-indent,
//! undo grouping, file formats and the file changing on disk.

use std::fs;
use std::time::Duration;

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::support::*;
use crate::editor::BarKind;
use crate::*;

fn chord(ch: char, shift: bool, alt: bool) -> Chord {
    Chord {
        key: ChordKey::Char(ch),
        mods: ChordMods {
            shift,
            alt,
            cmd: true,
        },
    }
}

fn type_text(state: &mut State, text: &str) {
    for ch in text.chars() {
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
}

fn text(state: &State) -> String {
    state
        .editor
        .as_ref()
        .map(|e| e.text.clone())
        .unwrap_or_default()
}

fn caret(state: &State) -> usize {
    state.editor.as_ref().map_or(0, |e| e.cursor)
}

#[test]
fn find_walks_matches_with_wraparound_and_reports_the_position() {
    let (mut state, _dir) = editing_state("depth-find", "let foo = 1;\nlet Foo = foo;\n");
    assert!(
        state.handle_chord(chord('f', false, false)),
        "Cmd+F opens the bar"
    );
    type_text(&mut state, "foo");
    let bar = state.editor_bar().expect("bar open");
    assert_eq!(
        (bar.total, bar.current),
        (3, Some(1)),
        "typing selects the first match from the caret"
    );
    assert_eq!(state.editor.as_ref().and_then(|e| e.anchor), Some(4));
    state.handle_key(KeyInput::Enter);
    assert_eq!(
        caret(&state),
        "let foo = 1;\nlet Foo".len(),
        "case-insensitive by default"
    );
    state.handle_key(KeyInput::Enter);
    state.handle_key(KeyInput::Enter);
    assert!(state.status.contains("wrapped"), "{}", state.status);
    assert_eq!(caret(&state), "let foo".len());
    state.handle_key(KeyInput::Newline);
    assert_eq!(
        state.editor_bar().and_then(|b| b.current),
        Some(3),
        "Shift+Enter steps back"
    );
    assert!(
        state.handle_chord(chord('c', false, true)),
        "Cmd+Opt+C toggles case"
    );
    assert_eq!(state.editor_bar().map(|b| b.total), Some(2));
    state.handle_key(KeyInput::Escape);
    assert!(
        state.editor_bar().is_none() && state.edit_mode,
        "Esc closes the bar, not the editor"
    );
}

#[test]
fn replace_one_and_replace_all_with_regex_captures_are_single_undo_steps() {
    let (mut state, _dir) = editing_state("depth-replace", "a1 b22 c333\n");
    assert!(state.handle_chord(chord('f', false, true)));
    assert_eq!(
        state.editor_bar().map(|b| b.bar.kind),
        Some(BarKind::Replace)
    );
    assert!(state.handle_chord(chord('r', false, true)), "regex mode");
    type_text(&mut state, r"(\d+)");
    state.handle_key(KeyInput::Tab);
    type_text(&mut state, "<$1>");
    state.handle_key(KeyInput::Enter);
    assert_eq!(
        text(&state),
        "a<1> b22 c333\n",
        "Enter in the replacement field replaces the current match"
    );
    let all = Chord {
        key: ChordKey::Enter,
        mods: ChordMods {
            shift: false,
            alt: false,
            cmd: true,
        },
    };
    assert!(state.handle_chord(all));
    assert_eq!(text(&state), "a<<1>> b<22> c<333>\n");
    state.handle_key(KeyInput::Escape);
    state.handle_key(KeyInput::Undo);
    assert_eq!(
        text(&state),
        "a<1> b22 c333\n",
        "replace all undoes as one step"
    );
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "a1 b22 c333\n");
}

#[test]
fn a_bad_regex_shows_the_reason_instead_of_matching_nothing_silently() {
    let (mut state, _dir) = editing_state("depth-badre", "abc\n");
    state.handle_chord(chord('f', false, false));
    state.handle_chord(chord('r', false, true));
    type_text(&mut state, "(");
    assert!(
        state
            .editor_bar()
            .is_some_and(|b| b.bar.error.as_deref() == Some("unclosed `(`"))
    );
}

#[test]
fn go_to_line_accepts_line_and_column_and_clamps() {
    let (mut state, _dir) = editing_state("depth-goto", "one\ntwo\nthree\n");
    state.handle_chord(chord('l', false, false));
    type_text(&mut state, "2:3x");
    state.handle_key(KeyInput::Enter);
    assert_eq!(caret(&state), "one\ntw".len());
    assert!(state.status.starts_with("Line 2 of 3"), "{}", state.status);
    state.handle_chord(chord('l', false, false));
    type_text(&mut state, "99");
    state.handle_key(KeyInput::Enter);
    assert_eq!(
        caret(&state),
        "one\ntwo\n".len(),
        "past the end clamps to the last line"
    );
}

#[test]
fn cmd_slash_toggles_line_comments_for_the_selection_and_for_a_single_line() {
    let (mut state, _dir) = editing_state("depth-comment", "fn a() {\n    b();\n    c();\n}\n");
    state.handle_key(KeyInput::Down);
    assert!(state.handle_chord(chord('/', false, false)));
    assert_eq!(text(&state), "fn a() {\n    // b();\n    c();\n}\n");
    state.handle_key(KeyInput::SelectAll);
    state.handle_chord(chord('/', false, false));
    assert_eq!(
        text(&state),
        "// fn a() {\n//     // b();\n//     c();\n// }\n"
    );
    state.handle_chord(chord('/', false, false));
    assert_eq!(
        text(&state),
        "fn a() {\n    // b();\n    c();\n}\n",
        "a fully commented selection uncomments"
    );
    for _ in 0..3 {
        state.handle_key(KeyInput::Undo);
    }
    assert_eq!(
        text(&state),
        "fn a() {\n    b();\n    c();\n}\n",
        "each toggle is one undo step"
    );
}

#[test]
fn enter_keeps_indent_opens_blocks_and_closing_brackets_step_back() {
    let (mut state, _dir) = editing_state("depth-indent", "fn a() {}\n");
    state.handle_key(KeyInput::End);
    state.handle_key(KeyInput::Left);
    state.handle_key(KeyInput::Enter);
    assert_eq!(
        text(&state),
        "fn a() {\n    \n}\n",
        "caret between a bracket pair: body on its own line"
    );
    assert_eq!(caret(&state), "fn a() {\n    ".len());
    type_text(&mut state, "x;");
    state.handle_key(KeyInput::Enter);
    type_text(&mut state, "}");
    assert_eq!(
        text(&state),
        "fn a() {\n    x;\n}\n}\n",
        "typing a closing brace on an indent-only line dedents it"
    );
}

#[test]
fn indentation_follows_the_file_tabs_or_the_detected_width() {
    let (mut state, _dir) = editing_state("depth-tabs", "fn a() {\n\tb();\n\t\tc();\n}\n");
    state.handle_key(KeyInput::Down);
    state.handle_key(KeyInput::Home);
    state.handle_key(KeyInput::Tab);
    assert_eq!(
        text(&state),
        "fn a() {\n\t\tb();\n\t\tc();\n}\n",
        "a tab-indented file indents with tabs"
    );
    state.handle_key(KeyInput::BackTab);
    assert_eq!(text(&state), "fn a() {\n\tb();\n\t\tc();\n}\n");
    let (mut state, _dir) = editing_state("depth-spaces", "a\n  b\n    c\n  d\n");
    state.handle_key(KeyInput::Tab);
    assert_eq!(text(&state), "  a\n  b\n    c\n  d\n", "two-space file");
}

#[test]
fn a_pause_in_typing_starts_a_new_undo_step() {
    let (mut state, _dir) = editing_state("depth-pause", "\n");
    state.store.clock.freeze();
    type_text(&mut state, "abc");
    state.store.clock.advance(Duration::from_millis(1500));
    type_text(&mut state, "def");
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "abc\n", "the second burst undoes alone");
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "\n");
}

#[test]
fn crlf_files_keep_crlf_through_an_edit_and_a_save() {
    let (mut state, dir) = fresh_state("depth-crlf");
    fs::write(dir.join("workspace/win.txt"), b"one\r\ntwo\r\n").expect("fixture");
    state.open_file("win.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    assert_eq!(text(&state), "one\ntwo\n", "the buffer is LF");
    state.handle_key(KeyInput::Down);
    state.handle_key(KeyInput::End);
    state.handle_key(KeyInput::Enter);
    type_text(&mut state, "three");
    state.save_editor(false);
    assert_eq!(
        fs::read(dir.join("workspace/win.txt")).unwrap_or_default(),
        b"one\r\ntwo\r\nthree\r\n"
    );
}

#[test]
fn a_file_that_changes_on_disk_is_followed_when_clean_and_asks_when_dirty() {
    let (mut state, dir) = editing_state("depth-disk", "one\n");
    state.store.clock.freeze();
    state.store.clock.advance(Duration::from_millis(1100));
    fs::write(dir.join("workspace/note.rs"), "from outside\n").expect("write");
    assert!(state.poll_editor_disk());
    assert_eq!(
        text(&state),
        "from outside\n",
        "a clean buffer follows the file"
    );
    assert!(state.status.contains("reloaded"), "{}", state.status);

    type_text(&mut state, "X");
    state.store.clock.advance(Duration::from_millis(1100));
    fs::write(dir.join("workspace/note.rs"), "changed again\n").expect("write");
    assert!(state.poll_editor_disk());
    assert_eq!(
        state.edit_prompt(),
        Some(&EditPrompt::Conflict),
        "a dirty buffer asks before anything is overwritten"
    );
    assert!(text(&state).starts_with('X'), "nothing was thrown away");
    state.resolve_edit_prompt(PromptChoice::Reload);
    assert_eq!(text(&state), "changed again\n");
}

#[test]
fn compare_opens_a_disk_versus_buffer_diff_and_keeps_the_conflict_prompt() {
    let (mut state, dir) = editing_state("depth-compare", "one\ntwo\n");
    type_text(&mut state, "X");
    state.store.clock.advance(Duration::from_millis(1100));
    fs::write(dir.join("workspace/note.rs"), "one\nTWO\n").expect("write");
    assert!(state.poll_editor_disk());
    assert_eq!(state.edit_prompt(), Some(&EditPrompt::Conflict));

    state.resolve_edit_prompt(PromptChoice::Compare);
    assert_eq!(
        state.edit_prompt(),
        Some(&EditPrompt::Conflict),
        "the choice is still pending"
    );
    wait_for(&mut state, |s| {
        s.diff().is_some_and(|d| {
            matches!(d.source, crate::DiffSource::Compare(_)) && d.load == crate::DiffLoad::Ready
        })
    });
    let diff = state.diff().expect("diff");
    assert_eq!(diff.path, "note.rs");
    let removed: Vec<&str> = diff
        .lines
        .iter()
        .filter(|l| l.kind == crate::LineKind::Removed)
        .map(|l| l.text.as_str())
        .collect();
    let added: Vec<&str> = diff
        .lines
        .iter()
        .filter(|l| l.kind == crate::LineKind::Added)
        .map(|l| l.text.as_str())
        .collect();
    assert!(removed.contains(&"TWO"), "{removed:?}");
    assert!(added.iter().any(|t| t.starts_with('X')), "{added:?}");
    assert_eq!(
        text(&state).chars().next(),
        Some('X'),
        "the buffer is untouched"
    );
}

#[test]
fn a_file_over_the_limit_is_refused_with_a_read_only_message() {
    let (mut state, dir) = fresh_state("depth-big");
    let big = "x".repeat(2 * 1024 * 1024 + 10);
    fs::write(dir.join("workspace/big.txt"), big).expect("fixture");
    state.open_file("big.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    assert!(!state.edit_mode && state.editor.is_none());
    assert!(state.status.contains("read-only"), "{}", state.status);
}

#[test]
fn bracket_pairs_are_reported_for_the_caret() {
    let (mut state, _dir) = editing_state("depth-brackets", "f(a, [b])\n");
    state.handle_key(KeyInput::Right);
    let marks = state.editor_marks().expect("marks");
    assert_eq!(marks.brackets, Some(((0, 1), (0, 8))));
    state.handle_key(KeyInput::Right);
    state.handle_key(KeyInput::Right);
    assert_eq!(state.editor_marks().and_then(|m| m.brackets), None);
}

#[test]
fn auto_close_pairs_insert_skip_and_wrap_selections() {
    let (mut state, _dir) = editing_state("depth-auto-close", "");
    type_text(&mut state, "(");
    assert_eq!(text(&state), "()");
    assert_eq!(caret(&state), 1, "caret sits inside the pair");
    state.handle_key(KeyInput::Backspace);
    assert_eq!(text(&state), "");
    assert_eq!(caret(&state), 0);

    type_text(&mut state, "(");
    type_text(&mut state, ")");
    assert_eq!(text(&state), "()", "typing the closer steps over it");
    assert_eq!(caret(&state), 2);

    state.edit_buffer_for_test(|field| field.move_to(1, false));
    state.handle_key(KeyInput::Backspace);
    assert_eq!(text(&state), "", "Backspace between a pair removes both");

    type_text(&mut state, "foo");
    state.edit_buffer_for_test(|field| field.select(0..3));
    state.handle_key(KeyInput::Text("(".into()));
    assert_eq!(
        text(&state),
        "(foo)",
        "typing an opener wraps the selection"
    );
    state.handle_key(KeyInput::Text("\"".into()));
    assert_eq!(
        text(&state),
        "(\"foo\")",
        "quotes wrap the selected run too"
    );
}

#[test]
fn single_quotes_do_not_auto_close_in_rust_lifetimes() {
    let (mut state, _dir) = editing_state("depth-auto-close-rust", "");
    type_text(&mut state, "fn f<'a>(x: &'a str) {}");
    assert_eq!(text(&state), "fn f<'a>(x: &'a str) {}");
    assert_eq!(caret(&state), text(&state).len());
}

#[test]
fn comment_toggle_uses_the_extension_language() {
    let (mut state, dir) = fresh_state("depth-comment-sql");
    fs::write(dir.join("workspace/query.sql"), "select 1\n").expect("fixture");
    state.open_file("query.sql");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    assert!(state.edit_mode, "{}", state.status);
    assert!(state.handle_chord(chord('/', false, false)));
    assert_eq!(text(&state), "-- select 1\n");
    assert!(state.handle_chord(chord('/', false, false)));
    assert_eq!(text(&state), "select 1\n");
}
