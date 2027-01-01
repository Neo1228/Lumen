//! Large files and very long lines: what stays on, what is off, and the line that says so.

use super::super::support::*;
use crate::*;
use lumen_editor::limits::LARGE_FILE_BYTES;
use lumen_input::KeyInput;
use std::fs;

/// `fn` blocks until the text passes `bytes`: something to fold and to outline.
fn functions(bytes: usize) -> String {
    let mut text = String::new();
    let mut n = 0;
    while text.len() <= bytes {
        text.push_str(&format!("fn f{n}() {{\n    let x = {n};\n}}\n"));
        n += 1;
    }
    text
}

fn editing(name: &str, file: &str, text: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(name);
    fs::write(dir.join("workspace").join(file), text).expect("fixture");
    state.open_file(file);
    wait_for(&mut state, |s| s.preview.viewer.is_some());
    state.enter_edit_mode();
    assert!(state.code.editor.is_some(), "{}", state.status);
    (state, dir)
}

#[test]
fn an_ordinary_file_keeps_everything_and_says_nothing() {
    let (state, _dir) = editing("limit-none", "small.rs", &functions(2_000));
    assert!(state.editor_limit_notice().is_none());
    assert!(!state.editor_fold_ranges().is_empty());
    assert!(!state.outline_symbols().is_empty());
}

#[test]
fn a_large_file_edits_without_folding_and_outline_and_says_so() {
    let text = functions(LARGE_FILE_BYTES);
    let lines = text.lines().count();
    let (mut state, _dir) = editing("limit-large", "large.rs", &text);
    let notice = state.editor_limit_notice().expect("a notice");
    assert!(notice.contains("language server"), "{notice}");
    assert!(state.editor_fold_ranges().is_empty());
    assert!(state.outline_symbols().is_empty());
    assert!(state.code.tools.lsp.is_none());

    state.handle_key(KeyInput::Text("z".into()));
    let viewer = state.preview.viewer.as_ref().expect("viewer");
    assert_eq!(&viewer.lines[0], "zfn f0() {");
    let footer = state.editor_footer().expect("footer");
    assert_eq!((footer.line, footer.column, footer.lines), (1, 2, lines));
    state.handle_key(KeyInput::Enter);
    let footer = state.editor_footer().expect("footer");
    assert_eq!(
        (footer.line, footer.column, footer.lines),
        (2, 1, lines + 1)
    );
}

#[test]
fn the_notice_names_previews_only_for_a_file_that_loses_one() {
    let large = "<g/>\n".repeat(LARGE_FILE_BYTES / 5 + 1);
    // Over what a recovery copy takes, which is its own message.
    let huge = large.repeat(5);
    for (name, text, previews) in [
        ("large.svg", &large, false),
        ("huge.svg", &huge, false),
        ("large.rs", &large, false),
        ("huge.rs", &huge, false),
        ("large.md", &large, true),
        ("huge.md", &huge, true),
        ("large.CSV", &large, true),
    ] {
        let (state, _dir) = editing("limit-previews", name, text);
        let notice = state.editor_limit_notice().expect("a notice");
        assert!(notice.contains("language server"), "{name}: {notice}");
        assert_eq!(notice.contains("previews"), previews, "{name}: {notice}");
    }
}

#[test]
fn a_very_long_line_is_named_and_can_be_typed_in() {
    let text = "[1,2,3],".repeat(40_000);
    let (mut state, _dir) = editing("limit-long", "one.json", &text);
    let notice = state.editor_limit_notice().expect("a notice");
    assert!(notice.contains("long line"), "{notice}");
    assert!(!notice.contains("language server"), "{notice}");
    state.handle_key(KeyInput::Text("z".into()));
    let footer = state.editor_footer().expect("footer");
    assert_eq!((footer.line, footer.column, footer.lines), (1, 2, 1));
}
