//! The Shortcuts pane: click a chord to record, a refused chord shows its reason, reset restores.

use super::*;
use crate::state::{SettingsPane, ShortcutRow};
use crate::view::settings::shortcuts::shortcut_row;
use lumen_framework::{Chord, ChordKey, ChordMods, Cx};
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
    runtime.state_mut().handle_chord(chord('b', true));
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

#[test]
fn fixed_rows_have_no_recorder() {
    let (_dir, runtime) = pane_runtime("shortcuts-fixed");
    let text = runtime.tree_text();
    assert!(!text.contains("key=settings.shortcut.app.quit.0 "));
    assert!(text.contains("Quit"));
}

thread_local! {
    /// The row and pane width `probe_view` draws.
    static PROBE: RefCell<Option<(ShortcutRow, f32)>> = const { RefCell::new(None) };
}

fn probe_view(state: &State, _cx: &mut Cx<State>) -> El {
    PROBE.with(|probe| {
        let probe = probe.borrow();
        let (row, content_w) = probe.as_ref().expect("probe row");
        shortcut_row(state, row, *content_w, "")
    })
}

fn caps(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| (*key).to_owned()).collect()
}

/// A row whose key caps are the words non-macOS hosts show (`Ctrl`, `Shift`, `Backspace`), the
/// widest labels a chord gets.
fn wide_row(chords: &[&[&str]], modified: bool, recording: Option<usize>) -> ShortcutRow {
    ShortcutRow {
        id: "probe",
        title: "Probe action with a title long enough to wrap in a narrow pane",
        chords: chords.iter().map(|keys| keys.join("+")).collect(),
        parts: chords.iter().map(|keys| caps(keys)).collect(),
        fixed: false,
        modified,
        recording,
        error: None,
        conflict: false,
        restorable: false,
        category: crate::state::ShortcutCategory::Global,
        scope: crate::state::ShortcutScope::Global,
        clashes: Vec::new(),
        needs_modifier: false,
        pending: None,
    }
}

/// Every control of a shortcut row (chord recorders, remove, add, Disable, Reset) stays inside the
/// pane whatever the key cap labels measure: the controls wrap onto further lines under the
/// title instead of running past the edge, so no label is clipped. The row reads its widths from
/// the measured elements, so the result does not depend on which glyphs the host font supplies.
#[test]
fn shortcut_controls_wrap_inside_the_pane_for_any_key_cap_width() {
    let two: &[&[&str]] = &[
        &["Ctrl", "Alt", "Shift", "Backspace"],
        &["Ctrl", "Shift", "PageDown"],
    ];
    let three: &[&[&str]] = &[
        &["Ctrl", "="],
        &["Ctrl", "Shift", "="],
        &["Ctrl", "Alt", "F12"],
    ];
    let cases = [
        wide_row(two, false, None),
        wide_row(two, true, None),
        wide_row(three, true, None),
        wide_row(two, true, Some(1)),
        wide_row(two, true, Some(2)),
        wide_row(&[], true, None),
    ];
    let mut wrapped = false;
    for (index, shortcut) in cases.iter().enumerate() {
        for content_w in [316.0_f32, 380.0, 460.0, 640.0, 900.0] {
            let dir = temp_dir(&format!("shortcut-wrap-{index}"));
            let state = State::new_with_data_dir(dir.to_path_buf());
            PROBE.with(|probe| *probe.borrow_mut() = Some((shortcut.clone(), content_w)));
            let mut runtime = Runtime::new(state, probe_view, (content_w, 600.0), Env::default());
            runtime.frame(0.0);
            let text = runtime.tree_text().to_owned();
            let mut ys = std::collections::BTreeSet::new();
            for line in text
                .lines()
                .filter(|line| line.contains("key=settings.shortcut.probe."))
            {
                let (x, y, w, _) = tree_rect(line, "key=");
                assert!(
                    x >= -0.5 && x + w <= content_w + 0.5,
                    "case {index} at {content_w}px: control runs past the pane ({x}+{w}): {line}"
                );
                ys.insert(y.round() as i32);
            }
            assert!(!ys.is_empty(), "case {index}: no controls in {text}");
            wrapped |= ys.len() > 1 && content_w < 400.0;
        }
    }
    assert!(
        wrapped,
        "the narrowest pane should have wrapped some controls onto a second line"
    );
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
    click(&mut runtime, "settings.shortcuts.reset_all");
    assert!(runtime.state().shortcuts_modified());
    assert!(runtime.state().shortcuts_reset_pending());
    click(&mut runtime, "settings.shortcuts.reset_cancel");
    assert!(runtime.state().shortcuts_modified());
    click(&mut runtime, "settings.shortcuts.reset_all");
    click(&mut runtime, "settings.shortcuts.reset_confirm");
    assert!(!runtime.state().shortcuts_modified());
    assert!(!runtime.state().shortcuts_reset_pending());
}

#[test]
fn category_and_scope_filters_narrow_the_list() {
    let (_dir, mut runtime) = pane_runtime("shortcuts-facets");
    assert!(runtime.tree_text().contains("Zoom in"));
    // Category 1 is Global ... pick Browser (index of it + 1).
    let browser = crate::state::ShortcutCategory::ALL
        .iter()
        .position(|c| *c == crate::state::ShortcutCategory::Browser)
        .expect("browser category")
        + 1;
    click(
        &mut runtime,
        &format!("settings.shortcuts.category.{browser}"),
    );
    runtime.frame(0.0);
    let text = runtime.tree_text().to_owned();
    assert!(!text.contains("Zoom in"));
    assert!(text.contains("Show Browser History"));
    click(&mut runtime, "settings.shortcuts.category.0");
    let editor = crate::state::ShortcutScope::ALL
        .iter()
        .position(|s| *s == crate::state::ShortcutScope::Editor)
        .expect("editor scope")
        + 1;
    click(&mut runtime, &format!("settings.shortcuts.scope.{editor}"));
    runtime.frame(0.0);
    let text = runtime.tree_text().to_owned();
    assert!(!text.contains("Zoom in"));
    assert!(text.contains("Go to line"));
}

#[test]
fn a_narrow_pane_folds_the_filters_into_selects() {
    let dir = temp_dir("shortcuts-narrow");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.show_settings_pane(SettingsPane::Shortcuts);
    state.handle_resize(900.0, 3000.0);
    let mut runtime = runtime_for(state, (900.0, 3000.0));
    runtime.frame(0.0);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=settings.select.shortcut-category "));
    assert!(!text.contains("key=settings.shortcuts.category.1 "));
    click(&mut runtime, "settings.select.shortcut-category");
    assert_eq!(
        runtime.state().settings_ui().open_select(),
        Some("shortcut-category")
    );
}
