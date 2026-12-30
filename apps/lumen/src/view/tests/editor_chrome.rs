//! The editor's chrome through the rendered tree: footer, find bar buttons, the problems panel
//! and its rows, the squiggle and gutter decorations, and the popups.

use super::*;
use crate::state::BarKind;
use lumen_framework::{Chord, ChordKey, ChordMods, KeyInput};

fn editing(name: &str, text: &str) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let _ = std::fs::write(dir.join("note.rs"), text);
    *state.raw().cwd = dir.to_path_buf();
    state.open_file("note.rs");
    for _ in 0..400 {
        if state.inspector().viewer.is_some() {
            break;
        }
        state.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    state.enter_edit_mode();
    assert!(state.inspector().edit_mode, "{}", state.status());
    (dir, runtime_for(state, (1568.0, 1005.0)))
}

fn chord(ch: char) -> Chord {
    Chord {
        key: ChordKey::Char(ch),
        mods: ChordMods {
            shift: false,
            alt: false,
            cmd: true,
        },
    }
}

#[test]
fn the_find_bar_opens_from_the_keyboard_and_its_buttons_route() {
    let (_dir, mut runtime) = editing("chrome-find", "alpha beta alpha\n");
    runtime.state_mut().handle_chord(chord('f'));
    for ch in "alpha".chars() {
        runtime
            .state_mut()
            .handle_key(KeyInput::Text(ch.to_string()));
    }
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=editor.bar "), "{tree}");
    assert!(tree.contains("1 of 2"), "the match count is shown: {tree}");
    click(&mut runtime, "bar.next");
    assert!(runtime.tree_text().contains("2 of 2"));
    click(&mut runtime, "bar.case");
    assert!(
        runtime
            .state()
            .editor_bar()
            .is_some_and(|b| b.bar.options.case_sensitive)
    );
    click(&mut runtime, "bar.close");
    assert!(runtime.state().editor_bar().is_none());
    assert!(!runtime.tree_text().contains("key=editor.bar "));
}

#[test]
fn the_find_bar_says_why_a_pattern_is_invalid() {
    let (_dir, mut runtime) = editing("chrome-bad-pattern", "alpha\n");
    runtime.state_mut().handle_chord(chord('f'));
    runtime.frame(0.0);
    click(&mut runtime, "bar.regex");
    runtime.state_mut().handle_key(KeyInput::Text("(al".into()));
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=bar.error "), "{tree}");
    assert!(tree.contains("Invalid pattern: unclosed group"), "{tree}");
    runtime.state_mut().handle_key(KeyInput::Text(")".into()));
    runtime.frame(0.0);
    assert!(!runtime.tree_text().contains("key=bar.error "));
}

#[test]
fn the_replace_bar_replaces_through_its_buttons() {
    let (_dir, mut runtime) = editing("chrome-replace", "a a a\n");
    runtime.state_mut().open_editor_bar(BarKind::Replace);
    runtime.state_mut().handle_key(KeyInput::Text("a".into()));
    runtime.state_mut().handle_key(KeyInput::Tab);
    runtime.state_mut().handle_key(KeyInput::Text("b".into()));
    runtime.frame(0.0);
    assert!(runtime.tree_text().contains("key=bar.replacement "));
    click(&mut runtime, "bar.replace_all");
    let text = runtime.state().inspector().editor.map(|e| e.text.clone());
    assert_eq!(text.as_deref(), Some("b b b\n"));
}

#[test]
fn a_vim_editor_shows_its_mode_in_the_footer() {
    let (_dir, mut runtime) = editing("chrome-vim", "abc\n");
    runtime.state_mut().set_vim_mode(true);
    runtime.state_mut().handle_key(KeyInput::Text("i".into()));
    runtime.frame(0.0);
    assert!(runtime.tree_text().contains("INSERT"));
    runtime.state_mut().handle_key(KeyInput::Escape);
    runtime.state_mut().handle_key(KeyInput::Text(":".into()));
    runtime.state_mut().handle_key(KeyInput::Text("s".into()));
    runtime.frame(0.0);
    assert!(
        runtime.tree_text().contains(":s"),
        "the command line being typed is in the footer"
    );
}

#[test]
fn the_status_segments_open_pickers_and_change_eol_encoding_and_indent() {
    let (_dir, mut runtime) = editing("chrome-status-pickers", "fn a() {}\n");
    runtime.frame(0.0);
    click(&mut runtime, "editor.status.eol");
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=editor.status.picker "), "{tree}");
    assert!(tree.contains("CRLF"), "{tree}");
    click(&mut runtime, "editor.status.option.1");
    runtime.frame(0.0);
    let state = runtime.state();
    assert_eq!(state.eol_label(), Some("CRLF"));
    assert!(state.editor_status_picker().is_none());
    assert!(!runtime.tree_text().contains("key=editor.status.picker "));
    // Encoding picker lists the four encodings and applies the chosen one.
    click(&mut runtime, "editor.status.encoding");
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("UTF-16 LE"), "{tree}");
    click(&mut runtime, "editor.status.option.2");
    runtime.frame(0.0);
    assert_eq!(runtime.state().editor_encoding_label(), Some("UTF-16 LE"));
    // Indent picker shows the indentation choices and picks Spaces: 4.
    click(&mut runtime, "editor.status.indent");
    runtime.frame(0.0);
    assert!(runtime.tree_text().contains("Spaces: 4"));
    click(&mut runtime, "editor.status.option.2");
    runtime.frame(0.0);
    assert!(runtime.state().editor_status_picker().is_none());
}

#[test]
fn the_footer_has_24_px_targets_and_speaks_the_interface_language() {
    let dir = temp_dir("chrome-footer");
    let mut state = State::new_with_data_dir(dir.join("data"));
    assert!(state.apply_scene("editor-footer"), "unknown scene");
    state.set_language(crate::state::Lang::Ko);
    let runtime = runtime_for(state, (1512.0, 948.0));
    let tree = runtime.tree_text();
    for key in [
        "editor.problems",
        "editor.status.eol",
        "editor.status.encoding",
        "editor.status.indent",
    ] {
        let (_, _, w, h) = tree_rect(tree, &format!("key={key} "));
        assert!(w >= 24.0 && h >= 24.0, "{key} is {w}x{h}");
    }
    assert!(tree.contains("공백: "), "{tree}");
    assert!(!tree.contains("Spaces: "), "{tree}");
}

#[test]
fn both_panes_of_a_split_draw_code_in_the_editor_font() {
    let (_dir, mut runtime) = editing("chrome-split", "let a = 1;\n");
    runtime.state_mut().set_editor_font_size(20.0);
    runtime.state_mut().toggle_split_editor();
    for dark in [false, true] {
        runtime.state_mut().set_theme(dark);
        runtime.set_theme(dark);
        runtime.frame(0.0);
        let tree = runtime.tree_text().to_owned();
        assert!(tree.contains("key=split.line.0 "), "{tree}");
        // The keyword of line 1, once per pane.
        let sizes: Vec<(f32, f32)> = tree
            .lines()
            .filter(|line| line.contains("\"let\""))
            .map(|line| {
                let line = &line[..line.rfind(']').expect("rect end")];
                let size = line.rsplit(' ').next().expect("size");
                let (w, h) = size.split_once('x').expect("w x h");
                (w.parse().expect("width"), h.parse().expect("height"))
            })
            .collect();
        assert_eq!(sizes.len(), 2, "{tree}");
        assert_eq!(sizes[0], sizes[1], "dark={dark}: {tree}");
    }
}
