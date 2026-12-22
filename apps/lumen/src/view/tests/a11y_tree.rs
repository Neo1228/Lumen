//! Tree walk over rendered scenes: every pressable or focusable node a screen reader meets has a
//! name, and every control of the shared kit keeps a 24px pointer target.

use super::*;
use lumen_framework::HitTarget;

const SCENES: [&str; 6] = [
    "workspace",
    "approval",
    "settings",
    "tasks",
    "history",
    "skills",
];

fn scene(name: &str) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.apply_scene(name);
    let runtime = runtime_for(state, (1512.0, 948.0));
    (dir, runtime)
}

fn named(hit: &HitTarget) -> bool {
    hit.label
        .as_deref()
        .is_some_and(|label| !label.trim().is_empty())
}

/// Buttons and menu entries are announced by their label alone.
fn needs_name(hit: &HitTarget) -> bool {
    matches!(
        hit.role.as_deref(),
        Some("button" | "menuitem" | "menuitemcheckbox" | "checkbox" | "switch" | "tab" | "radio")
    )
}

#[test]
fn every_announced_control_in_the_tree_has_a_name() {
    let mut failures = Vec::new();
    for name in SCENES {
        let (_dir, runtime) = scene(name);
        let hits = &runtime.scene().hits;
        assert!(hits.iter().any(needs_name), "{name}: no controls rendered");
        for hit in hits {
            if needs_name(hit) && !named(hit) {
                failures.push(format!("{name}: {:?} {:?}", hit.role, hit.key));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "unnamed controls:\n{}",
        failures.join("\n")
    );
}

#[test]
fn every_focusable_node_has_a_role() {
    let mut failures = Vec::new();
    for name in SCENES {
        let (_dir, runtime) = scene(name);
        for hit in &runtime.scene().hits {
            if hit.focusable && hit.role.is_none() {
                failures.push(format!("{name}: {:?}", hit.key));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "focusable without role:\n{}",
        failures.join("\n")
    );
}

#[test]
fn a_small_glyph_chip_keeps_a_24px_target() {
    use crate::view::widgets::controls::{IconButtonSpec, icon_button};
    let dir = temp_dir("a11y-target");
    let state = State::new_with_data_dir(dir.join("data"));
    let el = icon_button(
        &state,
        IconButtonSpec::new("k", "Close", "<svg/>").chip(14.0),
        |_: &mut State| {},
    );
    assert_eq!(el.style.width, Size::Fixed(24.0));
    assert_eq!(el.style.height, Size::Fixed(24.0));
}
