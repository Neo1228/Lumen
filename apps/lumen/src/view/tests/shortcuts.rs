//! The Shortcuts pane: click a chord to record, a refused chord shows its reason, reset restores.

use super::*;
use crate::state::SettingsPane;
use lumen_framework::{Chord, ChordKey, ChordMods};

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
