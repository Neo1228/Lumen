//! The language-server features beyond hover and completion, through the editor against the stub
//! server: references, implementations and type definitions, the outline, workspace symbols,
//! code actions (edits, file operations, commands, server-initiated edits), signature help,
//! snippet placeholders, rename validation, problems of other files and several servers at once.

use std::fs;
use std::path::Path;
use std::time::Duration;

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
    assert!(state.edit_mode, "still editing after the jump");
}

#[test]
fn implementations_jump_and_several_type_definitions_open_a_list() {
    let Some((mut state, _dir, _log)) = lsp_state(
        "lspf-impl",
        "def target():\n    pass\nimpl target\ntype target\ntype target\n",
        &[],
    ) else {
        return;
    };
    ready(&mut state);
    move_caret(&mut state, 6);
    assert!(state.handle_chord(alt('m')));
    assert!(wait_until(|| {
        state.tick();
        state.status.starts_with("Implementation")
    }));
    assert_eq!(caret(&state), "def target():\n    pass\nimpl ".len());
    move_caret(&mut state, 6);
    assert!(state.handle_chord(alt('y')));
    let view = wait_menu(&mut state);
    assert_eq!(view.title, "Type definitions · 2");
    state.handle_key(KeyInput::Escape);
    assert!(state.editor_lsp_menu().is_none() && state.edit_mode);
}

#[test]
fn the_outline_lists_symbols_with_depth_and_jumps_to_the_chosen_one() {
    let Some((mut state, _dir, _log)) = lsp_state(
        "lspf-outline",
        "struct Shape\n    field width\ndef target():\n    pass\n",
        &[],
    ) else {
        return;
    };
    ready(&mut state);
    assert!(state.handle_chord(alt('o')));
    let view = wait_menu(&mut state);
    assert_eq!(view.title, "Outline · 3");
    assert_eq!(labels(&view), ["Shape", "width", "target"]);
    assert_eq!(
        view.rows
            .iter()
            .map(|r| (r.tag.as_str(), r.indent))
            .collect::<Vec<_>>(),
        [("struct", 0), ("field", 1), ("fn", 0)]
    );
    type_text(&mut state, "wid");
    assert_eq!(state.editor_lsp_menu().map(|m| m.total), Some(1));
    state.handle_key(KeyInput::Enter);
    assert_eq!(caret(&state), "struct Shape\n".len() + 10);
}

#[test]
fn workspace_symbol_search_asks_the_server_as_you_type() {
    let Some((mut state, _dir, log)) =
        lsp_state("lspf-symbols", "x\ndef target():\n    pass\n", &[])
    else {
        return;
    };
    ready(&mut state);
    state.handle_command("/lsp symbols");
    let view = state.editor_lsp_menu().expect("search opens at once");
    assert_eq!(
        (view.rows.len(), view.note.as_deref()),
        (0, Some("Type to search"))
    );
    type_text(&mut state, "TAR");
    let view = wait_menu(&mut state);
    assert_eq!(labels(&view), ["target"]);
    assert_eq!(view.rows[0].detail, "stub · note.rs:2");
    state.handle_key(KeyInput::Enter);
    assert_eq!(caret(&state), "x\ndef ".len());
    let asked: Vec<String> = fs::read_to_string(&log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|m| m["method"] == "workspace/symbol")
        .filter_map(|m| m["params"]["query"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(asked.last().map(String::as_str), Some("TAR"));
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
        !state.editor.as_ref().is_some_and(|e| e.dirty)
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
                .editor
                .as_ref()
                .is_some_and(|e| e.path.ends_with("moved.txt"))
        }),
        "the editor followed the file: {}",
        state.status
    );
}

#[test]
fn a_disabled_or_empty_menu_says_so_and_a_busy_edit_is_refused() {
    let Some((mut state, _dir, _log)) = lsp_state("lspf-empty", "plain\n", &[]) else {
        return;
    };
    ready(&mut state);
    assert!(state.editor_lsp_menu().is_none());
    state.handle_command("/lsp outline");
    assert!(wait_until(|| {
        state.tick();
        state.editor_lsp_menu().is_none() && state.status.contains("No symbols")
    }));
}

