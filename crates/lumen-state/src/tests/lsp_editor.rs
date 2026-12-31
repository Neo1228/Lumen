//! Language-server features through the editor, against a stub server
//! (`crates/lumen-editor/tests/lsp/stub_server.py`): diagnostics with underlines, gutter dots and
//! the problems list, hover, definition, completion with snippets, rename, format on save, crash
//! and restart with backoff, and the message when no server exists.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::support::*;
use crate::editor::LspPlanForTests;
use crate::*;

const STUB: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lumen-editor/tests/lsp/stub_server.py"
);

pub(super) fn alt(ch: char) -> Chord {
    Chord {
        key: ChordKey::Char(ch),
        mods: ChordMods {
            shift: false,
            alt: true,
            cmd: true,
        },
    }
}

pub(super) fn text(state: &State) -> String {
    state
        .code
        .editor
        .as_ref()
        .map(|e| e.text.clone())
        .unwrap_or_default()
}

pub(super) fn caret(state: &State) -> usize {
    state.code.editor.as_ref().map_or(0, |e| e.cursor)
}

pub(super) fn type_text(state: &mut State, text: &str) {
    for ch in text.chars() {
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
}

/// An editor on `contents` whose language server is the stub, started by entering edit mode.
pub(super) fn lsp_state(
    tag: &str,
    contents: &str,
    stub_args: &[&str],
) -> Option<(State, TestDir, PathBuf)> {
    if !has_python() {
        return None;
    }
    let (mut state, dir) = fresh_state(tag);
    let log = dir.join("server.log");
    state.code.tools.set_lsp_override(LspPlanForTests {
        binary: PathBuf::from("python3"),
        args: [STUB.to_owned(), log.to_string_lossy().into_owned()]
            .into_iter()
            .chain(stub_args.iter().map(|a| (*a).to_owned()))
            .collect(),
    });
    fs::write(dir.join("workspace/note.rs"), contents).expect("write note");
    state.open_file("note.rs");
    assert!(wait_until(|| {
        state.tick();
        state.preview.viewer.is_some()
    }));
    state.enter_edit_mode();
    assert!(state.code.edit_mode, "{}", state.status);
    Some((state, dir, log))
}

pub(super) fn ready(state: &mut State) {
    assert!(
        wait_until(|| {
            state.tick();
            state.code.tools.lsp.as_ref().is_some_and(|s| s.is_ready())
                && state.code.tools.lsp_caps.is_some()
        }),
        "server never became ready: {}",
        state.status
    );
}

#[test]
fn diagnostics_become_underlines_gutter_dots_counts_and_a_problems_list() {
    let Some((mut state, _dir, _log)) =
        lsp_state("lspe-diag", "a😀 TODO here\nclean\nTODO again\n", &[])
    else {
        return;
    };
    ready(&mut state);
    assert!(wait_until(|| {
        state.tick();
        state.editor_footer().is_some_and(|f| f.warnings == 2)
    }));
    let decor = state.editor_decor(0..3);
    assert_eq!(
        decor
            .squiggles
            .iter()
            .map(|s| (s.line, s.from, s.to, s.severity))
            .collect::<Vec<_>>(),
        vec![(0, 3, 7, 2), (2, 0, 4, 2)],
        "columns count characters: the emoji is one column although the server counted two units"
    );
    assert_eq!(decor.gutter, vec![(0, 2), (2, 2)]);
    let footer = state.editor_footer().expect("footer");
    assert_eq!((footer.errors, footer.warnings), (0, 2));
    assert_eq!(footer.server.as_deref(), Some("python3"));
    let rows = state.editor_problems();
    assert_eq!(
        rows.iter().map(|r| (r.line, r.column)).collect::<Vec<_>>(),
        vec![(0, 3), (2, 0)]
    );
    state.jump_to_problem(1);
    assert_eq!(caret(&state), "a😀 TODO here\nclean\n".len());
    // Fixing the text clears the diagnostic after the server's next publish.
    state.handle_key(KeyInput::SelectAll);
    type_text(&mut state, "ok\n");
    assert!(wait_until(|| {
        state.tick();
        state.editor_footer().is_some_and(|f| f.warnings == 0)
    }));
}

#[test]
fn completion_filters_as_you_type_inserts_snippets_and_undoes_in_one_step() {
    let Some((mut state, _dir, _log)) = lsp_state("lspe-complete", "value vals\n", &[]) else {
        return;
    };
    ready(&mut state);
    state.edit_buffer_for_test(|field| field.move_to(11, false));
    type_text(&mut state, "va");
    assert!(wait_until(|| {
        state.tick();
        state.editor_completion().is_some()
    }));
    let view = state.editor_completion().expect("popup");
    assert_eq!(
        view.rows
            .iter()
            .map(|r| r.label.as_str())
            .collect::<Vec<_>>(),
        vec!["vals", "value"]
    );
    type_text(&mut state, "lu");
    let view = state.editor_completion().expect("still open");
    assert_eq!(
        view.rows
            .iter()
            .map(|r| r.label.as_str())
            .collect::<Vec<_>>(),
        vec!["value"],
        "typing narrows the list locally"
    );
    state.handle_key(KeyInput::Tab);
    assert_eq!(
        text(&state),
        "value vals\nvalue",
        "the typed prefix is replaced by the item"
    );
    assert!(state.editor_completion().is_none());
    state.handle_key(KeyInput::Undo);
    assert_eq!(
        text(&state),
        "value vals\nvalu",
        "undo takes back the insertion only, not the typing before it"
    );
}

#[test]
fn rename_asks_for_a_name_applies_every_edit_and_undoes_as_one() {
    let Some((mut state, _dir, _log)) = lsp_state("lspe-rename", "let old = old + 1;\n", &[])
    else {
        return;
    };
    ready(&mut state);
    state.edit_buffer_for_test(|field| field.move_to(5, false));
    assert!(state.handle_chord(alt('n')));
    let bar = state.editor_bar().expect("rename bar");
    assert_eq!(
        (bar.bar.kind, bar.bar.query.as_str()),
        (BarKind::Rename, "old"),
        "prefilled with the word under the caret"
    );
    for _ in 0..3 {
        state.handle_key(KeyInput::Backspace);
    }
    type_text(&mut state, "fresh");
    state.handle_key(KeyInput::Enter);
    assert!(wait_until(|| {
        state.tick();
        text(&state).contains("fresh")
    }));
    assert_eq!(text(&state), "let fresh = fresh + 1;\n");
    assert!(
        state.status.starts_with("Renamed 2 occurrences"),
        "{}",
        state.status
    );
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "let old = old + 1;\n");
}

