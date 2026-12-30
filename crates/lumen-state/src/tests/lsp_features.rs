//! The language-server features beyond hover and completion, through the editor against the stub
//! server: references, implementations and type definitions, the outline, workspace symbols,
//! code actions (edits, file operations, commands, server-initiated edits), signature help,
//! snippet placeholders, rename validation, problems of other files and several servers at once.

use std::fs;
use std::path::Path;

use lumen_input::KeyInput;

use super::lsp_editor::{alt, caret, lsp_state, ready, text, type_text};
use super::support::*;
use crate::*;

fn move_caret(state: &mut State, at: usize) {
    state.edit_buffer_for_test(|field| field.move_to(at, false));
}

fn wait_menu(state: &mut State) -> LspMenuView {
    assert!(
        wait_until(|| {
            state.tick();
            state.editor_lsp_menu().is_some_and(|m| !m.rows.is_empty())
        }),
        "no menu: {}",
        state.status
    );
    state.editor_lsp_menu().expect("menu")
}

/// Move the selection of the open menu to the row titled `title`.
fn pick(state: &mut State, title: &str) {
    for _ in 0..12 {
        let view = state.editor_lsp_menu().expect("menu");
        if view.rows.iter().any(|r| r.selected && r.label == title) {
            return;
        }
        state.handle_key(KeyInput::Down);
    }
    panic!("no row titled {title}");
}

fn labels(view: &LspMenuView) -> Vec<String> {
    view.rows.iter().map(|r| r.label.clone()).collect()
}

#[test]
fn references_open_a_list_with_the_text_of_each_line_that_filters_and_jumps() {
    let Some((mut state, _dir, _log)) = lsp_state(
        "lspf-refs",
        "def target():\n    pass\ncall target and target\n",
        &[],
    ) else {
        return;
    };
    ready(&mut state);
    move_caret(&mut state, 6);
    assert!(state.handle_chord(alt('r')), "Cmd+Opt+R finds references");
    let view = wait_menu(&mut state);
    assert_eq!(view.title, "References · 3");
    assert_eq!(
        labels(&view),
        [
            "def target():",
            "call target and target",
            "call target and target"
        ]
    );
    assert_eq!(view.rows[0].detail, "note.rs:1");
    assert_eq!(view.rows[2].detail, "note.rs:3");
    assert!(view.rows[0].selected);
    // Typing narrows the list; Down moves; Enter jumps to the use.
    type_text(&mut state, "call");
    let view = state.editor_lsp_menu().expect("menu");
    assert_eq!((view.query.as_deref(), view.total), (Some("call"), 2));
    state.handle_key(KeyInput::Down);
    state.handle_key(KeyInput::Enter);
    assert!(state.editor_lsp_menu().is_none());
    let line_start = "def target():\n    pass\n".len();
    assert_eq!(caret(&state), line_start + "call target and ".len());
    assert!(state.status.starts_with("Line 3"), "{}", state.status);
    assert!(state.code.edit_mode, "still editing after the jump");
}

