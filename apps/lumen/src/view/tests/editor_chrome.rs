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
fn the_footer_shows_position_format_and_problem_counts() {
    let (_dir, mut runtime) = editing("chrome-footer", "fn a() {}\n\tb\n");
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=editor.footer "), "{tree}");
    assert!(
        tree.contains("Ln 1, Col 1 · LF · UTF-8"),
        "position and format are in the footer"
    );
    assert!(tree.contains("key=editor.problems "));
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
fn the_header_find_button_opens_the_find_bar() {
    let (_dir, mut runtime) = editing("chrome-header-find", "alpha beta\n");
    runtime.frame(0.0);
    assert!(runtime.tree_text().contains("key=viewer.find "));
    assert!(runtime.state().editor_bar().is_none());
    click(&mut runtime, "viewer.find");
    assert!(
        runtime
            .state()
            .editor_bar()
            .is_some_and(|b| b.bar.kind == BarKind::Find)
    );
    assert!(runtime.tree_text().contains("key=editor.bar "));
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
fn the_problems_panel_toggles_from_the_footer() {
    let (_dir, mut runtime) = editing("chrome-problems", "x\n");
    assert!(!runtime.tree_text().contains("key=editor.problems.panel "));
    click(&mut runtime, "editor.problems");
    assert!(runtime.state().problems_open());
    assert!(runtime.tree_text().contains("key=editor.problems.panel "));
    assert!(runtime.tree_text().contains("No problems in this file"));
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
fn the_debug_panel_shows_session_controls_and_breakpoints() {
    let (_dir, mut runtime) = editing("chrome-debug", "x = 1\nprint(x)\n");
    runtime.state_mut().handle_command("/debug panel");
    runtime.state_mut().handle_key(KeyInput::Home);
    runtime.state_mut().handle_chord(Chord {
        key: ChordKey::Char('b'),
        mods: ChordMods {
            shift: false,
            alt: true,
            cmd: true,
        },
    });
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=editor.debug "), "{tree}");
    assert!(tree.contains("Breakpoints: 1"));
    assert!(tree.contains("key=debug.continue "));
    assert!(tree.contains("key=debug.next "));
    assert!(tree.contains("key=debug.stop "));
}