#[test]
fn a_crashing_server_restarts_after_its_backoff_and_diagnostics_return() {
    let Some((mut state, _dir, _log)) = lsp_state("lspe-crash", "CRASH TODO\n", &[]) else {
        return;
    };
    state.store.clock.freeze();
    assert!(
        wait_until(|| {
            state.tick();
            state.code.tools.lsp.is_none() && state.code.tools.lsp_note.is_some()
        }),
        "{}",
        state.status
    );
    assert!(
        state.status.contains("restarting in 1s"),
        "{}",
        state.status
    );
    // Fix the text so the restarted server does not crash again, then let the backoff elapse.
    state.handle_key(KeyInput::SelectAll);
    type_text(&mut state, "TODO fixed\n");
    state.tick();
    assert!(state.code.tools.lsp.is_none(), "not before the delay");
    state.store.clock.advance(Duration::from_millis(1100));
    ready(&mut state);
    assert!(
        state.status.contains("Language server restarted"),
        "{}",
        state.status
    );
    assert!(
        wait_until(|| {
            state.tick();
            state.editor_footer().is_some_and(|f| f.warnings == 1)
        }),
        "the reopened document is diagnosed again"
    );
}

#[test]
fn no_server_for_the_language_says_so_instead_of_failing_silently() {
    let (mut state, dir) = fresh_state("lspe-absent");
    fs::write(dir.join("workspace/readme.txt"), "hi\n").expect("fixture");
    state.open_file("readme.txt");
    assert!(wait_until(|| {
        state.tick();
        state.preview.viewer.is_some()
    }));
    state.enter_edit_mode();
    state.handle_command("/lsp hover");
    assert!(
        state
            .status
            .contains("No language server is configured for plaintext"),
        "{}",
        state.status
    );
    assert!(state.code.tools.lsp.is_none());
    state.handle_command("/lsp def");
    assert!(state.status.contains("plaintext"), "{}", state.status);
}

#[test]
fn edits_reach_the_server_as_incremental_changes() {
    let Some((mut state, _dir, log)) = lsp_state("lspe-incr", "a😀 TODO\n", &[]) else {
        return;
    };
    ready(&mut state);
    state.edit_buffer_for_test(|field| field.move_to("a😀".len(), false));
    type_text(&mut state, "x");
    assert!(wait_until(|| {
        state.tick();
        fs::read_to_string(&log)
            .unwrap_or_default()
            .contains("textDocument/didChange")
    }));
    let changes: Vec<serde_json::Value> = fs::read_to_string(&log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .filter(|m: &serde_json::Value| m["method"] == "textDocument/didChange")
        .collect();
    assert_eq!(
        changes[0]["params"]["contentChanges"][0]["range"]["start"],
        serde_json::json!({"line": 0, "character": 3}),
        "after the emoji: three UTF-16 units"
    );
}

/// How many `textDocument/<method>` requests the stub logged.
fn logged_requests(log: &Path, method: &str) -> usize {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains(&format!("\"textDocument/{method}\"")))
        .count()
}

