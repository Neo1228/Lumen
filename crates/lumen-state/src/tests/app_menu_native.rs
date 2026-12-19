//! The native (system) menu bar model: built from the same rows as the in-window bar, with
//! host-owned roles, keymap accelerators, enable state and a round trip for chosen rows.

use lumen_input::{
    Chord, ChordKey, ChordMods, MenuRole, NativeMenu, NativeMenuBar, NativeMenuItem, NativeMenuKind,
};

use super::support::*;
use crate::*;

fn menu<'a>(bar: &'a NativeMenuBar, title: &str) -> &'a NativeMenu {
    bar.menus
        .iter()
        .find(|menu| menu.title == title)
        .unwrap_or_else(|| panic!("no `{title}` menu"))
}

fn flatten(items: &[NativeMenuItem]) -> Vec<&NativeMenuItem> {
    let mut out = Vec::new();
    for item in items {
        out.push(item);
        if let NativeMenuItem::Submenu { items, .. } = item {
            out.extend(flatten(items));
        }
    }
    out
}

fn action_row<'a>(menu: &'a NativeMenu, label: &str) -> &'a NativeMenuItem {
    flatten(&menu.items)
        .into_iter()
        .find(|item| matches!(item, NativeMenuItem::Action { label: l, .. } if l == label))
        .unwrap_or_else(|| panic!("`{}` has no action row `{label}`", menu.title))
}

fn role_row(menu: &NativeMenu, wanted: MenuRole) -> &NativeMenuItem {
    flatten(&menu.items)
        .into_iter()
        .find(|item| matches!(item, NativeMenuItem::Role { role, .. } if *role == wanted))
        .unwrap_or_else(|| panic!("`{}` has no {wanted:?} role", menu.title))
}

fn cmd(key: char, shift: bool) -> Chord {
    Chord {
        key: ChordKey::Char(key),
        mods: ChordMods {
            shift,
            alt: false,
            cmd: true,
        },
    }
}

fn native_state(tag: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    state.recent_workspaces.clear();
    state.recent_files.clear();
    state.set_menu_bar_mode(MenuBarMode::Native);
    (state, dir)
}

#[test]
fn the_native_bar_has_the_application_menu_first_and_the_in_window_menus_after() {
    let (state, _dir) = native_state("nm-shape");
    let bar = state.native_menu();
    let titles: Vec<&str> = bar.menus.iter().map(|m| m.title.as_str()).collect();
    assert_eq!(
        titles,
        ["Lumen", "File", "Edit", "View", "Go", "Window", "Help"]
    );
    assert_eq!(bar.menus[0].kind, NativeMenuKind::Application);
    assert_eq!(menu(&bar, "Window").kind, NativeMenuKind::Window);
    assert_eq!(menu(&bar, "Help").kind, NativeMenuKind::Help);
    let app = &bar.menus[0];
    for role in [
        MenuRole::Hide,
        MenuRole::HideOthers,
        MenuRole::ShowAll,
        MenuRole::Quit,
    ] {
        role_row(app, role);
    }
    assert!(
        !flatten(&app.items).iter().any(
            |item| matches!(item, NativeMenuItem::Role { label, .. } if label.contains("Services"))
        ),
        "no Services submenu"
    );
    let NativeMenuItem::Role { accelerator, .. } = role_row(app, MenuRole::Quit) else {
        panic!("quit is a role");
    };
    assert_eq!(*accelerator, Some(cmd('q', false)));
}

#[test]
fn settings_and_about_live_in_the_application_menu_only() {
    let (state, _dir) = native_state("nm-app-rows");
    let bar = state.native_menu();
    let app = &bar.menus[0];
    action_row(app, "About Lumen");
    action_row(app, "Check for Updates…");
    let NativeMenuItem::Action {
        accelerator, id, ..
    } = action_row(app, "Settings…")
    else {
        panic!("settings is an action");
    };
    assert_eq!(id, "app/keymap:app.settings");
    assert_eq!(
        *accelerator,
        state.keys.map.chords("app.settings").first().copied(),
        "the accelerator is the keymap's own"
    );
    for title in ["File", "Help"] {
        let rows = flatten(&menu(&bar, title).items);
        assert!(
            !rows.iter().any(|item| matches!(
                item,
                NativeMenuItem::Action { label, .. }
                    if label == "About Lumen" || label == "Open Settings" || label == "Check for Updates"
            )),
            "{title} repeats an application-menu row"
        );
    }
}

