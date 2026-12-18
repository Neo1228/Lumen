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

fn has_python() -> bool {
    let available = std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(
        available,
        "python3 is required for the stub language-server tests"
    );
    true
}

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
        .editor
        .as_ref()
        .map(|e| e.text.clone())
        .unwrap_or_default()
}

pub(super) fn caret(state: &State) -> usize {
    state.editor.as_ref().map_or(0, |e| e.cursor)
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
    state.tools.set_lsp_override(LspPlanForTests {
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
        state.viewer.is_some()
    }));
    state.enter_edit_mode();
    assert!(state.edit_mode, "{}", state.status);
    Some((state, dir, log))
}

pub(super) fn ready(state: &mut State) {
    assert!(
        wait_until(|| {
            state.tick();
            state.tools.lsp.as_ref().is_some_and(|s| s.is_ready()) && state.tools.lsp_caps.is_some()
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
fn hover_and_definition_answer_from_the_server_and_the_caret_jumps() {
    let Some((mut state, _dir, _log)) = lsp_state(
        "lspe-hover",
        "def target():\n    pass\n\nuse target here\n",
        &[],
    ) else {
        return;
    };
    ready(&mut state);
    let at = text(&state).find("target here").unwrap_or(0) + 2;
    state.handle_key(KeyInput::Text(String::new()));
    state.edit_buffer_for_test(|field| field.move_to(at, false));
    assert!(state.handle_chord(alt('i')), "Cmd+Opt+I asks for hover");
    assert!(wait_until(|| {
        state.tick();
        state.editor_hover().is_some()
    }));
    assert_eq!(
        state.editor_hover().map(|h| h.text.as_str()),
        Some("hover:target")
    );
    state.handle_key(KeyInput::Escape);
    assert!(
        state.editor_hover().is_none() && state.edit_mode,
        "any key dismisses the popup"
    );
    assert!(state.handle_chord(alt('d')), "Cmd+Opt+D goes to definition");
    assert!(wait_until(|| {
        state.tick();
        caret(&state) == 4
    }));
    assert!(state.status.starts_with("Definition"), "{}", state.status);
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
fn a_trigger_character_opens_snippet_completion_with_the_caret_inside() {
    let Some((mut state, _dir, _log)) = lsp_state("lspe-snippet", "v\n", &[]) else {
        return;
    };
    ready(&mut state);
    state.edit_buffer_for_test(|field| field.move_to(1, false));
    type_text(&mut state, ".");
    assert!(wait_until(|| {
        state.tick();
        state.editor_completion().is_some()
    }));
    assert_eq!(
        state.editor_completion().map(|v| v
            .rows
            .iter()
            .map(|r| r.label.clone())
            .collect::<Vec<_>>()),
        Some(vec!["len".to_owned(), "push".to_owned()]),
        "rows follow the server's sort text (the label when it sends none)"
    );
    state.handle_key(KeyInput::Down);
    assert!(
        wait_until(|| {
            state.tick();
            state
                .editor_completion()
                .and_then(|v| v.documentation)
                .is_some()
        }),
        "the selected row is resolved for its documentation"
    );
    state.handle_key(KeyInput::Enter);
    assert_eq!(text(&state), "v.push()\n");
    assert_eq!(
        caret(&state),
        "v.push(".len(),
        "the snippet's $0 places the caret between the parentheses"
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
fn format_on_save_uses_the_server_then_saves_what_it_returned() {
    let Some((mut state, dir, _log)) =
        lsp_state("lspe-format", "let a = 1;   \nlet b = 2;\t\n", &[])
    else {
        return;
    };
    ready(&mut state);
    state.set_format_on_save(true);
    state.save_editor(false);
    assert!(wait_until(|| {
        state.tick();
        fs::read_to_string(dir.join("workspace/note.rs"))
            .unwrap_or_default()
            .lines()
            .all(|l| l == l.trim_end())
    }));
    let saved = fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default();
    assert!(saved.lines().all(|l| l == l.trim_end()), "{saved:?}");
    assert!(state.edit_mode && state.editor.as_ref().is_some_and(|e| !e.dirty));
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
            state.tools.lsp.is_none() && state.tools.lsp_note.is_some()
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
    assert!(state.tools.lsp.is_none(), "not before the delay");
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
fn inlay_hints_and_semantic_tokens_arrive_and_refresh_after_typing() {
    let Some((mut state, _dir, log)) = lsp_state("lspe-decor", "let answer = 1\n", &[]) else {
        return;
    };
    ready(&mut state);
    assert!(
        wait_until(|| {
            state.tick();
            !state.editor_inlay_hints(0).is_empty() && !state.editor_semantic_tokens(0).is_empty()
        }),
        "{}",
        state.status
    );
    let hints = state.editor_inlay_hints(0);
    assert_eq!(hints.len(), 1);
    assert_eq!(hints[0].col, "let answer".chars().count());
    assert_eq!(hints[0].label, ": i32");
    let spans = state.editor_semantic_tokens(0);
    assert!(
        spans
            .iter()
            .any(|s| s.from == 0 && s.to == 3 && s.class == SemanticClass::Keyword),
        "{spans:?}"
    );
    assert!(
        spans
            .iter()
            .any(|s| s.from == 4 && s.to == 10 && s.class == SemanticClass::Variable),
        "{spans:?}"
    );
    assert!(
        spans
            .iter()
            .any(|s| s.from == 13 && s.to == 14 && s.class == SemanticClass::Number),
        "{spans:?}"
    );
    assert!(logged_requests(&log, "inlayHint") >= 1);
    assert!(logged_requests(&log, "semanticTokens/full") >= 1);
    // Editing schedules a new request after the debounce; the hint anchor follows the new text.
    state.handle_key(KeyInput::SelectAll);
    type_text(&mut state, "let bigger = 2\n");
    assert!(
        wait_until(|| {
            state.tick();
            state
                .editor_inlay_hints(0)
                .first()
                .is_some_and(|hint| hint.col == "let bigger".chars().count())
        }),
        "{}",
        state.status
    );
    assert_eq!(state.editor_inlay_hints(0)[0].label, ": i32");
}

#[test]
fn a_server_without_decor_providers_leaves_the_caches_empty() {
    let Some((mut state, _dir, log)) =
        lsp_state("lspe-nodecor", "let answer = 1\n", &["--no-decor"])
    else {
        return;
    };
    ready(&mut state);
    for _ in 0..10 {
        state.tick();
    }
    assert!(state.editor_inlay_hints(0).is_empty());
    assert!(state.editor_semantic_tokens(0).is_empty());
    assert_eq!(logged_requests(&log, "inlayHint"), 0);
    assert_eq!(logged_requests(&log, "semanticTokens/full"), 0);
}

#[test]
fn keystroke_latency_on_a_two_megabyte_file_with_inlay_hints() {
    let mut text = String::new();
    let lines = 31_000usize;
    for n in 0..lines {
        text.push_str(&format!("line {n:06} {}\n", "x".repeat(50)));
    }
    assert!(text.len() > 1_900_000 && text.len() <= 2 * 1024 * 1024);
    let (mut state, _dir) = editing_state("lspe-2mb-hints", &text);
    state.tools.lsp_x.decor.hints = (0..lines)
        .map(|line| InlayHintSpan {
            line,
            col: 12,
            label: ": i32".into(),
            padding_left: true,
            padding_right: false,
        })
        .collect();
    state.tools.lsp_x.decor.semantic = (0..lines)
        .map(|line| SemanticSpan {
            line,
            from: 0,
            to: 4,
            class: SemanticClass::Keyword,
        })
        .collect();
    state.edit_buffer_for_test(|field| field.move_to(0, false));
    let mut measured = Vec::new();
    for (label, at) in [("start", 0), ("end", text.len())] {
        state.edit_buffer_for_test(|field| field.move_to(at, false));
        let server = Instant::now();
        let rounds = 20u32;
        for _ in 0..rounds {
            state.handle_key(KeyInput::Text("z".into()));
        }
        let each = server.elapsed() / rounds;
        eprintln!("2 MB with hints handle_key at {label}: {each:?}");
        let limit = if cfg!(debug_assertions) { 50 } else { 10 };
        assert!(each.as_millis() < limit, "handle_key at {label}: {each:?}");
        measured.push(each);
        state.handle_key(KeyInput::Undo);
    }
    assert!(measured[1] <= measured[0] * 4 + Duration::from_millis(1));
    let lookup = Instant::now();
    for line in 0..200usize {
        let _ = state.editor_inlay_hints(line * 150);
        let _ = state.editor_semantic_tokens(line * 150);
    }
    eprintln!("400 cached decor lookups: {:?}", lookup.elapsed());
    assert!(lookup.elapsed().as_millis() < 10);
}

#[test]
fn no_server_for_the_language_says_so_instead_of_failing_silently() {
    let (mut state, dir) = fresh_state("lspe-absent");
    fs::write(dir.join("workspace/readme.txt"), "hi\n").expect("fixture");
    state.open_file("readme.txt");
    assert!(wait_until(|| {
        state.tick();
        state.viewer.is_some()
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
    assert!(state.tools.lsp.is_none());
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

#[test]
fn cmd_click_goes_to_the_definition_of_the_word_under_the_pointer() {
    let Some((mut state, _dir, _log)) = lsp_state(
        "lspe-cmdclick",
        "def target():\n    pass\n\nuse target here\n",
        &[],
    ) else {
        return;
    };
    ready(&mut state);
    let widths = state.layout_widths();
    let left = state.viewport.0 - widths.inspector + 50.0;
    state.handle_pointer_down_ext(lumen_input::PointerDown {
        x: left + editor::editor_measure("use tar") + 1.0,
        y: 100.0,
        key: Some("edit.3.0.15".into()),
        mods: ChordMods {
            shift: false,
            alt: false,
            cmd: true,
        },
        clicks: 1,
    });
    assert!(
        wait_until(|| {
            state.tick();
            caret(&state) == 4
        }),
        "{}",
        state.status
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
    state.tools.lsp_load.probe_every(Duration::from_secs(3600));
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
    state.tools.lsp_load.probe_every(Duration::ZERO);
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

#[test]
fn a_definition_that_returns_null_while_loading_is_not_reported_as_missing() {
    let Some((mut state, _dir, log)) = lsp_state(
        "lspe-index-def",
        "def target():\n    pass\n\nuse target here\n",
        &["--index", "1"],
    ) else {
        return;
    };
    ready(&mut state);
    state.tools.lsp_load.probe_every(Duration::from_secs(3600));
    let at = text(&state).find("target here").unwrap_or(0) + 2;
    state.edit_buffer_for_test(|field| field.move_to(at, false));
    assert!(state.handle_chord(alt('d')));
    assert!(wait_until(|| {
        state.tick();
        indexing_chip(&state)
    }));
    assert_eq!(
        state.status.to_string(),
        INDEXING,
        "not `No definition found`"
    );
    assert_eq!(caret(&state), at, "nothing was jumped to");
    // The user asks again; this time the server knows.
    assert!(state.handle_chord(alt('d')));
    assert!(wait_until(|| {
        state.tick();
        caret(&state) == 4
    }));
    assert!(!indexing_chip(&state), "a real answer clears the chip");
    assert_eq!(logged_requests(&log, "definition"), 2);
}

#[test]
fn a_null_on_a_blank_or_from_a_server_that_answered_before_is_not_a_loading_server() {
    let Some((mut state, _dir, _log)) = lsp_state(
        "lspe-index-blank",
        "def target():\n    pass\n\nuse target here\n",
        &[],
    ) else {
        return;
    };
    ready(&mut state);
    // The caret on the blank line: hover has nothing to say, and that proves nothing.
    let blank = text(&state).find("\n\n").unwrap_or(0) + 1;
    state.edit_buffer_for_test(|field| field.move_to(blank, false));
    assert!(state.handle_chord(alt('i')));
    assert!(wait_until(|| {
        state.tick();
        state.status.text() == "No hover information here"
    }));
    assert!(!indexing_chip(&state));
}

#[test]
fn an_indexing_chip_for_a_server_that_never_answers_is_dropped_and_a_stopped_server_clears_it() {
    let Some((mut state, _dir, _log)) = lsp_state(
        "lspe-index-giveup",
        "def target():\n    pass\n\nuse target here\n",
        &["--index", "1000"],
    ) else {
        return;
    };
    ready(&mut state);
    state.tools.lsp_load.probe_every(Duration::from_secs(3600));
    let at = text(&state).find("target here").unwrap_or(0) + 2;
    state.edit_buffer_for_test(|field| field.move_to(at, false));
    assert!(state.handle_chord(alt('i')));
    assert!(wait_until(|| {
        state.tick();
        indexing_chip(&state)
    }));
    // No claim survives two minutes without an answer.
    state.store.clock.freeze();
    state.store.clock.advance(Duration::from_secs(121));
    state.tick();
    assert!(!indexing_chip(&state));
    // And a server that is stopped (or restarted) starts from nothing.
    assert!(state.handle_chord(alt('i')));
    assert!(wait_until(|| {
        state.tick();
        indexing_chip(&state)
    }));
    state.handle_lsp_command("stop");
    assert!(!state.lsp_indexing());
}
