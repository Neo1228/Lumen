//! The Shortcuts pane: click a chord to record, a refused chord shows its reason, reset restores.

use super::*;
use crate::state::{SettingsPane, ShortcutRow};
use lumen_framework::{Chord, ChordKey, ChordMods};
use std::cell::RefCell;

fn pane_runtime(name: &str) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.show_settings_pane(SettingsPane::Shortcuts);
    state.handle_resize(1512.0, 3000.0);
    let runtime = runtime_for(state, (1512.0, 3000.0));
    (dir, runtime)
}

fn chord(ch: char, shift: bool) -> Chord {
    Chord {
        key: ChordKey::Char(ch),
        mods: ChordMods {
            shift,
            alt: false,
            cmd: true,
        },
    }
}

#[test]
fn click_a_chord_record_a_new_one_then_reset() {
    let (_dir, mut runtime) = pane_runtime("shortcuts-pane");
    click(&mut runtime, "settings.shortcut.sidebar.toggle.0");
    assert!(runtime.tree_text().contains("Press keys"));
    // A taken chord waits for a decision and the row says who owns it.
    runtime.state_mut().handle_chord(chord('k', false));
    runtime.frame(0.0);
    assert!(
        runtime
            .tree_text()
            .contains("already used by Command palette")
    );
    assert!(!runtime.state().shortcuts_modified());
    // A free chord is saved.
    runtime.state_mut().handle_chord(chord('x', true));
    runtime.frame(0.0);
    assert!(runtime.state().shortcuts_modified());
    assert!(!runtime.tree_text().contains("Press keys"));
    click(&mut runtime, "settings.select.sidebar.toggle");
    click(&mut runtime, "settings.shortcut.sidebar.toggle.menu.reset");
    assert!(!runtime.state().shortcuts_modified());
    // Add a second chord from the row menu, then cancel.
    click(&mut runtime, "settings.select.sidebar.toggle");
    click(&mut runtime, "settings.shortcut.sidebar.toggle.menu.add");
    assert!(runtime.tree_text().contains("Press keys"));
    click(&mut runtime, "settings.shortcut.sidebar.toggle.cancel");
    assert!(!runtime.tree_text().contains("Press keys"));
}

thread_local! {
    /// The row and pane width `probe_view` draws.
    static PROBE: RefCell<Option<(ShortcutRow, f32)>> = const { RefCell::new(None) };
}

#[test]
fn a_taken_chord_offers_swap_and_reassign() {
    let (_dir, mut runtime) = pane_runtime("shortcuts-conflict");
    click(&mut runtime, "settings.shortcut.sidebar.toggle.0");
    runtime.state_mut().handle_chord(chord('k', false));
    runtime.frame(0.0);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=settings.shortcut.sidebar.toggle.swap "));
    assert!(text.contains("key=settings.shortcut.sidebar.toggle.reassign "));
    click(&mut runtime, "settings.shortcut.sidebar.toggle.swap");
    // Sidebar now owns the palette chord and the palette took the sidebar's old one.
    assert_eq!(runtime.state().shortcut_label("sidebar.toggle"), {
        let mac = cfg!(target_os = "macos");
        if mac { "\u{2318}K" } else { "Ctrl+K" }.to_owned()
    });
    assert_eq!(
        runtime.state().shortcut_label("palette.commands"),
        if cfg!(target_os = "macos") {
            "\u{2318}B"
        } else {
            "Ctrl+B"
        }
    );
}

#[test]
fn reassigning_a_taken_chord_unassigns_its_owner() {
    let (_dir, mut runtime) = pane_runtime("shortcuts-reassign");
    click(&mut runtime, "settings.shortcut.sidebar.toggle.0");
    runtime.state_mut().handle_chord(chord('k', false));
    runtime.frame(0.0);
    click(&mut runtime, "settings.shortcut.sidebar.toggle.reassign");
    assert_eq!(runtime.state().shortcut_label("palette.commands"), "");
    assert!(!runtime.state().shortcut_label("sidebar.toggle").is_empty());
}

#[test]
fn a_key_without_a_modifier_is_refused_and_recording_goes_on() {
    let (_dir, mut runtime) = pane_runtime("shortcuts-bare-key");
    click(&mut runtime, "settings.shortcut.sidebar.toggle.0");
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Text("q".into()));
    runtime.frame(0.0);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("needs a modifier"));
    assert!(text.contains("Press keys"));
    assert!(!runtime.state().shortcuts_modified());
}

#[test]
fn escape_cancels_a_pending_conflict() {
    let (_dir, mut runtime) = pane_runtime("shortcuts-escape");
    click(&mut runtime, "settings.shortcut.sidebar.toggle.0");
    runtime.state_mut().handle_chord(chord('k', false));
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Escape);
    runtime.frame(0.0);
    let text = runtime.tree_text().to_owned();
    assert!(!text.contains("Press keys"));
    assert!(!text.contains("key=settings.shortcut.sidebar.toggle.swap "));
    assert!(!runtime.state().shortcuts_modified());
}

#[test]
fn reset_all_asks_before_it_resets() {
    let (_dir, mut runtime) = pane_runtime("shortcuts-reset-all");
    runtime.state_mut().disable_shortcut("sidebar.toggle");
    runtime.frame(0.0);
    assert!(runtime.state().shortcuts_modified());
    click(&mut runtime, "settings.select.shortcut_file_actions");
    click(&mut runtime, "settings.shortcuts.menu.reset");
    assert!(runtime.state().shortcuts_modified());
    assert!(runtime.state().shortcuts_reset_pending());
    click(&mut runtime, "settings.shortcuts.reset_cancel");
    assert!(runtime.state().shortcuts_modified());
    click(&mut runtime, "settings.select.shortcut_file_actions");
    click(&mut runtime, "settings.shortcuts.menu.reset");
    click(&mut runtime, "settings.shortcuts.reset_confirm");
    assert!(!runtime.state().shortcuts_modified());
    assert!(!runtime.state().shortcuts_reset_pending());
}
