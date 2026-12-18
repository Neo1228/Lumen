//! The language-server popups through the rendered tree, against the stub server: Markdown
//! hover, the signature popup and the list that references open.

use super::*;
use lumen_framework::{Chord, ChordKey, ChordMods, KeyInput};

const STUB: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../crates/lumen-editor/tests/lsp/stub_server.py"
);

fn alt(ch: char) -> Chord {
    Chord {
        key: ChordKey::Char(ch),
        mods: ChordMods {
            shift: false,
            alt: true,
            cmd: true,
        },
    }
}

/// An editor on `text` with the stub server running (requires python3).
fn serving(name: &str, text: &str) -> Option<(TempDir, Runtime<State>)> {
    serving_with(name, text, &[])
}

/// [`serving`] with extra stub-server flags (`--no-decor`, ...).
fn serving_with(name: &str, text: &str, args: &[&str]) -> Option<(TempDir, Runtime<State>)> {
    let python = std::process::Command::new("python3")
        .arg("--version")
        .output();
    assert!(
        python.is_ok_and(|out| out.status.success()),
        "python3 is required for the stub language-server tests"
    );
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
    let log = dir.join("server.log");
    let mut command = format!("/lsp python3 {STUB} {}", log.display());
    for arg in args {
        command.push(' ');
        command.push_str(arg);
    }
    state.handle_command(&command);
    for _ in 0..800 {
        state.tick();
        if state.status().contains("Language server ready") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    Some((dir, runtime_for(state, (1568.0, 1005.0))))
}

fn wait(runtime: &mut Runtime<State>, mut done: impl FnMut(&State) -> bool) {
    for _ in 0..800 {
        runtime.state_mut().tick();
        if done(runtime.state()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("never happened: {}", runtime.state().status());
}

fn type_text(runtime: &mut Runtime<State>, text: &str) {
    for ch in text.chars() {
        runtime
            .state_mut()
            .handle_key(KeyInput::Text(ch.to_string()));
    }
}

#[test]
fn hover_draws_markdown_as_headings_bullets_inline_code_and_a_code_block() {
    let Some((_dir, mut runtime)) = serving("lsp-hover", "docs here\n") else {
        return;
    };
    assert!(runtime.state_mut().handle_chord(alt('i')));
    wait(&mut runtime, |s| s.editor_hover().is_some());
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=editor.hover "), "{tree}");
    for shown in [
        "Title",
        "Some ",
        "code",
        "bold",
        "link",
        "first point",
        "second point",
        "fn shown()",
    ] {
        assert!(tree.contains(shown), "{shown} missing:\n{tree}");
    }
    assert!(
        !tree.contains("```") && !tree.contains("**"),
        "no raw marks:\n{tree}"
    );
}

#[test]
fn the_signature_popup_marks_the_active_parameter_and_follows_the_commas() {
    let Some((_dir, mut runtime)) = serving("lsp-signature", "\n") else {
        return;
    };
    type_text(&mut runtime, "call(");
    wait(&mut runtime, |s| s.editor_signature().is_some());
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=editor.signature "), "{tree}");
    assert!(tree.contains("a: i32") && tree.contains("Adds"), "{tree}");
    type_text(&mut runtime, "1,");
    wait(&mut runtime, |s| {
        s.editor_signature()
            .is_some_and(|sig| sig.active == "b: i32")
    });
}

#[test]
fn references_open_a_list_under_the_caret_with_the_line_text_and_location() {
    let Some((_dir, mut runtime)) = serving(
        "lsp-refs",
        "def target():\n    pass\ncall target and target\n",
    ) else {
        return;
    };
    for _ in 0..6 {
        runtime.state_mut().handle_key(KeyInput::Right);
    }
    assert!(runtime.state_mut().handle_chord(alt('r')));
    wait(&mut runtime, |s| s.editor_lsp_menu().is_some());
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=editor.lsp.menu "), "{tree}");
    assert!(tree.contains("References · 3"), "{tree}");
    assert!(tree.contains("call target and target"), "{tree}");
    assert!(tree.contains("note.rs:3"), "{tree}");
    runtime.state_mut().handle_key(KeyInput::Escape);
    runtime.frame(0.0);
    assert!(!runtime.tree_text().contains("editor.lsp.menu"));
}

#[test]
fn inlay_hints_render_as_overlay_text_and_semantic_tokens_keep_the_columns() {
    let Some((_dir, mut runtime)) = serving("lsp-decor", "let answer = 1\n") else {
        return;
    };
    wait(&mut runtime, |s| {
        !s.editor_inlay_hints(0).is_empty() && !s.editor_semantic_tokens(0).is_empty()
    });
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains(": i32"), "hint text is drawn: {tree}");
    assert!(
        tree.contains("\"let\"") && tree.contains("answer") && tree.contains("\"1\""),
        "the semantic-token runs keep the code: {tree}"
    );
    // The overlay does not move the text columns: stepping through the line keeps the caret map.
    for _ in 0..10 {
        runtime.state_mut().handle_key(KeyInput::Right);
    }
    let footer = runtime.state().editor_footer().expect("footer");
    assert_eq!((footer.line, footer.column), (1, 11));
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=edit.0.0.14"), "row key kept: {tree}");
    assert!(tree.contains(": i32"), "hint still shown: {tree}");
}

#[test]
fn without_semantic_tokens_the_builtin_highlighter_still_paints_the_line() {
    let Some((_dir, mut runtime)) =
        serving_with("lsp-nodecor", "let answer = 1\n", &["--no-decor"])
    else {
        return;
    };
    runtime.state_mut().tick();
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(
        !tree.contains(": i32"),
        "no hints from a server without the provider: {tree}"
    );
    assert!(
        tree.contains("\"let\"") && tree.contains("answer"),
        "the built-in highlighter still runs: {tree}"
    );
    assert!(runtime.state().editor_inlay_hints(0).is_empty());
    assert!(runtime.state().editor_semantic_tokens(0).is_empty());
}
