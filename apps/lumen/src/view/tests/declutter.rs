//! Rows show one main control and a "⋯" button: everything that moved off a row stays reachable
//! by keyboard, by assistive technology and through the context menu.

use super::*;
use lumen_framework::KeyInput;

/// Scene, key prefix of the ⋯ button, and menu rows that used to be buttons on the row.
const ROWS: &[(&str, &str, &[&str])] = &[
    ("history", "history.more.", &["Open", "Fork", "Export"]),
    ("skills", "skills.more.", &["Open"]),
    ("automations", "automations.more.", &["Edit", "Delete"]),
    ("settings-mcp", "settings.mcp.more.", &["Edit", "Remove"]),
    ("dashboard", "dashboard.more.", &["Open"]),
];

fn loaded(name: &str) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(&format!("declutter-{name}"));
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&dir);
    assert!(state.apply_scene(name), "scene {name}");
    (dir, runtime_for(state, (1512.0, 948.0)))
}

#[test]
fn every_row_menu_opens_from_the_keyboard_and_gives_focus_back() {
    let spec = crate::app_spec();
    for &(name, prefix, wanted) in ROWS {
        let (_dir, mut runtime) = loaded(name);
        let key = first_key(&runtime, prefix).unwrap_or_else(|| panic!("{name}: no {prefix}"));
        let (_, _, w, h) = tree_rect(runtime.tree_text(), &format!("key={key} "));
        assert!(w >= 24.0 && h >= 24.0, "{name}: ⋯ is {w}x{h}");
        assert!(
            runtime.tree_text().contains("More actions for "),
            "{name}: the button names its row"
        );
        assert!(
            runtime.focus_key_by_key(&key),
            "{name}: {key} takes no focus"
        );
        runtime.frame(0.0);
        assert!(
            lumen_framework::keyboard_context_menu(&spec, &mut runtime),
            "{name}: Shift+F10 did nothing"
        );
        let menu = runtime
            .state()
            .input()
            .context_menu
            .and_then(|menu| menu.key.clone())
            .unwrap_or_else(|| panic!("{name}: no menu"));
        let rows = runtime.state().context_menu_entries(&menu);
        for label in wanted {
            assert!(
                rows.iter().any(|row| row.label.starts_with(label)),
                "{name}: {label} missing from {:?}",
                menu_labels(&rows)
            );
        }
        runtime.state_mut().handle_key(KeyInput::Escape);
        runtime.mark_dirty();
        runtime.frame(0.0);
        assert!(runtime.state().input().context_menu.is_none(), "{name}");
        assert_eq!(runtime.focused_key(), Some(key.as_str()), "{name}");
    }
}

#[test]
fn arrows_walk_the_history_rows_and_the_row_is_the_open_button() {
    let (_dir, mut runtime) = loaded("history");
    runtime.state_mut().handle_key(KeyInput::Down);
    let first = runtime.state_mut().take_focus_key().expect("focus request");
    assert!(first.starts_with("history.open."), "{first}");
    assert!(runtime.focus_key_by_key(&first), "the row takes focus");
    let (_, _, w, h) = tree_rect(runtime.tree_text(), &format!("key={first} "));
    assert!(w > 400.0 && h >= 48.0, "the whole row opens: {w}x{h}");
}