#[test]
fn a_quick_fix_edits_the_buffer_and_other_actions_create_move_and_run_commands() {
    let Some((mut state, dir, log)) = lsp_state("lspf-actions", "let x = 1; TODO here\n", &[])
    else {
        return;
    };
    ready(&mut state);
    assert!(wait_until(|| {
        state.tick();
        state.editor_footer().is_some_and(|f| f.warnings == 1)
    }));
    move_caret(&mut state, 11);
    assert!(
        state.handle_chord(alt('a')),
        "Cmd+Opt+A opens the code actions"
    );
    let view = wait_menu(&mut state);
    assert_eq!(
        labels(&view),
        [
            "Remove TODO",
            "Move to moved.txt",
            "Create made.txt",
            "Touch"
        ]
    );
    assert_eq!(view.rows[0].tag, "fix");
    assert_eq!(view.rows[2].tag, "refactor");
    state.handle_key(KeyInput::Enter);
    assert!(wait_until(|| {
        state.tick();
        !text(&state).contains("TODO")
    }));
    assert_eq!(text(&state), "let x = 1;  here\n");
    assert!(
        state.status.starts_with("Remove TODO: 1 edit in 1 file"),
        "{}",
        state.status
    );

    // An action with a file creation and an edit of the new file.
    assert!(state.handle_chord(alt('a')));
    let _ = wait_menu(&mut state);
    pick(&mut state, "Create made.txt");
    state.handle_key(KeyInput::Enter);
    let made = dir.join("workspace/made.txt");
    assert!(wait_until(|| {
        state.tick();
        fs::read_to_string(&made).is_ok_and(|t| t == "made\n")
    }));
    assert!(
        wait_until(|| {
            state.tick();
            state.status.contains("1 file operation")
        }),
        "{}",
        state.status
    );

    // A command: the server answers with `workspace/applyEdit`, which the editor applies.
    assert!(state.handle_chord(alt('a')));
    let _ = wait_menu(&mut state);
    pick(&mut state, "Touch");
    state.handle_key(KeyInput::Enter);
    assert!(
        wait_until(|| {
            state.tick();
            text(&state).starts_with("// touched\n")
        }),
        "{} / {:?}",
        state.status,
        text(&state)
    );
    let answered = wait_until(|| {
        state.tick();
        fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .any(|m| m["id"] == 9100 && m["result"]["applied"] == true)
    });
    assert!(answered, "the server was told the edit was applied");

    // An action the server resolves lazily, whose edit renames the open file.
    state.save_editor(false);
    assert!(wait_until(|| {
        state.tick();
        !state.code.editor.as_ref().is_some_and(|e| e.dirty)
    }));
    assert!(state.handle_chord(alt('a')));
    let _ = wait_menu(&mut state);
    pick(&mut state, "Move to moved.txt");
    state.handle_key(KeyInput::Enter);
    let moved = dir.join("workspace/moved.txt");
    assert!(wait_until(|| {
        state.tick();
        moved.exists() && !dir.join("workspace/note.rs").exists()
    }));
    assert!(
        wait_until(|| {
            state.tick();
            state
                .code
                .editor
                .as_ref()
                .is_some_and(|e| e.path.ends_with("moved.txt"))
        }),
        "the editor followed the file: {}",
        state.status
    );
}

#[test]
fn rename_is_validated_by_the_server_and_refused_where_nothing_can_be_renamed() {
    let Some((mut state, _dir, _log)) = lsp_state("lspf-prepare", "a  b\n", &[]) else {
        return;
    };
    ready(&mut state);
    move_caret(&mut state, 2);
    assert!(state.handle_chord(alt('n')));
    assert!(state.editor_bar().is_some(), "the bar opens at once");
    assert!(wait_until(|| {
        state.tick();
        state.editor_bar().is_none()
    }));
    assert_eq!(state.status.to_string(), "Nothing to rename here");
}

#[test]
fn a_second_language_gets_its_own_server_and_the_first_is_parked_not_stopped() {
    let Some((mut state, dir, log)) = lsp_state("lspf-multi", "fn a() {}\n", &[]) else {
        return;
    };
    ready(&mut state);
    assert_eq!(state.lsp_server_names().len(), 1);
    fs::write(dir.join("workspace/other.py"), "x = 1\n").expect("write");
    state.open_file("other.py");
    assert!(wait_until(|| {
        state.tick();
        state
            .preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.path.ends_with("other.py"))
    }));
    state.enter_edit_mode();
    ready(&mut state);
    assert_eq!(state.lsp_server_names().len(), 2, "one per language");
    let initializes = |log: &Path| {
        fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains("\"method\": \"initialize\""))
            .count()
    };
    assert_eq!(initializes(&log), 2);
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
    ready(&mut state);
    assert_eq!(
        (state.lsp_server_names().len(), initializes(&log)),
        (2, 2),
        "the Rust server came back from the parked list, no third process"
    );
    state.handle_command("/lsp stop");
    assert!(
        state.lsp_server_names().is_empty(),
        "stop ends every server"
    );
}
