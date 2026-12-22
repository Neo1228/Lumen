//! The system (native) menu bar model, built from the same rows as the in-window bar.
//!
//! [`State::app_menu_items`] stays the single table of menu rows; this module only maps each row
//! to a `NativeMenuItem` (clipboard and window rows become host-owned roles, the others carry an
//! action id), reads accelerators from the keymap table and reports enable state. A chosen row
//! comes back through [`State::native_menu_activate`] and runs the same dispatch as a click in
//! the in-window bar.

use lumen_input::{
    Chord, ChordKey, ChordMods, KeyInput, MenuRole, NativeMenu, NativeMenuBar, NativeMenuItem,
    NativeMenuKind, WindowCommand,
};

use crate::State;
use crate::app_menu::{AppMenuAction, AppMenuId, AppMenuItem};
use crate::settings::MenuBarMode;

/// Product name shown in the application menu.
const APP_NAME: &str = "Lumen";

/// Id prefix of the application menu rows.
const APP_PREFIX: &str = "app";

impl State {
    /// Whether the window host installed the system menu bar (reported once at start).
    #[must_use]
    pub fn native_menu_active(&self) -> bool {
        self.menu.app_menu.native_active
    }

    /// The window host reports whether the system menu bar is in use; when it is, the in-window
    /// bar is not drawn (unless the setting asks for it).
    pub fn set_native_menu_active(&mut self, active: bool) {
        self.menu.app_menu.native_active = active;
    }

    /// The model for the system menu bar: every menu while the setting is `Native`, otherwise only
    /// the application menu the platform requires (About, Hide, Quit).
    #[must_use]
    pub fn native_menu(&self) -> NativeMenuBar {
        let suspended = self.native_shortcuts_suspended();
        let mut seen: Vec<Chord> = Vec::new();
        let mut menus = vec![self.native_application_menu(suspended, &mut seen)];
        if self.menu_bar_mode() == MenuBarMode::Native {
            for id in AppMenuId::ALL {
                menus.push(self.native_menu_for(id, suspended, &mut seen));
            }
        }
        NativeMenuBar { menus }
    }

    /// A row of the native menu was chosen: run it like a click in the in-window bar.
    pub fn native_menu_activate(&mut self, id: &str) {
        let Some((_, token)) = id.split_once('/') else {
            return;
        };
        let Some(action) = self.native_action_for_token(token) else {
            return;
        };
        self.close_app_menu();
        self.run_app_menu_action(action);
    }

    /// Whether a row can do anything right now (shared by the in-window and the native bar).
    pub(crate) fn menu_row_enabled(&self, action: Option<&AppMenuAction>) -> bool {
        match action {
            // Stepping needs somewhere to go.
            Some(AppMenuAction::Keymap("workspace.next" | "workspace.previous")) => {
                self.sessions.len() >= 2
            }
            _ => true,
        }
    }

    /// Shortcut rows must not fire while a dialog owns the keyboard or a shortcut is being
    /// recorded: a disabled row lets the key reach the window as before.
    fn native_shortcuts_suspended(&self) -> bool {
        self.modal_open() || self.keys_recording()
    }

    fn native_application_menu(&self, suspended: bool, seen: &mut Vec<Chord>) -> NativeMenu {
        let mut items = Vec::new();
        items.push(NativeMenuItem::Action {
            id: format!("{APP_PREFIX}/{}", action_token(&AppMenuAction::About)),
            label: crate::i18n::tr_args(
                "korean.menu.about",
                &[("app", crate::i18n::Arg::Str(APP_NAME))],
            ),
            accelerator: None,
            enabled: true,
        });
        items.push(NativeMenuItem::Action {
            id: format!(
                "{APP_PREFIX}/{}",
                action_token(&AppMenuAction::CheckUpdates)
            ),
            label: crate::i18n::tr("korean.menu.check_for_updates"),
            accelerator: None,
            enabled: !suspended,
        });
        items.push(NativeMenuItem::Separator);
        let settings = AppMenuAction::Keymap("app.settings");
        let chord = self.keymap_chord_for(&settings);
        items.push(NativeMenuItem::Action {
            id: format!("{APP_PREFIX}/{}", action_token(&settings)),
            label: crate::i18n::tr("korean.menu.settings"),
            accelerator: claim(seen, chord),
            enabled: !suspended,
        });
        items.push(NativeMenuItem::Separator);
        items.push(NativeMenuItem::Role {
            role: MenuRole::Hide,
            label: crate::i18n::tr_args(
                "korean.menu.hide",
                &[("app", crate::i18n::Arg::Str(APP_NAME))],
            ),
            accelerator: None,
            enabled: true,
        });
        items.push(NativeMenuItem::Role {
            role: MenuRole::HideOthers,
            label: crate::i18n::tr("korean.menu.hide_others"),
            accelerator: None,
            enabled: true,
        });
        items.push(NativeMenuItem::Role {
            role: MenuRole::ShowAll,
            label: crate::i18n::tr("korean.menu.show_all"),
            accelerator: None,
            enabled: true,
        });
        items.push(NativeMenuItem::Separator);
        items.push(NativeMenuItem::Role {
            role: MenuRole::Quit,
            label: crate::i18n::tr_args(
                "korean.menu.quit",
                &[("app", crate::i18n::Arg::Str(APP_NAME))],
            ),
            accelerator: claim(
                seen,
                self.keys
                    .map
                    .chords("app.quit")
                    .first()
                    .copied()
                    .or(Some(command_chord('q', false))),
            ),
            enabled: true,
        });
        NativeMenu {
            title: APP_NAME.to_owned(),
            kind: NativeMenuKind::Application,
            items,
        }
    }

