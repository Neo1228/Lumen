//! Pointer-level probes: click a keyed control in the rendered tree and check the state it routes
//! to. One test per control family, so a renamed key or a dropped handler fails here.

use super::*;

fn fresh(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let state = State::new_with_data_dir(dir.to_path_buf());
    (dir, state)
}

#[test]
fn history_buttons_walk_between_visited_sessions() {
    let (_dir, mut state) = fresh("history");
    state.new_session();
    // Visit the older session: the newest one goes on the back stack.
    state.select_session(1);
    let newest = 0;
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert!(is_pressable(&runtime, "nav.history.back"));
    assert!(
        !is_pressable(&runtime, "nav.history.forward"),
        "nothing to go forward to yet"
    );
    assert_eq!(runtime.state().active_index(), 1);
    click(&mut runtime, "nav.history.back");
    let before = runtime.state().active_index();
    assert_eq!(before, newest, "back returns to the session that was left");
    assert!(is_pressable(&runtime, "nav.history.forward"));
    click(&mut runtime, "nav.history.forward");
    assert_eq!(runtime.state().active_index(), 1);
}

#[test]
fn settings_controls_write_their_setting() {
    let (_dir, mut state) = fresh("settings-ctl");
    state.apply_scene("settings");
    state.handle_resize(1512.0, 2600.0);
    let mut runtime = runtime_for(state, (1512.0, 2600.0));
    click(&mut runtime, "settings.nav.appearance");
    click(&mut runtime, "settings.theme.light");
    assert!(!runtime.state().settings().theme_dark);
    click(&mut runtime, "settings.theme.dark");
    assert!(runtime.state().settings().theme_dark);
    click(&mut runtime, "settings.nav.agent");
    click(&mut runtime, "settings.approval.deny");
    assert_eq!(
        runtime.state().settings().approval_mode,
        crate::state::ApprovalMode::Deny
    );
    click(&mut runtime, "settings.approval.ask");
    assert_eq!(
        runtime.state().settings().approval_mode,
        crate::state::ApprovalMode::Ask
    );
    click(&mut runtime, "settings.nav.editor");
    click(&mut runtime, "settings.vim.on");
    assert!(runtime.state().settings().vim_mode);
    click(&mut runtime, "settings.vim.off");
    assert!(!runtime.state().settings().vim_mode);
    click(&mut runtime, "settings.nav.general");
    click(&mut runtime, "settings.awake.always");
    assert_eq!(
        runtime.state().settings().keepawake_mode,
        lumen_integrations::keepawake::KeepAwakeMode::Always
    );
}

#[test]
fn picker_rows_choose_mode_effort_and_model() {
    use crate::state::PickerKind;
    let (_dir, state) = fresh("pickers-ctl");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    for (opener, prefix, kind) in [
        ("ctrl.mode", "mode.", PickerKind::Modes),
        ("ctrl.effort", "effort.", PickerKind::Models),
        ("ctrl.model", "pick.", PickerKind::Models),
    ] {
        click(&mut runtime, opener);
        assert_eq!(
            runtime.state().picker().kind,
            kind,
            "{opener} opens its picker"
        );
        let row = first_key(&runtime, prefix).unwrap_or_else(|| panic!("no {prefix} row"));
        click(&mut runtime, &row);
        if prefix == "effort." {
            // The slider lives in the model popover: moving it keeps the popover open.
            assert_eq!(
                runtime.state().picker().kind,
                PickerKind::Models,
                "choosing {row} keeps the popover open"
            );
            click(&mut runtime, "picker.scrim");
        }
        assert_eq!(
            runtime.state().picker().kind,
            PickerKind::None,
            "choosing {row} closes the picker"
        );
    }
}