#[test]
fn edit_rows_are_host_roles_with_the_keymap_chords() {
    let (state, _dir) = native_state("nm-edit");
    let bar = state.native_menu();
    let edit = menu(&bar, "Edit");
    for (role, chord) in [
        (MenuRole::Undo, cmd('z', false)),
        (MenuRole::Redo, cmd('z', true)),
        (MenuRole::Cut, cmd('x', false)),
        (MenuRole::Copy, cmd('c', false)),
        (MenuRole::Paste, cmd('v', false)),
        (MenuRole::SelectAll, cmd('a', false)),
    ] {
        let NativeMenuItem::Role {
            accelerator,
            enabled,
            ..
        } = role_row(edit, role)
        else {
            panic!("{role:?} is a role");
        };
        assert_eq!(*accelerator, Some(chord), "{role:?}");
        assert!(*enabled, "{role:?} acts on whatever has the keyboard");
    }
}

#[test]
fn window_rows_are_roles_and_minimize_has_the_standard_shortcut() {
    let (state, _dir) = native_state("nm-window");
    let bar = state.native_menu();
    let window = menu(&bar, "Window");
    let NativeMenuItem::Role { accelerator, .. } = role_row(window, MenuRole::Minimize) else {
        panic!("minimize is a role");
    };
    assert_eq!(*accelerator, Some(cmd('m', false)));
    role_row(window, MenuRole::Zoom);
    role_row(window, MenuRole::Fullscreen);
    role_row(window, MenuRole::CloseWindow);
}

#[test]
fn keymap_rows_show_the_chord_the_keymap_binds() {
    let (state, _dir) = native_state("nm-keymap");
    let bar = state.native_menu();
    let NativeMenuItem::Action {
        accelerator, id, ..
    } = action_row(menu(&bar, "File"), "New Session")
    else {
        panic!("new session is an action");
    };
    assert_eq!(id, "file/keymap:session.new");
    assert_eq!(
        *accelerator,
        state.keys.map.chords("session.new").first().copied()
    );
    assert!(accelerator.is_some());
}

#[test]
fn a_chord_is_claimed_by_one_row_and_ids_are_unique() {
    let (state, _dir) = native_state("nm-unique");
    let bar = state.native_menu();
    let mut claimed: Vec<Chord> = Vec::new();
    let mut ids: Vec<&str> = Vec::new();
    for menu in &bar.menus {
        for item in flatten(&menu.items) {
            let accelerator = match item {
                NativeMenuItem::Action {
                    accelerator, id, ..
                } => {
                    ids.push(id);
                    *accelerator
                }
                NativeMenuItem::Role { accelerator, .. } => *accelerator,
                _ => None,
            };
            if let Some(chord) = accelerator {
                assert!(!claimed.contains(&chord), "{chord:?} bound twice");
                claimed.push(chord);
            }
        }
    }
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), ids.len(), "duplicate action ids in {ids:?}");
    assert!(
        ids.iter().all(|id| !id.starts_with("role:")),
        "action ids never look like roles"
    );
}

#[test]
fn shortcut_rows_are_disabled_while_a_shortcut_is_being_recorded_or_a_dialog_is_open() {
    let (mut state, _dir) = native_state("nm-suspend");
    let enabled = |state: &State, label: &str| {
        let bar = state.native_menu();
        let NativeMenuItem::Action { enabled, .. } = action_row(menu(&bar, "File"), label) else {
            panic!("action row");
        };
        *enabled
    };
    assert!(enabled(&state, "New Session"));
    state.start_shortcut_recording("session.new", 0);
    assert!(
        !enabled(&state, "New Session"),
        "a disabled row lets the chord reach the recorder"
    );
    let bar = state.native_menu();
    let NativeMenuItem::Role {
        enabled: copy_enabled,
        ..
    } = role_row(menu(&bar, "Edit"), MenuRole::Copy)
    else {
        panic!("copy role");
    };
    assert!(*copy_enabled, "editing rows stay usable");
    state.cancel_shortcut_recording();
    assert!(enabled_after(&state));

    state.open_onboarding();
    assert!(state.modal_open());
    assert!(
        !enabled(&state, "New Session"),
        "a modal dialog owns the keyboard"
    );
}

