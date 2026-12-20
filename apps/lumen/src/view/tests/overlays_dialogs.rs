//! Product dialog view probes: shortcut sheet, what's new, update, trust, confirmations,
//! export, notification setup, large paste and the feature gallery.

use super::*;
use crate::state::ConfirmFocus;
use lumen_framework::KeyInput;

const WIDE: (f32, f32) = (1512.0, 948.0);

fn has_key(runtime: &Runtime<State>, key: &str) -> bool {
    runtime
        .tree_text()
        .split_whitespace()
        .any(|token| token == format!("key={key}"))
}

#[test]
fn confirm_delete_and_rename_flow_in_the_view() {
    let dir = temp_dir("overlay-confirm-view");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("confirm-delete");
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Delete session?"), "{tree}");
    assert!(has_key(&runtime, "confirm.cancel"));
    assert!(has_key(&runtime, "confirm.accept"));
    // Cancel is focused by default; Enter cancels.
    assert_eq!(
        runtime.state().confirm_state().map(|c| c.focus),
        Some(ConfirmFocus::Cancel)
    );
    runtime.state_mut().handle_key(KeyInput::Enter);
    assert!(runtime.state().confirm_state().is_none());

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("confirm-rename");
    let mut runtime = runtime_for(state, WIDE);
    assert!(has_key(&runtime, "confirm.field"));
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Stream reconnect fix"), "{tree}");
    for ch in " v2".chars() {
        runtime
            .state_mut()
            .handle_key(KeyInput::Text(ch.to_string()));
    }
    click(&mut runtime, "confirm.accept");
    assert_eq!(
        runtime.state().active_session().map(|s| s.title.as_str()),
        Some("Stream reconnect fix v2")
    );
}

#[test]
fn whats_new_update_and_trust_dialogs_render_and_act() {
    let dir = temp_dir("overlay-info-view");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("whats-new");
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("What’s new in Lumen"), "{tree}");
    assert!(has_key(&runtime, "whatsnew.tour"));
    assert!(has_key(&runtime, "whatsnew.close"));
    click(&mut runtime, "whatsnew.close");
    assert!(!runtime.state().whats_new_open());

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("update-dialog");
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Update available: 0.2.0"), "{tree}");
    assert!(has_key(&runtime, "update.notes"));
    assert!(has_key(&runtime, "update.check"));
    assert!(has_key(&runtime, "update.close"));
    click(&mut runtime, "update.close");
    assert!(!runtime.state().update_dialog_open());

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("trust-dialog");
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Trust this workspace?"), "{tree}");
    assert!(tree.contains(".lumen/hooks.json"), "{tree}");
    assert!(tree.contains(".mcp.json"), "{tree}");
    assert!(has_key(&runtime, "trust.cancel"));
    assert!(has_key(&runtime, "trust.accept"));
    click(&mut runtime, "trust.cancel");
    assert!(!runtime.state().trust_dialog_open());
}