fn indexing_chip(state: &State) -> bool {
    state.editor_footer().is_some_and(|footer| footer.indexing)
}

const INDEXING: &str = "Language server: indexing…";

#[test]
fn a_server_answering_content_modified_shows_an_indexing_chip_until_it_answers() {
    // The stub reports "content modified" to the first two hovers, as rust-analyzer does while it
    // loads the workspace.
    let Some((mut state, _dir, log)) = lsp_state(
        "lspe-index-hover",
        "def target():\n    pass\n\nuse target here\n",
        &["--index", "2"],
    ) else {
        return;
    };
    ready(&mut state);
    // Keep the editor's own re-asking out of the first part of the test.
    state
        .code
        .tools
        .lsp_load
        .probe_every(Duration::from_secs(3600));
    assert!(
        !indexing_chip(&state),
        "a fresh server is not called indexing"
    );
    let at = text(&state).find("target here").unwrap_or(0) + 2;
    state.edit_buffer_for_test(|field| field.move_to(at, false));
    assert!(state.handle_chord(alt('i')));
    assert!(wait_until(|| {
        state.tick();
        indexing_chip(&state)
    }));
    assert_eq!(state.status.to_string(), INDEXING);
    assert!(state.editor_hover().is_none(), "no popup, no error");
    assert!(!state.status.kind().is_error());
    assert!(state.lsp_indexing());

    // The editor asks again by itself: the second answer is still "content modified", the third
    // is real. The chip clears with no key pressed and no popup appears.
    state.code.tools.lsp_load.probe_every(Duration::ZERO);
    assert!(wait_until(|| {
        state.tick();
        !indexing_chip(&state)
    }));
    assert_eq!(
        logged_requests(&log, "hover"),
        3,
        "one hover and two probes"
    );
    assert_eq!(state.status.to_string(), "Language server: ready");
    assert!(
        state.editor_hover().is_none(),
        "a probe never opens a popup"
    );
    // From here a request that returns nothing is a real answer.
    let end = text(&state).len();
    state.edit_buffer_for_test(|field| field.move_to(end, false));
    assert!(state.handle_chord(alt('i')));
    assert!(wait_until(|| {
        state.tick();
        state.status.text() == "No hover information here"
    }));
    assert!(!indexing_chip(&state));
}

/// Run the turn's callback on a worker, as the agent loop does, while the UI keeps ticking.
fn ask_diagnostics(state: &mut State, file: PathBuf) -> Vec<lumen_provider::PostEditError> {
    let hook = state.diagnostics_hook();
    let worker = std::thread::spawn(move || hook(&[file]));
    assert!(wait_until(|| {
        state.tick();
        worker.is_finished()
    }));
    worker.join().expect("hook")
}

#[test]
fn an_agent_edit_gets_the_new_errors_from_the_running_server_only() {
    let Some((mut state, dir, _log)) = lsp_state("lspe-agent", "BROKEN before\n", &[]) else {
        return;
    };
    ready(&mut state);
    assert!(wait_until(|| {
        state.tick();
        state.editor_footer().is_some_and(|f| f.errors == 1)
    }));
    let open = dir.join("workspace/note.rs");
    fs::write(&open, "BROKEN before\nok BROKEN\n").expect("edit");
    let errors = ask_diagnostics(&mut state, open);
    assert_eq!(
        errors
            .iter()
            .map(|e| (e.path.as_str(), e.line, e.column, e.message.as_str()))
            .collect::<Vec<_>>(),
        [("note.rs", 2, 4, "broken here")],
        "the error that was there before the turn is not repeated"
    );

    // A file the editor does not have open is opened for the check.
    let other = dir.join("workspace/other.rs");
    fs::write(&other, "BROKEN\n").expect("edit");
    let errors = ask_diagnostics(&mut state, other);
    assert_eq!(
        errors.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
        ["other.rs"]
    );
}

#[test]
fn an_agent_edit_never_waits_without_a_server() {
    let (state, dir) = fresh_state("lspe-agent-none");
    let file = dir.join("workspace/note.rs");
    fs::write(&file, "BROKEN\n").expect("edit");
    // No tick runs, so anything but an immediate answer would sit until the timeout.
    let hook = state.diagnostics_hook();
    assert!(hook(&[file]).is_empty());
    assert!(!state.code.tools.agent_lsp.has_work(), "nothing was queued");
}

