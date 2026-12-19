//! State tests: the General pane's tab order, auto save and confirmations.

use std::fs;
use std::time::Duration;

use super::support::*;
use crate::*;
use lumen_core::tabs::TabKind;
use lumen_input::KeyInput;

#[test]
fn most_recent_tab_order_alternates_between_two_tabs() {
    let (mut state, _dir) = fresh_state("tab-order-mru");
    state.open_inbox();
    state.note_tab_active();
    state.show_settings();
    state.note_tab_active();
    assert_eq!(state.tabs().active, TabKind::Settings);
    state.cycle_tab(1);
    assert_eq!(state.tabs().active, TabKind::Inbox);
    state.note_tab_active();
    state.cycle_tab(1);
    assert_eq!(state.tabs().active, TabKind::Settings);
}

#[test]
fn position_tab_order_walks_the_strip_and_persists() {
    let (mut state, dir) = fresh_state("tab-order-position");
    state.open_inbox();
    state.show_settings();
    state.set_tab_order(TabOrder::Position);
    let tabs = state.tabs().tabs.clone();
    let at = tabs.iter().position(|tab| *tab == TabKind::Settings);
    state.cycle_tab(1);
    let next = (at.unwrap_or(0) + 1) % tabs.len();
    assert_eq!(state.tabs().active, tabs[next]);
    let reloaded = State::new_with_data_dir(dir.join("data"));
    assert_eq!(reloaded.settings_ui().prefs().tab_order, TabOrder::Position);
}