fn enabled_after(state: &State) -> bool {
    let bar = state.native_menu();
    matches!(
        action_row(menu(&bar, "File"), "New Session"),
        NativeMenuItem::Action { enabled: true, .. }
    )
}

#[test]
fn session_stepping_rows_need_two_sessions() {
    let (mut state, _dir) = native_state("nm-sessions");
    let go = |state: &State| {
        let bar = state.native_menu();
        let NativeMenuItem::Action { enabled, .. } = action_row(menu(&bar, "Go"), "Next Session")
        else {
            panic!("next session row");
        };
        *enabled
    };
    assert_eq!(state.sessions().len(), 1, "a fresh state has one session");
    assert!(!go(&state), "a single session has nowhere to step");
    state.handle_key(lumen_input::KeyInput::NewSession);
    assert!(state.sessions().len() >= 2);
    assert!(go(&state));
}

#[test]
fn open_recent_rows_follow_the_recent_lists() {
    let (mut state, dir) = native_state("nm-recent");
    let workspace = dir.join("recent-workspace");
    std::fs::create_dir_all(&workspace).expect("create the recent workspace");
    let workspace = std::fs::canonicalize(&workspace).expect("canonical recent workspace");
    let path = workspace.to_string_lossy().into_owned();
    let none = |state: &State| {
        let bar = state.native_menu();
        let NativeMenuItem::Submenu { items, .. } = flatten(&menu(&bar, "File").items)
            .into_iter()
            .find(|item| matches!(item, NativeMenuItem::Submenu { label, .. } if label == "Open Recent"))
            .expect("Open Recent submenu")
        else {
            unreachable!()
        };
        items.clone()
    };
    let empty = none(&state);
    assert!(matches!(
        empty.as_slice(),
        [NativeMenuItem::Action { label, enabled: false, .. }] if label == "No recent items"
    ));
    state.recent_workspaces.push(path.clone());
    let filled = none(&state);
    let id = format!("file/workspace:{path}");
    assert!(
        filled.iter().any(
            |item| matches!(item, NativeMenuItem::Action { id: i, enabled: true, .. } if *i == id)
        ),
        "{filled:?}"
    );
    state.native_menu_activate(&id);
    assert_eq!(
        state.cwd(),
        workspace.as_path(),
        "the row opens the workspace"
    );
}

#[test]
fn a_chosen_row_runs_the_same_action_as_the_in_window_bar() {
    let (mut state, _dir) = native_state("nm-activate");
    let before = state.ui_zoom();
    state.native_menu_activate("view/keymap:zoom.in");
    assert!(state.ui_zoom() > before, "zoom in ran");
    state.native_menu_activate("view/keymap:zoom.reset");
    assert!((state.ui_zoom() - 1.0).abs() < 1e-6);
    let dark = state.theme_is_dark();
    state.native_menu_activate("view/palette:theme");
    assert_ne!(state.theme_is_dark(), dark, "a palette row ran");
    state.native_menu_activate("help/shortcuts");
    assert_eq!(state.settings_ui().pane(), SettingsPane::Shortcuts);
    state.native_menu_activate("app/about");
    assert!(state.about_dialog_open());
    // Unknown or malformed ids do nothing.
    state.native_menu_activate("nonsense");
    state.native_menu_activate("file/keymap:does.not.exist");
}

#[test]
fn only_the_native_mode_builds_the_full_bar_and_visibility_follows_the_mode() {
    let (mut state, _dir) = fresh_state("nm-modes");
    state.set_menu_bar_mode(MenuBarMode::InWindow);
    assert_eq!(state.native_menu().menus.len(), 1, "application menu only");
    assert!(state.menu_bar_visible());
    state.set_native_menu_active(true);
    assert!(state.menu_bar_visible(), "in-window stays when chosen");

    state.set_menu_bar_mode(MenuBarMode::Native);
    assert_eq!(state.native_menu().menus.len(), 7);
    assert!(
        !state.menu_bar_visible(),
        "the system bar replaces the window bar"
    );
    state.set_native_menu_active(false);
    assert!(
        state.menu_bar_visible(),
        "no system bar: the window bar is the fallback"
    );

    state.set_menu_bar_mode(MenuBarMode::Hidden);
    assert!(!state.menu_bar_visible());
    state.set_native_menu_active(true);
    assert!(!state.menu_bar_visible());
}

