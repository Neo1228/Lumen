//! State tests: the General pane's tab order, auto save and confirmations.

use super::support::*;
use crate::*;
use lumen_core::tabs::TabKind;
use lumen_input::KeyInput;
use std::fs;
use std::time::Duration;

#[test]
fn auto_save_writes_after_the_buffer_rests() {
    let dir = fresh_dir("auto-save");
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("note.txt"), "hello\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("note.txt");
    wait_for(&mut state, |s| s.preview.viewer.is_some());
    state.enter_edit_mode();
    state.set_auto_save(true);
    state.store.clock.freeze();
    state.handle_key(KeyInput::Text("A".into()));
    assert!(
        state
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.dirty)
    );
    // First look records the buffer; a pause shorter than the delay saves nothing.
    assert!(!state.autosave_tick());
    state.store.clock.advance(Duration::from_millis(400));
    assert!(!state.autosave_tick());
    assert_eq!(
        fs::read_to_string(workspace.join("note.txt")).unwrap_or_default(),
        "hello\n"
    );
    // Typing again restarts the pause.
    state.handle_key(KeyInput::Text("B".into()));
    state.store.clock.advance(Duration::from_millis(900));
    assert!(!state.autosave_tick());
    state.store.clock.advance(Duration::from_millis(900));
    assert!(!state.autosave_tick());
    state.store.clock.advance(AUTO_SAVE_PAUSE);
    assert!(state.autosave_tick());
    let saved = fs::read_to_string(workspace.join("note.txt")).unwrap_or_default();
    assert!(saved.starts_with("AB") || saved.contains("AB"), "{saved:?}");
}

#[test]
fn closing_a_running_chat_needs_a_second_ask_unless_switched_off() {
    let (mut state, _dir) = fresh_state("confirm-close-running");
    let kind = TabKind::Session("s1".into());
    assert!(!state.close_needs_second_ask(&kind, false));
    assert!(state.close_needs_second_ask(&kind, true));
    assert!(!state.close_needs_second_ask(&kind, true));
    assert!(state.close_needs_second_ask(&kind, true));
    state.set_confirm_close_running(false);
    assert!(!state.close_needs_second_ask(&kind, true));
    let reloaded = State::new_with_data_dir(_dir.join("data"));
    assert!(!reloaded.settings_ui().prefs().confirm_close_running);
}

#[test]
fn editor_typography_and_save_preferences_persist_and_clamp() {
    let (mut state, dir) = fresh_state("editor-prefs");
    state.set_editor_font_family(TerminalFontFamily::FiraCode);
    state.set_editor_font_weight(750);
    state.step_editor_font_weight(1);
    state.set_editor_line_height(1.6);
    state.set_editor_ligatures(EditorLigatures::Auto);
    state.set_editor_end_of_line(EditorEndOfLine::Crlf);
    state.set_auto_save_delay_ms(2_000);
    state.set_diff_default_view(DiffDefaultView::SideBySide);
    state.set_diff_wrap_lines(true);
    state.set_diff_collapse_unchanged(true);
    state.set_markdown_default_view(MarkdownDefaultView::Split);

    let prefs = state.settings_ui().prefs();
    assert_eq!(prefs.editor_font_family(), Some("Fira Code"));
    assert_eq!(prefs.editor_font_weight(), 850);
    assert!(
        prefs.editor_ligatures_enabled(),
        "Auto enables known ligature families"
    );
    assert_eq!(prefs.auto_save_delay_ms(), 2_000);
    // 13 px * 1.6 rounds to 21 px; 24 px is used as pixels; 0 is automatic (font + 7).
    assert_eq!(prefs.editor_row_height(13.0), 21.0);
    assert_eq!(state.editor_row_height(), 21.0);
    assert_eq!(
        Prefs {
            editor_line_height: 24.0,
            ..prefs.clone()
        }
        .editor_row_height(13.0),
        24.0
    );
    assert_eq!(
        Prefs {
            editor_line_height: 0.0,
            ..prefs.clone()
        }
        .editor_row_height(13.0),
        20.0
    );

    let reloaded = reload(&dir);
    let saved = reloaded.settings_ui().prefs();
    assert_eq!(saved.editor_font_family, TerminalFontFamily::FiraCode);
    assert_eq!(saved.editor_font_weight, 850);
    assert_eq!(saved.editor_line_height, 1.6);
    assert_eq!(saved.editor_ligatures, EditorLigatures::Auto);
    assert_eq!(saved.editor_end_of_line, EditorEndOfLine::Crlf);
    assert_eq!(saved.auto_save_delay_ms, 2_000);
    assert_eq!(saved.diff_default_view, DiffDefaultView::SideBySide);
    assert!(saved.diff_wrap_lines && saved.diff_collapse_unchanged);
    assert_eq!(saved.markdown_default_view, MarkdownDefaultView::Split);
    assert!(saved.editor_ligatures_enabled());
}

