//! The terminal's context menu, clear / reset, rename, dropped files, find options and the
//! directory label, driven through `State` against real shells on a PTY.

use std::path::Path;

use super::tests::NO_MODS;
use super::tests::{Harness, PROBE};

fn labels(h: &Harness) -> Vec<String> {
    h.state
        .context_menu_entries("terminal.body")
        .into_iter()
        .map(|entry| entry.label)
        .collect()
}

fn run_row(h: &mut Harness, label: &str) {
    let Some(entry) = h
        .state
        .context_menu_entries("terminal.body")
        .into_iter()
        .find(|entry| entry.label == label)
    else {
        panic!("no menu row {label}: {:?}", labels(h));
    };
    assert!(entry.enabled, "{label} is enabled");
    h.state.run_menu_action(entry.action);
}

#[test]
fn clear_screen_erases_history_and_the_row_and_slash_command_agree() {
    let mut h = Harness::run(super::tests::HISTORY);
    h.wait_text("ENDMARK");
    assert!(
        h.state
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(|s| s.history_len() > 0)
    );
    run_row(&mut h, "Clear Screen");
    let session = h.state.terms.term.session.as_ref().expect("live");
    assert_eq!(session.history_len(), 0, "the scrollback is gone");
    assert!(!h.screen().contains("line5"), "{}", h.screen());
    assert_eq!(h.state.status, "Terminal cleared");
    // Cmd+Shift+K clears too on macOS (Cmd+K stays the command palette).
    if cfg!(target_os = "macos") {
        h.state.terminal_send(b"");
        assert!(h.state.handle_chord(lumen_input::Chord {
            key: lumen_input::ChordKey::Char('k'),
            mods: lumen_input::ChordMods {
                shift: true,
                alt: false,
                cmd: true,
            },
        }));
    }
    h.state.handle_command("/terminal clear");
    assert_eq!(h.state.status, "Terminal cleared");
}

#[test]
fn reset_terminal_switches_off_modes_a_crashed_program_left_on() {
    let mut h = Harness::run(PROBE);
    h.wait_text("PROBE");
    assert!(
        h.state
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(|s| s.modes().reports_mouse() && s.modes().bracketed_paste),
        "the probe turned the modes on"
    );
    run_row(&mut h, "Reset Terminal");
    let modes = h.state.terms.term.session.as_ref().expect("live").modes();
    assert!(!modes.reports_mouse());
    assert!(!modes.bracketed_paste);
    assert!(!modes.focus_events);
    assert_eq!(h.state.status, "Terminal input modes reset");
    // Plain clicks select again instead of reporting to the program.
    h.click(1, 1, 1, NO_MODS);
    assert!(h.state.terminal_dragging());
}

#[test]
fn a_dropped_file_is_typed_quoted_at_the_prompt_and_only_while_the_terminal_has_the_keyboard() {
    let mut h = Harness::run(PROBE);
    h.wait_text("PROBE");
    h.state.attach_dropped_path(Path::new("/tmp/my file's.txt"));
    h.wait_text("'/tmp/my file'\\''s.txt'");
    assert!(
        h.state.composer.draft.is_empty(),
        "the composer got nothing"
    );
    // With the chat focused the file attaches to the composer as before.
    h.state.set_focus(crate::types::FocusArea::Chat);
    h.state.select_center_chat();
    h.state.attach_dropped_path(Path::new("/tmp/plain.txt"));
    assert!(
        h.state.composer.draft.contains("plain.txt"),
        "{}",
        h.state.composer.draft
    );
}

#[test]
fn zoom_shortcuts_follow_the_focused_surface_and_add_to_chat_quotes_the_selection() {
    let mut h = Harness::run(PROBE);
    h.wait_text("PROBE");
    let font = h.state.settings_ui().prefs().terminal_font_size();
    let ui = h.state.ui_zoom();
    h.state.run_keymap_action_id("zoom.in");
    assert!(h.state.terminal_font_px() > font, "this pane zooms");
    assert!(
        (h.state.settings_ui().prefs().terminal_font_size() - font).abs() < f32::EPSILON,
        "the saved size stays"
    );
    assert!(
        (h.state.ui_zoom() - ui).abs() < f32::EPSILON,
        "UI zoom stays"
    );
    h.state.run_keymap_action_id("zoom.reset");
    assert!((h.state.terminal_font_px() - font).abs() < f32::EPSILON);
    assert!(!h.state.terminal_pane_zoomed());

    h.state
        .terms
        .term
        .session
        .as_ref()
        .expect("live")
        .select_all();
    run_row(&mut h, "Add to Chat");
    assert!(
        h.state.composer.draft.starts_with("> "),
        "{}",
        h.state.composer.draft
    );
}