#[test]
fn the_menu_bar_mode_and_translucency_persist_and_an_old_hidden_flag_is_kept() {
    let dir = fresh_dir("nm-persist");
    let data = dir.join("data");
    let mut state = State::new_with_data_dir(data.clone());
    assert!(
        !state.window_translucency(),
        "translucency is off by default"
    );
    state.set_menu_bar_mode(MenuBarMode::InWindow);
    state.set_window_translucency(true);
    drop(state);
    let reloaded = State::new_with_data_dir(data.clone());
    assert_eq!(reloaded.menu_bar_mode(), MenuBarMode::InWindow);
    assert!(reloaded.window_translucency());
    drop(reloaded);

    let legacy = dir.join("legacy");
    std::fs::create_dir_all(&legacy).expect("create the legacy data dir");
    std::fs::write(legacy.join("preferences.json"), r#"{"menu_bar": false}"#)
        .expect("write the old preferences file");
    let old = State::new_with_data_dir(legacy);
    assert_eq!(old.menu_bar_mode(), MenuBarMode::Hidden);
    assert!(!old.menu_bar_visible());
}

#[test]
fn the_glass_flag_comes_from_the_window_host_only() {
    let (mut state, _dir) = fresh_state("nm-glass");
    assert!(!state.window_glass_active());
    state.set_window_translucency(true);
    assert!(
        !state.window_glass_active(),
        "the preference is a request; the host reports what it could do"
    );
    state.set_window_glass_active(true);
    assert!(state.window_glass_active());
    state.set_window_glass_active(false);
    assert!(!state.window_glass_active());
}

#[test]
fn the_translucency_row_explains_what_the_window_host_reports() {
    use lumen_input::{GlassPhase, GlassStatus};

    let (mut state, _dir) = fresh_state("nm-glass-status");
    assert_eq!(state.window_glass_status(), None);
    assert!(
        state.window_translucency_supported(),
        "nothing is ruled out before the probe"
    );
    assert_eq!(
        state.window_translucency_description_id(),
        "settings.window_translucency_description"
    );

    let cases = [
        (
            GlassPhase::Available,
            "mac-vibrancy",
            "settings.window_translucency_description",
            true,
        ),
        (
            GlassPhase::Active,
            "mac-vibrancy",
            "settings.window_translucency_description",
            true,
        ),
        (
            GlassPhase::Available,
            "windows-mica",
            "settings.window_translucency_via_windows_mica",
            true,
        ),
        (
            GlassPhase::Active,
            "kde-x11",
            "settings.window_translucency_via_kde_x11",
            true,
        ),
        (
            GlassPhase::NeedsRestart,
            "kde-wayland",
            "settings.window_translucency_restart",
            true,
        ),
        (
            GlassPhase::Unavailable,
            "windows-too-old",
            "settings.window_translucency_blocked_windows_too_old",
            false,
        ),
        (
            GlassPhase::Unavailable,
            "wayland-ext-only",
            "settings.window_translucency_blocked_wayland_ext_only",
            false,
        ),
        (
            GlassPhase::Unavailable,
            "unsupported-os",
            "settings.window_translucency_unavailable",
            false,
        ),
    ];
    for (phase, code, id, supported) in cases {
        state.set_window_glass_status(GlassStatus::new(phase, code));
        assert_eq!(
            state.window_translucency_description_id(),
            id,
            "{phase:?} {code}"
        );
        assert_eq!(
            state.window_translucency_supported(),
            supported,
            "{phase:?} {code}"
        );
        assert!(i18n::lookup(id).is_some(), "{id} is not in the catalogue");
    }
}

#[test]
fn the_launch_preference_is_read_without_a_state() {
    let (mut state, dir) = fresh_state("nm-glass-launch");
    let data = dir.join("data");
    assert!(!State::translucency_preference_in(&data), "no file: off");
    state.set_window_translucency(true);
    assert!(State::translucency_preference_in(&data));
    state.set_window_translucency(false);
    assert!(!State::translucency_preference_in(&data));
    std::fs::write(data.join("preferences.json"), "{ not json").expect("damage the file");
    assert!(
        !State::translucency_preference_in(&data),
        "damaged file: off"
    );
}
