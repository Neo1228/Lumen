//! State tests: editor, format-on-save and language server.

use std::fs;

use super::support::*;
use crate::types::*;
use crate::*;
use lumen_companion::cli_queue::CliRequest;
use lumen_core::tabs::TabKind;
use lumen_input::KeyInput;

#[test]
fn settings_tab_editor_plugins_and_cli_queue_work() {
    let dir = fresh_dir("extensions-integration");
    let _ = fs::remove_dir_all(&dir);
    let data = dir.join("data");
    let workspace = dir.join("ws");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("note.txt"), "hello\n");
    let mut state = State::new_with_data_dir(data.clone());
    state.set_workspace(&workspace);

    // Settings and Inbox are closable tabs.
    state.show_settings();
    assert!(state.tabs().tabs.contains(&TabKind::Settings));
    state.close_tab(SETTINGS_TAB);
    assert!(!state.tabs().tabs.contains(&TabKind::Settings));
    assert_eq!(state.center_tab(), CenterTab::Chat);
    state.open_inbox();
    assert!(state.tabs().tabs.contains(&TabKind::Inbox));
    state.close_tab(INBOX_TAB);
    assert!(!state.tabs().tabs.contains(&TabKind::Inbox));

    // Editable viewer: open async, edit, save, detect conflict, force save.
    state.open_file("note.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    assert!(state.viewer.is_some());
    state.enter_edit_mode();
    assert!(state.edit_mode);
    state.handle_key(KeyInput::Text("A".into()));
    assert!(
        state
            .editor
            .as_ref()
            .is_some_and(|editor| editor.dirty && editor.text.starts_with('A'))
    );
    let _ = fs::write(workspace.join("note.txt"), "external\n");
    state.save_editor(false);
    assert!(state.edit_mode, "conflict must keep edit mode");
    assert!(state.editor.as_ref().is_some_and(|editor| editor.conflict));
    state.save_editor(true);
    assert!(
        state.edit_mode && state.editor.as_ref().is_some_and(|e| !e.dirty),
        "saving keeps the buffer open for editing"
    );
    let saved = fs::read_to_string(workspace.join("note.txt")).unwrap_or_default();
    assert!(saved.starts_with('A'));

    // Plugin alias only runs after trust; hook commands come from enabled plugins.
    let plugin_dir = workspace.join(".lumen/plugins/fixture");
    let _ = fs::create_dir_all(&plugin_dir);
    let _ = fs::write(
        plugin_dir.join("lumen-plugin.json"),
        r#"{"name":"fixture","version":"1.0.0","commands":[{"alias":"helpme","command":"/help","description":"help"}],"permissions":["commands"]}"#,
    );
    state.refresh_plugins();
    assert_eq!(state.plugins.len(), 1);
    state.handle_command("/helpme");
    assert!(
        !state
            .active_session()
            .map(|session| session
                .messages
                .iter()
                .any(|msg| msg.text.contains("Commands:")))
            .unwrap_or(false)
    );
    state.refresh_plugins();
    let hash = state.plugin_manifest_hash("fixture");
    let _ = lumen_workspace::plugins::set_trusted(&data, "fixture", true, &hash);
    state.refresh_plugins();
    state.handle_command("/helpme");
    assert!(
        state
            .active_session()
            .map(|session| session
                .messages
                .iter()
                .any(|msg| msg.text.contains("Commands:")))
            .unwrap_or(false)
    );

    // CLI queue: OpenWorkspace is applied on the next tick.
    let other = dir.join("other");
    let _ = fs::create_dir_all(&other);
    let queued = lumen_companion::cli_queue::enqueue(
        &data,
        CliRequest::OpenWorkspace {
            path: other.to_string_lossy().into_owned(),
        },
    );
    assert!(queued.is_ok());
    state.force_queue_poll();
    state.tick();
    assert_eq!(
        fs::canonicalize(&state.cwd).ok(),
        fs::canonicalize(&other).ok()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dirty_editor_is_preserved_when_reentering_edit_mode() {
    let dir = fresh_dir("editor-preserve");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("note.txt"), "hello");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("note.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    assert!(state.edit_mode);
    state.handle_key(KeyInput::Text("X".into()));
    state.exit_edit_mode();
    assert!(!state.edit_mode);
    assert!(state.editor.as_ref().is_some_and(|editor| editor.dirty));
    state.enter_edit_mode();
    assert!(state.edit_mode);
    assert!(
        state
            .editor
            .as_ref()
            .is_some_and(|editor| editor.dirty && editor.text.starts_with('X'))
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn editor_undo_redo_select_all_cut_work() {
    let clipboard = install_clipboard_double();
    let dir = fresh_dir("editor-undo");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("note.txt"), "hello");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("note.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    state.handle_key(KeyInput::Text("A".into()));
    state.handle_key(KeyInput::Text("B".into()));
    assert!(state.editor.as_ref().is_some_and(|e| e.text == "ABhello"));
    // "AB" is one typing run: a single undo step.
    state.handle_key(KeyInput::Undo);
    assert!(state.editor.as_ref().is_some_and(|e| e.text == "hello"));
    state.handle_key(KeyInput::Redo);
    assert!(state.editor.as_ref().is_some_and(|e| e.text == "ABhello"));
    state.handle_key(KeyInput::SelectAll);
    state.handle_key(KeyInput::Cut);
    assert!(state.editor.as_ref().is_some_and(|e| e.text.is_empty()));
    assert_eq!(
        clipboard.copied().last().map(String::as_str),
        Some("ABhello")
    );
    state.handle_key(KeyInput::Undo);
    assert!(state.editor.as_ref().is_some_and(|e| e.text == "ABhello"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn save_bang_overwrites_after_disk_conflict() {
    let (mut state, dir) = fresh_state("save-bang");
    let file = dir.join("workspace/note.txt");
    let _ = fs::write(&file, "one\n");
    state.open_file("note.txt");
    assert!(wait_until(|| {
        state.tick();
        state.viewer.is_some()
    }));
    state.enter_edit_mode();
    if let Some(editor) = state.editor.as_mut() {
        editor.text = "mine\n".into();
        editor.dirty = true;
    }
    // Different length so the change is detected even within one mtime tick.
    let _ = fs::write(&file, "theirs changed on disk\n");
    state.handle_command("/save");
    assert!(
        state.status.contains("changed on disk"),
        "status={}",
        state.status
    );
    state.handle_command("/save!");
    assert!(state.status.starts_with("Saved"), "status={}", state.status);
    assert_eq!(fs::read_to_string(&file).unwrap_or_default(), "mine\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn format_returns_immediately_and_applies_on_tick() {
    let (mut state, dir) = editing_state("fmt-async", "let a = 1;\n");
    state.tools.format_runner = gated_upper;
    // The runner parks until released: `/format` returning with the job pending proves it is async.
    state.handle_command("/format");
    assert_eq!(state.status, "Formatting…");
    assert!(state.has_pending_io());
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("let a = 1;\n")
    );
    release(&dir.join("workspace"));
    assert!(wait_until(|| {
        state.tick();
        !state.has_pending_io() || state.tools.format_job.is_none()
    }));
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("LET A = 1;\n")
    );
    assert!(state.status.starts_with("Formatted"), "{}", state.status);
    assert!(state.editor.as_ref().is_some_and(|e| e.dirty));
}

#[test]
fn format_result_is_discarded_when_buffer_changed_meanwhile() {
    let (mut state, _dir) = editing_state("fmt-stale", "let a = 1;\n");
    state.tools.format_runner = slow_upper;
    state.handle_command("/format");
    state.handle_key(KeyInput::Text("x".into()));
    state.settle_background_jobs(CEILING);
    let text = state
        .editor
        .as_ref()
        .map(|e| e.text.clone())
        .unwrap_or_default();
    assert!(
        text.contains('x') && !text.contains("LET"),
        "text: {text:?}"
    );
    assert!(state.status.contains("discarded"), "{}", state.status);
}

#[test]
fn format_result_is_discarded_when_editor_closed() {
    let (mut state, _dir) = editing_state("fmt-closed", "let a = 1;\n");
    state.tools.format_runner = slow_upper;
    state.handle_command("/format");
    state.exit_edit_mode();
    assert!(state.editor.is_none());
    state.settle_background_jobs(CEILING);
    assert!(state.editor.is_none());
    assert!(state.status.contains("discarded"), "{}", state.status);
}

#[test]
fn second_format_request_does_not_start_another_job() {
    let (mut state, _dir) = editing_state("fmt-twice", "let a = 1;\n");
    state.tools.format_runner = slow_upper;
    state.handle_command("/format");
    state.handle_command("/format");
    assert_eq!(state.status, "Formatting…");
    state.settle_background_jobs(CEILING);
    assert!(state.status.starts_with("Formatted"));
}

#[test]
fn format_on_save_saves_after_formatting_completes() {
    let (mut state, dir) = editing_state("fmt-save", "let a = 1;\n");
    state.tools.format_runner = slow_upper;
    state.set_format_on_save(true);
    state.save_editor(false);
    let path = dir.join("workspace/note.rs");
    assert_eq!(
        fs::read_to_string(&path).unwrap_or_default(),
        "let a = 1;\n"
    );
    assert!(state.edit_mode, "save must wait for the formatter");
    state.settle_background_jobs(CEILING);
    assert_eq!(
        fs::read_to_string(&path).unwrap_or_default(),
        "LET A = 1;\n"
    );
    assert!(state.edit_mode, "saving keeps editing");
}

#[test]
fn format_on_save_aborts_when_formatter_fails() {
    let (mut state, dir) = editing_state("fmt-save-fail", "let a = 1;\n");
    state.tools.format_runner = failing_format;
    state.set_format_on_save(true);
    state.save_editor(false);
    state.settle_background_jobs(CEILING);
    assert!(
        state.status.starts_with("Format failed; save aborted"),
        "{}",
        state.status
    );
    assert!(state.edit_mode);
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default(),
        "let a = 1;\n"
    );
}

#[test]
fn format_on_save_cancels_when_buffer_changes_while_formatting() {
    let (mut state, dir) = editing_state("fmt-save-stale", "let a = 1;\n");
    state.tools.format_runner = slow_upper;
    state.set_format_on_save(true);
    state.save_editor(false);
    state.handle_key(KeyInput::Text("x".into()));
    state.settle_background_jobs(CEILING);
    assert!(state.status.contains("Save cancelled"), "{}", state.status);
    assert!(state.edit_mode);
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default(),
        "let a = 1;\n"
    );
}

#[cfg(unix)]
#[test]
fn lsp_start_does_not_block_the_ui_thread_and_stop_cancels_it() {
    let (mut state, _dir) = fresh_state("lsp-start-async");
    // `sleep` never answers `initialize`: the command returning at all, with the session still
    // starting, proves nothing waits for the handshake.
    state.handle_command("/lsp sleep 600");
    assert!(
        state.status.starts_with("Starting language server"),
        "{}",
        state.status
    );
    assert!(state.has_pending_io());
    state.handle_command("/lsp status");
    assert!(state.status.starts_with("LSP starting"), "{}", state.status);
    state.handle_command("/lsp stop");
    assert!(state.tools.lsp.is_none() && state.tools.lsp_job.is_none());
    assert_eq!(state.status, "LSP stopped");
    for _ in 0..3 {
        state.tick();
    }
    assert_eq!(
        state.status, "LSP stopped",
        "a stopped session must not report later"
    );
}

#[test]
fn lsp_start_failure_for_missing_command_is_reported() {
    let (mut state, _dir) = fresh_state("lsp-missing");
    state.handle_command("/lsp definitely-not-a-language-server");
    assert!(
        state.status.starts_with("LSP start failed"),
        "{}",
        state.status
    );
}

#[test]
fn opening_another_file_while_editor_dirty_is_blocked() {
    let dir = fresh_dir("dirty-open-block");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(
        workspace.join("one.txt"),
        "one
",
    );
    let _ = fs::write(
        workspace.join("two.txt"),
        "two
",
    );
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("one.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    state.handle_key(KeyInput::Text("X".into()));
    assert!(state.editor.as_ref().is_some_and(|editor| editor.dirty));
    state.open_file("two.txt");
    assert!(
        state.status.contains("Unsaved edits"),
        "status={}",
        state.status
    );
    assert_eq!(state.tree.pending_open, 0);
    assert_eq!(
        state.viewer.as_ref().map(|viewer| viewer.path.as_str()),
        Some("one.txt")
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn editor_keys_still_route_when_center_tab_or_focus_differs() {
    let dir = fresh_dir("editor-route");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("note.txt"), "hello");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("note.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    state.show_center(CenterTab::Settings);
    state.set_focus(FocusArea::Files);
    state.draft = "keep".into();
    state.handle_key(KeyInput::Text("Z".into()));
    assert!(
        state
            .editor
            .as_ref()
            .is_some_and(|editor| editor.text.starts_with('Z'))
    );
    assert_eq!(state.draft, "keep");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn incremental_viewer_rows_always_equal_a_full_rebuild() {
    use crate::editor::editor_plain_lines;
    use crate::editor::metrics::sync_plain_lines;
    let mut text = String::new();
    let mut rows = editor_plain_lines(&text);
    // Deterministic pseudo-random edits: insert, delete a span, split and join lines.
    let mut seed = 0x2545_f491_u64;
    let mut next = move |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound.max(1) as u64) as usize
    };
    for step in 0..600 {
        let chars: Vec<char> = text.chars().collect();
        let at = next(chars.len() + 1);
        match next(5) {
            0 | 1 => {
                let piece = ["a", "bc", "\n", "x\ny", "é", ""][next(6)];
                text = chars[..at].iter().collect::<String>()
                    + piece
                    + &chars[at..].iter().collect::<String>();
            }
            2 => {
                let to = (at + next(6)).min(chars.len());
                text = chars[..at].iter().chain(&chars[to..]).collect();
            }
            3 => text.push_str("\n\n"),
            _ => text.clear(),
        }
        sync_plain_lines(&mut rows, &text);
        assert_eq!(rows, editor_plain_lines(&text), "step {step}: {text:?}");
    }
}

#[test]
fn a_keystroke_reallocates_only_the_edited_row() {
    use crate::editor::metrics::sync_plain_lines;
    let text: String = (0..2000).map(|n| format!("line {n}\n")).collect();
    let mut rows: Vec<String> = Vec::new();
    sync_plain_lines(&mut rows, &text);
    let pointers: Vec<*const u8> = rows.iter().map(|row| row.as_ptr()).collect();
    let edited = text.replacen("line 1000\n", "line 1000!\n", 1);
    sync_plain_lines(&mut rows, &edited);
    assert_eq!(rows.len(), 2000);
    let moved = rows
        .iter()
        .zip(&pointers)
        .filter(|(row, ptr)| row.as_ptr() != **ptr)
        .count();
    // `<= 1`: the edited row may grow in place (`realloc` is free to), no other row may move.
    assert!(
        moved <= 1,
        "only the edited row may be a new allocation: {moved} moved"
    );
    assert_eq!(rows[1000], "line 1000!");
}

#[test]
fn saving_keeps_the_buffer_the_caret_and_the_undo_history() {
    let (mut state, dir) = editing_state("save-keeps-editing", "one\n");
    state.handle_key(KeyInput::Text("X".into()));
    state.handle_key(KeyInput::Text("Y".into()));
    state.save_editor(false);
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default(),
        "XYone\n"
    );
    let editor = state.editor.as_ref();
    assert!(state.edit_mode && editor.is_some_and(|e| !e.dirty && e.cursor == 2));
    state.handle_key(KeyInput::Text("Z".into()));
    assert!(state.editor.as_ref().is_some_and(|e| e.dirty));
    state.handle_key(KeyInput::Undo);
    state.handle_key(KeyInput::Undo);
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("one\n"),
        "undo reaches back past the save"
    );
}
