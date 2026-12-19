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
    // A taken chord is refused and the row says why.
    runtime.state_mut().handle_chord(chord('k', false));
    runtime.frame(0.0);
    assert!(
        runtime
            .tree_text()
            .contains("already used by Command palette")
    );
    // A free chord is saved.
    runtime.state_mut().handle_chord(chord('b', true));
    runtime.frame(0.0);
    assert!(runtime.state().shortcuts_modified());
    assert!(!runtime.tree_text().contains("Press keys"));
    click(&mut runtime, "settings.shortcut.sidebar.toggle.reset");
    assert!(!runtime.state().shortcuts_modified());
    // Add a second chord, then cancel.
    click(&mut runtime, "settings.shortcut.sidebar.toggle.add");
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