#[test]
fn auto_save_writes_after_the_buffer_rests() {
    let dir = fresh_dir("auto-save");
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("note.txt"), "hello\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("note.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    state.set_auto_save(true);
    state.store.clock.freeze();
    state.handle_key(KeyInput::Text("A".into()));
    assert!(state.editor.as_ref().is_some_and(|editor| editor.dirty));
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
fn auto_save_off_leaves_the_file_alone() {
    let dir = fresh_dir("auto-save-off");
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("note.txt"), "hello\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("note.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    state.store.clock.freeze();
    state.handle_key(KeyInput::Text("A".into()));
    state.autosave_tick();
    state.store.clock.advance(Duration::from_secs(10));
    assert!(!state.autosave_tick());
    assert_eq!(
        fs::read_to_string(workspace.join("note.txt")).unwrap_or_default(),
        "hello\n"
    );
}

#[test]
fn automation_removal_asks_twice_until_the_confirmation_is_off() {
    let (mut state, _dir) = fresh_state("confirm-automation");
    assert!(state.settings_ui().prefs().confirm_delete_automation);
    state.settings_remove_automation("missing");
    assert!(
        state
            .settings_ui()
            .confirm_armed(&Confirm::AutomationRemove("missing".into()))
    );
    state.settings_remove_automation("missing");
    assert!(
        !state
            .settings_ui()
            .confirm_armed(&Confirm::AutomationRemove("missing".into()))
    );
    state.set_confirm_delete_automation(false);
    state.settings_remove_automation("missing");
    assert!(
        !state
            .settings_ui()
            .confirm_armed(&Confirm::AutomationRemove("missing".into()))
    );
}

#[test]
fn workspace_removal_confirmation_follows_the_toggle() {
    let (mut state, dir) = fresh_state("confirm-workspace");
    assert!(state.confirm_delete_workspace());
    state.set_confirm_delete_workspace(false);
    assert!(!state.confirm_delete_workspace());
    let reloaded = State::new_with_data_dir(dir.join("data"));
    assert!(!reloaded.confirm_delete_workspace());
    state.set_confirm_delete_workspace(true);
    assert!(state.confirm_delete_workspace());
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
fn editor_auto_and_off_ligatures_follow_the_family() {
    let (mut state, _dir) = fresh_state("editor-ligatures");
    state.set_editor_font_family(TerminalFontFamily::Menlo);
    state.set_editor_ligatures(EditorLigatures::Auto);
    assert!(!state.settings_ui().prefs().editor_ligatures_enabled());
    state.set_editor_font_family(TerminalFontFamily::Default);
    state.set_terminal_font_family(TerminalFontFamily::JetBrainsMono);
    assert_eq!(
        state.settings_ui().prefs().editor_font_family(),
        Some("JetBrains Mono")
    );
    assert!(state.settings_ui().prefs().editor_ligatures_enabled());
    state.set_editor_ligatures(EditorLigatures::Off);
    assert!(!state.settings_ui().prefs().editor_ligatures_enabled());
    state.set_editor_ligatures(EditorLigatures::On);
    assert!(state.settings_ui().prefs().editor_ligatures_enabled());
    state.set_editor_font_weight(0);
    assert_eq!(
        state.settings_ui().prefs().editor_font_weight(),
        EDITOR_WEIGHT_MIN
    );
    state.set_auto_save_delay_ms(1);
    assert_eq!(
        state.settings_ui().prefs().auto_save_delay_ms(),
        AUTO_SAVE_DELAY_MIN
    );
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
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    state.set_editor_end_of_line(EditorEndOfLine::Crlf);
    state.handle_key(KeyInput::Text("x".into()));
    state.save_editor(false);
    let saved = fs::read_to_string(workspace.join("note.txt")).unwrap_or_default();
    assert!(saved.contains("\r\n"), "{saved:?}");
    assert!(!saved.replace("\r\n", "").contains('\n'), "{saved:?}");
}

#[test]
fn markdown_default_view_opens_files_in_the_chosen_mode() {
    let dir = fresh_dir("markdown-view");
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("preview.md"), "# Title\n\ntext\n");
    let _ = fs::write(workspace.join("split.md"), "# Title\n\ntext\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.set_markdown_default_view(MarkdownDefaultView::Preview);
    state.open_file("preview.md");
    wait_for(&mut state, |s| s.viewer.is_some());
    assert!(state.inspector().viewer_preview);
    assert!(!state.inspector().viewer_split_preview);
    state.set_markdown_default_view(MarkdownDefaultView::Split);
    state.open_file("split.md");
    wait_for(&mut state, |s| {
        s.viewer.is_some() && s.inspector().viewer_split_preview
    });
    assert!(state.inspector().viewer_split_preview);
    assert!(!state.inspector().viewer_preview);
}

#[test]
fn focused_suppression_and_quiet_schedule_preferences_apply() {
    let (mut state, dir) = fresh_state("notify-focused");
    state.notifications = true;
    state.set_window_focused(true);
    assert!(state.settings_ui().prefs().suppress_when_focused);
    assert_eq!(
        state.notification_delivery_for("turn").blocked,
        Some(DeliveryBlock::WindowFocused)
    );
    state.set_suppress_when_focused(false);
    assert_ne!(
        state.notification_delivery_for("turn").blocked,
        Some(DeliveryBlock::WindowFocused)
    );
    state.set_quiet_hours(true);
    state.set_quiet_hours_range(23 * 60, 6 * 60);
    state.adjust_quiet_start(60);
    let prefs = state.settings_ui().prefs();
    assert_eq!(prefs.quiet_start, 0);
    assert_eq!(prefs.quiet_end, 6 * 60);
    let reloaded = reload(&dir);
    assert!(!reloaded.settings_ui().prefs().suppress_when_focused);
    assert!(reloaded.settings_ui().prefs().quiet_hours);
    assert_eq!(reloaded.settings_ui().prefs().quiet_start, 0);
}

#[test]
fn terminal_palette_follows_app_theme_and_sidebar_width_persists() {
    use lumen_terminal::terminal::TerminalPalette;
    let (mut state, dir) = fresh_state("appearance-follow");
    state.set_theme(true);
    state.set_terminal_follows_app_theme(true);
    assert_eq!(state.terminal_colors(), TerminalPalette::Midnight.colors());
    state.set_theme(false);
    assert_eq!(state.terminal_colors(), TerminalPalette::Paper.colors());
    state.set_terminal_follows_app_theme(false);
    state.set_terminal_palette(TerminalPalette::Orchid);
    assert_eq!(state.terminal_colors(), TerminalPalette::Orchid.colors());

    state.set_sidebar_width(300.0);
    assert_eq!(state.panels().sidebar_width, 300.0);
    state.set_sidebar_width(9_999.0);
    assert_eq!(
        state.panels().sidebar_width,
        lumen_core::layout::LEFT_SIDEBAR_MAX
    );
    state.set_sidebar_width(300.0);
    let reloaded = reload(&dir);
    assert!(!reloaded.settings_ui().prefs().terminal_follows_app_theme);
    assert_eq!(reloaded.panels().sidebar_width, 300.0);
}
