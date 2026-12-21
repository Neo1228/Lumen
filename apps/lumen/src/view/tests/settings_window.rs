//! Settings as a full window: app chrome hidden, back and Esc restore the previous tab, links
//! between panes, group order and the new General rows.

use super::*;
use crate::state::TabOrder;

fn fresh(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let state = State::new_with_data_dir(dir.to_path_buf());
    (dir, state)
}

#[test]
fn back_and_escape_return_to_the_tab_settings_was_opened_from() {
    for use_escape in [false, true] {
        let (_dir, mut state) = fresh(&format!("win-back-{use_escape}"));
        state.handle_resize(1512.0, 948.0);
        state.open_inbox();
        let from = state.tabs().active.clone();
        state.show_settings();
        let mut runtime = runtime_for(state, (1512.0, 948.0));
        if use_escape {
            runtime
                .state_mut()
                .handle_key(lumen_framework::KeyInput::Escape);
            runtime.frame(0.0);
        } else {
            click(&mut runtime, "settings.back");
        }
        assert!(!runtime.state().settings_fullscreen());
        assert_eq!(runtime.state().tabs().active, from);
    }
}

#[test]
fn general_rows_change_the_real_preferences() {
    let (_dir, mut state) = fresh("win-prefs");
    state.show_settings();
    state.handle_resize(1512.0, 2000.0);
    let mut runtime = runtime_for(state, (1512.0, 2000.0));
    click(&mut runtime, "settings.select.tab_order");
    click(&mut runtime, "settings.tab_order.position");
    assert_eq!(
        runtime.state().settings_ui().prefs().tab_order,
        TabOrder::Position
    );
    click(&mut runtime, "settings.auto_save");
    assert!(runtime.state().settings_ui().prefs().auto_save);
    click(&mut runtime, "settings.confirm.close_running");
    assert!(!runtime.state().settings_ui().prefs().confirm_close_running);
    click(&mut runtime, "settings.confirm.delete_workspace");
    assert!(!runtime.state().confirm_delete_workspace());
    click(&mut runtime, "settings.confirm.delete_automation");
    assert!(
        !runtime
            .state()
            .settings_ui()
            .prefs()
            .confirm_delete_automation
    );
}

#[test]
fn transient_status_pill_clears_after_its_ttl() {
    let (_dir, mut state) = fresh("win-status-ttl");
    state.handle_resize(1512.0, 948.0);
    state.show_settings();
    state.set_theme(false);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert!(
        runtime.tree_text().contains("key=settings.status"),
        "theme confirmation should show as a settings status pill"
    );
    runtime
        .state_mut()
        .backdate_status_for_test(std::time::Duration::from_secs(3));
    runtime.state_mut().tick();
    runtime.frame(0.0);
    assert!(
        !runtime.tree_text().contains("key=settings.status"),
        "status pill should dismiss after three seconds"
    );
}