#[test]
fn an_agent_check_leaves_a_dirty_background_tab_alone() {
    let Some((mut state, dir, _log)) = lsp_state("lspe-agent-tab", "clean\n", &[]) else {
        return;
    };
    ready(&mut state);
    fs::write(dir.join("workspace/two.rs"), "two\n").expect("write");
    state.open_file("two.rs");
    assert!(wait_until(|| {
        state.tick();
        state.editor_tabs().len() == 2
    }));
    state.switch_editor_tab(0);
    state.enter_edit_mode();
    type_text(&mut state, "unsaved ");
    state.switch_editor_tab(1);
    assert!(state.editor_tabs()[0].dirty, "note.rs rests dirty");
    let note = dir.join("workspace/note.rs");
    assert!(ask_diagnostics(&mut state, note).is_empty());
    let documents = state.code.tools.lsp.as_ref().map(|s| s.open_documents());
    assert!(
        documents
            .into_iter()
            .flatten()
            .any(|(path, _, text)| path.ends_with("note.rs") && text.contains("unsaved")),
        "the server keeps the unsaved text"
    );
}

#[test]
fn a_document_two_agent_checks_share_closes_after_the_last() {
    let Some((mut state, dir, _log)) = lsp_state("lspe-agent-two", "clean\n", &[]) else {
        return;
    };
    ready(&mut state);
    let other = dir.join("workspace/other.rs");
    fs::write(&other, "BROKEN\n").expect("edit");
    let workers: Vec<_> = (0..2)
        .map(|_| {
            let (hook, file) = (state.diagnostics_hook(), other.clone());
            std::thread::spawn(move || hook(&[file]))
        })
        .collect();
    assert!(wait_until(|| state.code.tools.agent_lsp.queued() == 2));
    let held = |state: &State| {
        state.code.tools.lsp.as_ref().is_some_and(|s| {
            let documents = s.open_documents();
            documents
                .iter()
                .any(|(path, ..)| path.ends_with("other.rs"))
        })
    };
    state.poll_agent_lsp();
    state.code.tools.agent_lsp.expire_oldest();
    state.poll_agent_lsp();
    assert!(held(&state), "the second check still needs the document");
    state.code.tools.agent_lsp.expire_oldest();
    state.poll_agent_lsp();
    assert!(!held(&state));
    for worker in workers {
        worker.join().expect("hook");
    }
}

#[test]
fn a_server_that_keeps_timing_out_is_not_waited_for_until_it_publishes() {
    let Some((mut state, dir, _log)) = lsp_state("lspe-agent-slow", "clean\n", &[]) else {
        return;
    };
    ready(&mut state);
    let other = dir.join("workspace/other.rs");
    // Queue one check and hand it to the server without reading what the server says.
    let ask = |state: &mut State, text: &str| {
        fs::write(&other, text).expect("edit");
        let (hook, file) = (state.diagnostics_hook(), other.clone());
        let worker = std::thread::spawn(move || hook(&[file]));
        assert!(wait_until(|| state.code.tools.agent_lsp.queued() == 1));
        state.poll_agent_lsp();
        worker
    };
    for round in 0..3 {
        let worker = ask(&mut state, &format!("round {round}\n"));
        state.code.tools.agent_lsp.expire_oldest();
        state.poll_agent_lsp();
        worker.join().expect("hook");
    }
    let skipped = ask(&mut state, "fourth\n");
    // Answered by the single poll above, with the check still open for the publish.
    assert!(skipped.join().expect("hook").is_empty());
    assert!(state.code.tools.agent_lsp.has_work());
    assert!(wait_until(|| {
        state.tick();
        !state.code.tools.agent_lsp.has_work()
    }));
    // The publish arrived, so the next edit is waited for again and gets its error.
    let worker = ask(&mut state, "BROKEN\n");
    assert!(wait_until(|| {
        state.tick();
        worker.is_finished()
    }));
    assert_eq!(worker.join().expect("hook").len(), 1);
}

#[test]
fn stopping_the_server_saves_a_waiting_format_on_save_unformatted() {
    let Some((mut state, dir, _log)) = lsp_state("lspe-fmt-stop", "let a = 1;  \n", &[]) else {
        return;
    };
    ready(&mut state);
    state.set_format_on_save(true);
    type_text(&mut state, "x");
    let typed = text(&state);
    // No tick in between: the server's answer is still unread when it is stopped.
    state.save_editor(false);
    state.handle_command("/lsp stop");
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default(),
        typed
    );
    assert!(
        state
            .toasts()
            .iter()
            .any(|toast| toast.title == "Saved without formatting"),
        "{:?}",
        state.toasts()
    );
}

#[test]
fn a_manual_format_does_not_drop_the_waiting_save() {
    let Some((mut state, dir, _log)) = lsp_state("lspe-fmt-manual", "let a = 1;  \n", &[]) else {
        return;
    };
    ready(&mut state);
    state.set_format_on_save(true);
    type_text(&mut state, "x");
    state.save_editor(false);
    state.handle_command("/lsp format");
    assert!(wait_until(|| {
        state.tick();
        fs::read_to_string(dir.join("workspace/note.rs"))
            .is_ok_and(|saved| saved.starts_with("xlet a = 1;\n"))
    }));
}