    fn native_menu_for(&self, id: AppMenuId, suspended: bool, seen: &mut Vec<Chord>) -> NativeMenu {
        let mut items = Vec::new();
        for item in self.app_menu_items(id) {
            // Settings and About live in the application menu on this platform.
            if matches!(
                item.action,
                Some(
                    AppMenuAction::Keymap("app.settings")
                        | AppMenuAction::About
                        | AppMenuAction::CheckUpdates
                )
            ) {
                continue;
            }
            if item.separator_before && !items.is_empty() {
                items.push(NativeMenuItem::Separator);
            }
            items.push(self.native_item(id.slug(), &item, suspended, seen));
        }
        NativeMenu {
            title: id.title().to_owned(),
            kind: match id {
                AppMenuId::Window => NativeMenuKind::Window,
                AppMenuId::Help => NativeMenuKind::Help,
                _ => NativeMenuKind::Plain,
            },
            items: trim_separators(items),
        }
    }

    fn native_item(
        &self,
        prefix: &str,
        item: &AppMenuItem,
        suspended: bool,
        seen: &mut Vec<Chord>,
    ) -> NativeMenuItem {
        if !item.children.is_empty() {
            let mut children = Vec::new();
            for child in &item.children {
                if child.separator_before && !children.is_empty() {
                    children.push(NativeMenuItem::Separator);
                }
                children.push(self.native_item(prefix, child, suspended, seen));
            }
            return NativeMenuItem::Submenu {
                label: item.label.clone(),
                enabled: item.enabled,
                items: trim_separators(children),
            };
        }
        let Some(action) = item.action.as_ref() else {
            // A row without an action (such as "No recent items"): shown, never enabled.
            return NativeMenuItem::Action {
                id: format!("{prefix}/inert:{}", item.label),
                label: crate::i18n::tr_source(&item.label),
                accelerator: None,
                enabled: false,
            };
        };
        if let Some(role) = role_for(action) {
            let accelerator = match role_chord_id(role) {
                Some(action_id) => self.keys.map.chords(action_id).first().copied(),
                None if role == MenuRole::Minimize => Some(command_chord('m', false)),
                None => None,
            };
            return NativeMenuItem::Role {
                role,
                label: item.label.clone(),
                accelerator: claim(seen, accelerator),
                // Clipboard rows act on whatever has the keyboard; window rows are always valid.
                enabled: item.enabled,
            };
        }
        let accelerator = self.keymap_chord_for(action);
        NativeMenuItem::Action {
            id: format!("{prefix}/{}", action_token(action)),
            label: item.label.clone(),
            accelerator: claim(seen, accelerator),
            enabled: item.enabled && !suspended,
        }
    }

    /// First chord the keymap binds to the action a row runs (only keymap rows have one).
    fn keymap_chord_for(&self, action: &AppMenuAction) -> Option<Chord> {
        match action {
            AppMenuAction::Keymap(id) => self.keys.map.chords(id).first().copied(),
            _ => None,
        }
    }

    /// The action a native row id stands for, found among the current rows.
    fn native_action_for_token(&self, token: &str) -> Option<AppMenuAction> {
        let fixed = [
            AppMenuAction::About,
            AppMenuAction::CheckUpdates,
            AppMenuAction::Shortcuts,
            AppMenuAction::ClearRecents,
            AppMenuAction::ReportCrash,
            AppMenuAction::FeatureTour,
            AppMenuAction::SetupGuide,
            AppMenuAction::Keymap("app.settings"),
        ];
        if let Some(action) = fixed.into_iter().find(|a| action_token(a) == token) {
            return Some(action);
        }
        AppMenuId::ALL
            .into_iter()
            .find_map(|id| find_action(&self.app_menu_items(id), token))
    }
}