#[test]
fn line_ending_preference_rewrites_tidy_text_on_save() {
    use crate::pane_prefs::convert_eol;
    assert_eq!(convert_eol("a\r\nb\n", EditorEndOfLine::Auto), "a\r\nb\n");
    assert_eq!(convert_eol("a\r\nb\n", EditorEndOfLine::Lf), "a\nb\n");
    assert_eq!(convert_eol("a\nb\r\n", EditorEndOfLine::Crlf), "a\r\nb\r\n");
    let dir = fresh_dir("editor-eol");
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("note.txt"), "first\nsecond\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("note.txt");
    wait_for(&mut state, |s| s.preview.viewer.is_some());
    state.enter_edit_mode();
    state.set_editor_end_of_line(EditorEndOfLine::Crlf);
    state.handle_key(KeyInput::Text("x".into()));
    state.save_editor(false);
    let saved = fs::read_to_string(workspace.join("note.txt")).unwrap_or_default();
    assert!(saved.contains("\r\n"), "{saved:?}");
    assert!(!saved.replace("\r\n", "").contains('\n'), "{saved:?}");
}

#[test]
fn retired_settings_move_to_the_ones_that_replaced_them() {
    let (mut state, dir) = fresh_state("depth-retired");
    let data = state.host.data_dir.clone();
    state.app.settings_ui.workflow.worktree_location = "data".to_owned();
    state
        .app
        .settings_ui
        .general_file
        .adopt_worktree_location(&mut state.app.settings_ui.workflow, &data);
    assert_eq!(
        state.workspace_dir(),
        data.join("worktrees").to_string_lossy()
    );
    assert!(!state.app.settings_ui.workflow.worktrees_in_data_dir());
    state.app.settings_ui.prefs.voice_model_location = 1;
    state.app.settings_ui.prefs.adopt_voice_location();
    assert_eq!(
        state.app.settings_ui.prefs.dictation_engine,
        DictationEngine::Endpoint
    );
    assert_eq!(state.app.settings_ui.prefs.voice_model_location, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn two_windows_on_one_data_folder_keep_each_others_settings() {
    let (mut first, dir) = fresh_state("shared-settings");
    let data = dir.join("data");
    let mut second = State::new_with_data_dir(data.clone());
    first.set_word_wrap(false);
    second.set_editor_font_size(15.5);
    first.set_default_agent("codex");
    second.set_agent_permission_default(AgentPermission::Full);
    second.poll_shared_settings();
    first.poll_shared_settings();
    for state in [&first, &second] {
        assert!(!state.settings_ui().prefs().word_wrap());
        assert_eq!(state.settings_ui().prefs().editor_font_size(), 15.5);
        assert_eq!(state.pane_prefs().default_agent, "codex");
        assert_eq!(state.pane_prefs().permission, AgentPermission::Full);
    }
    let reloaded = State::new_with_data_dir(data);
    assert!(!reloaded.settings_ui().prefs().word_wrap());
    assert_eq!(reloaded.settings_ui().prefs().editor_font_size(), 15.5);
    assert_eq!(reloaded.pane_prefs().default_agent, "codex");
}