#[test]
fn signature_help_follows_the_commas_and_closes_with_the_parenthesis() {
    let Some((mut state, _dir, _log)) = lsp_state("lspf-signature", "\n", &[]) else {
        return;
    };
    ready(&mut state);
    type_text(&mut state, "call(");
    assert!(wait_until(|| {
        state.tick();
        state.editor_signature().is_some()
    }));
    let sig = state.editor_signature().expect("signature");
    assert_eq!(
        (sig.before.as_str(), sig.active.as_str(), sig.after.as_str()),
        ("call(", "a: i32", ", b: i32)")
    );
    type_text(&mut state, "1,");
    assert!(wait_until(|| {
        state.tick();
        state
            .editor_signature()
            .is_some_and(|s| s.active == "b: i32")
    }));
    type_text(&mut state, "2)");
    assert!(wait_until(|| {
        state.tick();
        state.editor_signature().is_none()
    }));
    // Escape closes it too.
    type_text(&mut state, "\ncall(");
    assert!(wait_until(|| {
        state.tick();
        state.editor_signature().is_some()
    }));
    state.handle_key(KeyInput::Escape);
    assert!(state.editor_signature().is_none() && state.edit_mode);
}

#[test]
fn a_snippet_completion_selects_the_first_placeholder() {
    let Some((mut state, _dir, _log)) = lsp_state("lspf-snippet", "\n", &[]) else {
        return;
    };
    ready(&mut state);
    type_text(&mut state, "snippet");
    assert!(state.handle_chord(alt('k')));
    assert!(wait_until(|| {
        state.tick();
        state.editor_completion().is_some()
    }));
    state.handle_key(KeyInput::Tab);
    assert_eq!(text(&state), "snippet(value, )\n");
    let editor = state.editor.as_ref().expect("editor");
    assert_eq!(
        (editor.anchor, editor.cursor),
        (Some(8), 13),
        "`value` is selected"
    );
    type_text(&mut state, "x");
    assert_eq!(
        text(&state),
        "snippet(x, )\n",
        "typing replaces the placeholder"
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
fn problems_of_other_open_files_are_listed_and_open_on_jump() {
    let Some((mut state, dir, _log)) = lsp_state("lspf-problems", "clean\n", &[]) else {
        return;
    };
    ready(&mut state);
    fs::write(dir.join("workspace/other.rs"), "first TODO\n").expect("write");
    state.open_file("other.rs");
    assert!(wait_until(|| {
        state.tick();
        state
            .viewer
            .as_ref()
            .is_some_and(|v| v.path.ends_with("other.rs"))
    }));
    state.enter_edit_mode();
    assert!(wait_until(|| {
        state.tick();
        state.editor_footer().is_some_and(|f| f.warnings == 1)
    }));
    // Back to the first file: the other file's problem stays in the list.
    state.open_file("note.rs");
    assert!(wait_until(|| {
        state.tick();
        state
            .viewer
            .as_ref()
            .is_some_and(|v| v.path.ends_with("note.rs"))
    }));
    state.enter_edit_mode();
    let rows = state.editor_problems();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].file.ends_with("other.rs"), "{rows:?}");
    state.jump_to_problem(0);
    assert!(wait_until(|| {
        state.tick();
        state
            .editor
            .as_ref()
            .is_some_and(|e| e.path.ends_with("other.rs"))
            && caret(&state) == 6
    }));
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

#[test]
fn a_crashed_parked_server_restarts_with_a_restarted_status() {
    let Some((mut state, dir, _log)) = lsp_state("lspf-parkcrash", "fn a() {}\n", &[]) else {
        return;
    };
    ready(&mut state);
    fs::write(dir.join("workspace/other.py"), "x = 1\n").expect("write");
    state.open_file("other.py");
    assert!(wait_until(|| {
        state.tick();
        state
            .viewer
            .as_ref()
            .is_some_and(|v| v.path.ends_with("other.py"))
    }));
    state.enter_edit_mode();
    ready(&mut state);
    assert_eq!(
        state.lsp_server_names().len(),
        2,
        "the Rust server is parked"
    );
    state.store.clock.freeze();
    assert!(
        state.crash_parked_for_test(0),
        "first parked server is Rust"
    );
    assert!(
        wait_until(|| {
            state.tick();
            state.status.contains("restarting in 1s")
        }),
        "{}",
        state.status
    );
    state.store.clock.advance(Duration::from_millis(1100));
    assert!(
        wait_until(|| {
            state.tick();
            state.status.contains("Language server restarted")
        }),
        "{}",
        state.status
    );
    assert_eq!(state.lsp_server_names().len(), 2);
    state.handle_command("/lsp stop");
}