fn find_action(items: &[AppMenuItem], token: &str) -> Option<AppMenuAction> {
    items.iter().find_map(|item| {
        if let Some(action) = &item.action
            && action_token(action) == token
        {
            return Some(action.clone());
        }
        find_action(&item.children, token)
    })
}

/// Stable text for an action inside a native row id (the part after `menu/`).
fn action_token(action: &AppMenuAction) -> String {
    match action {
        AppMenuAction::Keymap(id) => format!("keymap:{id}"),
        AppMenuAction::Key(key) => format!("key:{key:?}"),
        AppMenuAction::Palette(id) => format!("palette:{id}"),
        AppMenuAction::OpenWorkspace(path) => format!("workspace:{path}"),
        AppMenuAction::OpenFile(path) => format!("file:{path}"),
        AppMenuAction::FocusWindow(id) => format!("window:{id}"),
        AppMenuAction::ClearRecents => "recents.clear".to_owned(),
        AppMenuAction::Window(command) => format!("window.command:{command:?}"),
        AppMenuAction::Shortcuts => "shortcuts".to_owned(),
        AppMenuAction::Appearance(toggle) => format!("appearance:{toggle:?}"),
        AppMenuAction::About => "about".to_owned(),
        AppMenuAction::CheckUpdates => "updates".to_owned(),
        AppMenuAction::ReportCrash => "crash.report".to_owned(),
        AppMenuAction::FeatureTour => "tour.feature".to_owned(),
        AppMenuAction::SetupGuide => "setup.guide".to_owned(),
    }
}

/// Host-owned role for rows that behave exactly like their key (editing) or the window.
fn role_for(action: &AppMenuAction) -> Option<MenuRole> {
    match action {
        AppMenuAction::Key(KeyInput::Undo) => Some(MenuRole::Undo),
        AppMenuAction::Key(KeyInput::Redo) => Some(MenuRole::Redo),
        AppMenuAction::Key(KeyInput::Cut) => Some(MenuRole::Cut),
        AppMenuAction::Key(KeyInput::Copy) => Some(MenuRole::Copy),
        AppMenuAction::Key(KeyInput::Paste) => Some(MenuRole::Paste),
        AppMenuAction::Key(KeyInput::SelectAll) => Some(MenuRole::SelectAll),
        AppMenuAction::Window(WindowCommand::Minimize) => Some(MenuRole::Minimize),
        AppMenuAction::Window(WindowCommand::ToggleMaximize) => Some(MenuRole::Zoom),
        AppMenuAction::Window(WindowCommand::ToggleFullscreen) => Some(MenuRole::Fullscreen),
        AppMenuAction::Window(WindowCommand::Close) => Some(MenuRole::CloseWindow),
        _ => None,
    }
}

/// Keymap action whose chord a clipboard role shows.
fn role_chord_id(role: MenuRole) -> Option<&'static str> {
    match role {
        MenuRole::Undo => Some("edit.undo"),
        MenuRole::Redo => Some("edit.redo"),
        MenuRole::Cut => Some("edit.cut"),
        MenuRole::Copy => Some("edit.copy"),
        MenuRole::Paste => Some("edit.paste"),
        MenuRole::SelectAll => Some("edit.selectAll"),
        _ => None,
    }
}

fn command_chord(key: char, shift: bool) -> Chord {
    Chord {
        key: ChordKey::Char(key),
        mods: ChordMods {
            shift,
            alt: false,
            cmd: true,
        },
    }
}

/// Keep a chord for the first row that asks for it: two rows with one key equivalent would make
/// the menu pick one silently.
fn claim(seen: &mut Vec<Chord>, chord: Option<Chord>) -> Option<Chord> {
    let chord = chord?;
    if seen.contains(&chord) {
        return None;
    }
    seen.push(chord);
    Some(chord)
}

/// Drop separators at the edges and repeated ones (rows were filtered out around them).
fn trim_separators(items: Vec<NativeMenuItem>) -> Vec<NativeMenuItem> {
    let mut out: Vec<NativeMenuItem> = Vec::with_capacity(items.len());
    for item in items {
        let separator = matches!(item, NativeMenuItem::Separator);
        if separator && matches!(out.last(), None | Some(NativeMenuItem::Separator)) {
            continue;
        }
        out.push(item);
    }
    while matches!(out.last(), Some(NativeMenuItem::Separator)) {
        out.pop();
    }
    out
}
