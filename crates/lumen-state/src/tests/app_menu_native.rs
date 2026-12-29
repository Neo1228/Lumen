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
    state.ws.recent_workspaces.clear();
    state.ws.recent_files.clear();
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
