//! Terminal state that needs no shell, so it runs on every platform.

use crate::State;

#[test]
fn terminal_palette_and_scrollback_preferences_round_trip() {
    use lumen_terminal::terminal::TerminalPalette;
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-terminal", "portable");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_terminal_palette(TerminalPalette::Ember);
    state.set_terminal_scrollback(2_000);
    assert_eq!(state.terminal_palette(), TerminalPalette::Ember);
    assert_eq!(
        state.terminal_colors().background,
        TerminalPalette::Ember.colors().background
    );
    assert_eq!(state.app.settings_ui.prefs().terminal_scrollback(), 2_000);
    let config = state.app.settings_ui.prefs().terminal_config();
    assert_eq!(config.scrollback, Some(2_000));
    assert_eq!(config.palette, TerminalPalette::Ember);
    // The font preference feeds the grid metric estimates.
    state.set_terminal_font_size(18.0);
    let (cell_w, row_h) = state.terminal_metrics();
    assert!(row_h > 20.0 && cell_w > 10.0, "{cell_w} {row_h}");
    let stored = lumen_state_prefs_file(&dir);
    assert!(stored.contains("ember"), "{stored}");
    drop(state);
}

fn lumen_state_prefs_file(dir: &std::path::Path) -> String {
    std::fs::read_to_string(dir.join(lumen_core::paths::PREFERENCES_FILE)).unwrap_or_default()
}

#[test]
fn mobile_viewport_restore_without_a_view_recovers_the_desktop_grid() {
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-terminal", "portable");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let (cols, rows, _, _) = state.terminal_mobile_viewport_info();
    state.terminal_mobile_viewport(45, 20);
    assert_eq!(state.terminal_mobile_viewport_info().0, 45);
    assert!(state.terminal_restore_for_desktop());
    let (after_cols, after_rows, _, _) = state.terminal_mobile_viewport_info();
    assert_eq!((after_cols, after_rows), (cols, rows));
    drop(state);
}
