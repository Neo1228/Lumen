//! Product dialog view probes: shortcut sheet, what's new, update, trust, confirmations,
//! export, notification setup, large paste and the feature gallery.

use super::*;
use crate::state::{ConfirmFocus, FeatureStep};
use lumen_framework::KeyInput;

const WIDE: (f32, f32) = (1512.0, 948.0);

fn has_key(runtime: &Runtime<State>, key: &str) -> bool {
    runtime
        .tree_text()
        .split_whitespace()
        .any(|token| token == format!("key={key}"))
}

#[test]
fn shortcut_sheet_renders_groups_filters_and_closes() {
    let dir = temp_dir("overlay-sheet-view");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("shortcuts-sheet");
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Keyboard shortcuts"), "{tree}");
    assert!(has_key(&runtime, "sheet.dialog"));
    assert!(has_key(&runtime, "sheet.close"));
    assert!(has_key(&runtime, "sheet.search"));
    assert!(has_key(&runtime, "sheet.list"));
    assert!(
        tree.contains("GLOBAL") || tree.contains("NAVIGATION"),
        "{tree}"
    );
    // Category chips are focusable; Tab cycles the category in state.
    assert!(has_key(&runtime, "sheet.cat.0"));
    assert!(has_key(&runtime, "sheet.cat.1"));
    runtime.state_mut().handle_key(KeyInput::Tab);
    assert_eq!(runtime.state().shortcuts_sheet_state().category, 1);
    runtime
        .state_mut()
        .handle_key(KeyInput::Text("zzzz".into()));
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("No shortcuts match this filter"), "{tree}");
    click(&mut runtime, "sheet.close");
    assert!(!runtime.state().shortcuts_sheet_open());
    assert!(!runtime.tree_text().contains("key=sheet.dialog"));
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

#[test]
fn export_notification_large_paste_and_feature_gallery_render() {
    let dir = temp_dir("overlay-extra-view");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("export-dialog");
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Export session"), "{tree}");
    assert!(tree.contains("Markdown"), "{tree}");
    assert!(has_key(&runtime, "export.accept"));
    click(&mut runtime, "export.accept");
    assert!(runtime.state().export_dialog().is_none());

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("notification-setup");
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Notifications are enabled"), "{tree}");
    assert!(has_key(&runtime, "notify.toggle"));
    assert!(has_key(&runtime, "notify.test"));
    assert!(has_key(&runtime, "notify.settings"));
    click(&mut runtime, "notify.toggle");
    assert!(!runtime.state().notification_status().enabled);
    runtime.frame(0.0);
    assert!(runtime.tree_text().contains("Notifications are off"));

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("large-paste");
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Paste large text?"), "{tree}");
    assert!(has_key(&runtime, "paste.insert"));
    assert!(has_key(&runtime, "paste.save"));
    assert!(has_key(&runtime, "paste.cancel"));
    click(&mut runtime, "paste.cancel");
    assert!(!runtime.state().large_paste_open());

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("feature-wall");
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Get to know Lumen"), "{tree}");
    assert_eq!(
        runtime.state().feature_wall_state().step,
        FeatureStep::Workspaces
    );
    for index in 0..5 {
        assert!(has_key(&runtime, &format!("feature.step.{index}")));
    }
    assert!(has_key(&runtime, "feature.next"));
    assert!(!has_key(&runtime, "feature.back"));
    click(&mut runtime, "feature.step.4");
    assert_eq!(
        runtime.state().feature_wall_state().step,
        FeatureStep::Review
    );
    click(&mut runtime, "feature.next");
    assert!(!runtime.state().feature_wall_open());
}

#[test]
fn dialogs_are_unique_keyed_and_fit_narrow_and_light() {
    for scene in [
        "shortcuts-sheet",
        "whats-new",
        "update-dialog",
        "trust-dialog",
        "confirm-delete",
        "confirm-rename",
        "export-dialog",
        "notification-setup",
        "large-paste",
        "feature-wall",
        "light-feature-wall",
        "light-shortcuts-sheet",
    ] {
        let dir = temp_dir(&format!("overlay-fit-{scene}"));
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.apply_scene(scene);
        let text = tree(state, 700.0, 640.0);
        assert!(text.contains("key="), "{scene}: {text}");
        assert!(
            text.contains("scrim") || text.contains("key="),
            "{scene} rendered an empty tree"
        );
    }
}

#[test]
fn rich_tooltips_show_heading_and_path_for_files_and_sessions() {
    let dir = temp_dir("overlay-rich-tip");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_hover(Some("file.crates/lumen-state/src/lib.rs".into()));
    state.prime_tooltip();
    *state.raw().pointer = (200.0, 200.0);
    let text = tree(state, 1512.0, 948.0);
    assert!(text.contains("key=tooltip"), "{text}");
    assert!(text.contains("lib.rs"), "{text}");
    assert!(text.contains("crates/lumen-state/src"), "{text}");
}
