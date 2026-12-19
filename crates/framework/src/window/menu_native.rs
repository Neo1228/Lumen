//! macOS adapter: builds the system menu bar (`NSMenu`) from a [`NativeMenuBar`] with `muda` and
//! keeps it in step with later models (in-place property updates, per-menu rebuilds).
//!
//! `muda` owns the AppKit target class, key-equivalent mapping and Window/Help registration; the
//! crate's own `unsafe` stays inside that dependency. Every chosen row reaches the event loop as
//! [`UserEvent::Menu`] with the row's id, so it runs on the main thread like any other event.

use std::sync::{Arc, Mutex};

use lumen_input::{
    Chord, ChordKey, MenuRole, NativeMenu, NativeMenuBar, NativeMenuItem, NativeMenuKind,
};
use muda::accelerator::{Key, KeyAccelerator, Modifiers, NamedKey};
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use winit::event_loop::EventLoopProxy;

use super::UserEvent;

/// Why the system menu bar is not in use.
#[derive(Debug)]
pub(super) enum InstallError {
    Failed(String),
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self::Failed(message) = self;
        f.write_str(message)
    }
}

impl InstallError {
    /// Worth a log line (the stub's "no adapter on this platform" is not).
    pub(super) fn is_notable(&self) -> bool {
        true
    }
}

/// The installed menu bar and the handles needed to update it.
pub(super) struct Installed {
    // Dropping the menu would detach it from the application.
    _menu: Menu,
    tops: Vec<Top>,
}

struct Top {
    submenu: Submenu,
    rows: Vec<Row>,
}

/// Handle of one model row, parallel to the model's item list.
enum Row {
    Item(MenuItem),
    Sub {
        submenu: Submenu,
        rows: Vec<Row>,
    },
    /// Separators and system items: nothing to update.
    Fixed,
}

/// Convert a stored chord to a menu key equivalent; `None` for keys AppKit cannot show.
pub(super) fn key_accelerator(chord: Chord) -> Option<KeyAccelerator> {
    let mut mods = Modifiers::empty();
    if chord.mods.cmd {
        mods |= Modifiers::META;
    }
    if chord.mods.alt {
        mods |= Modifiers::ALT;
    }
    if chord.mods.shift {
        mods |= Modifiers::SHIFT;
    }
    let named = |key: NamedKey| Some(Key::Named(key));
    let key = match chord.key {
        ChordKey::Char(ch) => Some(Key::Character(ch.to_string())),
        ChordKey::Left => named(NamedKey::ArrowLeft),
        ChordKey::Right => named(NamedKey::ArrowRight),
        ChordKey::Up => named(NamedKey::ArrowUp),
        ChordKey::Down => named(NamedKey::ArrowDown),
        ChordKey::Home => named(NamedKey::Home),
        ChordKey::End => named(NamedKey::End),
        ChordKey::PageUp => named(NamedKey::PageUp),
        ChordKey::PageDown => named(NamedKey::PageDown),
        ChordKey::Backspace => named(NamedKey::Backspace),
        ChordKey::Delete => named(NamedKey::Delete),
        ChordKey::Enter => named(NamedKey::Enter),
        ChordKey::Insert => named(NamedKey::Insert),
        ChordKey::F(n) => function_key(n).and_then(named),
    }?;
    Some(KeyAccelerator::new(mods, key))
}

fn function_key(n: u8) -> Option<NamedKey> {
    Some(match n {
        1 => NamedKey::F1,
        2 => NamedKey::F2,
        3 => NamedKey::F3,
        4 => NamedKey::F4,
        5 => NamedKey::F5,
        6 => NamedKey::F6,
        7 => NamedKey::F7,
        8 => NamedKey::F8,
        9 => NamedKey::F9,
        10 => NamedKey::F10,
        11 => NamedKey::F11,
        12 => NamedKey::F12,
        _ => return None,
    })
}

fn set_accelerator(item: &MenuItem, accelerator: Option<Chord>) {
    if let Err(error) = item.set_key_accelerator(accelerator.and_then(key_accelerator)) {
        eprintln!("lumen: menu shortcut not applied: {error}");
    }
}

/// Install the bar as the application's main menu and route chosen rows to `proxy`.
pub(super) fn install(
    model: &NativeMenuBar,
    proxy: EventLoopProxy<UserEvent>,
) -> Result<Installed, InstallError> {
    let proxy = Mutex::new(proxy);
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if let Ok(proxy) = proxy.lock() {
            // A closed loop means the app is exiting; nothing is left to tell.
            let _ = proxy.send_event(UserEvent::Menu(event.id.0));
        }
    })));
    build(model).map_err(|error| InstallError::Failed(error.to_string()))
}

fn build(model: &NativeMenuBar) -> Result<Installed, muda::Error> {
    let menu = Menu::new();
    let mut tops = Vec::with_capacity(model.menus.len());
    for entry in &model.menus {
        let submenu = Submenu::new(&entry.title, true);
        let rows = append_rows(&submenu, &entry.items)?;
        menu.append(&submenu)?;
        tops.push(Top { submenu, rows });
    }
    menu.init_for_nsapp();
    for (entry, top) in model.menus.iter().zip(&tops) {
        match entry.kind {
            NativeMenuKind::Window => top.submenu.set_as_windows_menu_for_nsapp(),
            NativeMenuKind::Help => top.submenu.set_as_help_menu_for_nsapp(),
            NativeMenuKind::Plain | NativeMenuKind::Application => {}
        }
    }
    Ok(Installed { _menu: menu, tops })
}

fn append_rows(parent: &Submenu, items: &[NativeMenuItem]) -> Result<Vec<Row>, muda::Error> {
    items.iter().map(|item| append_row(parent, item)).collect()
}

fn append_row(parent: &Submenu, item: &NativeMenuItem) -> Result<Row, muda::Error> {
    match item {
        NativeMenuItem::Action {
            id,
            label,
            accelerator,
            enabled,
        } => plain_item(parent, id, label, *accelerator, *enabled),
        NativeMenuItem::Role {
            role,
            label,
            accelerator,
            enabled,
        } => match system_item(*role, label) {
            Some(system) => {
                parent.append(&system)?;
                Ok(Row::Fixed)
            }
            None => plain_item(parent, role.id(), label, *accelerator, *enabled),
        },
        NativeMenuItem::Separator => {
            parent.append(&PredefinedMenuItem::separator())?;
            Ok(Row::Fixed)
        }
        NativeMenuItem::Submenu {
            label,
            enabled,
            items,
        } => {
            let submenu = Submenu::new(label, *enabled);
            let rows = append_rows(&submenu, items)?;
            parent.append(&submenu)?;
            Ok(Row::Sub { submenu, rows })
        }
    }
}

fn plain_item(
    parent: &Submenu,
    id: &str,
    label: &str,
    accelerator: Option<Chord>,
    enabled: bool,
) -> Result<Row, muda::Error> {
    let item = MenuItem::with_id(id, label, enabled, None);
    set_accelerator(&item, accelerator);
    parent.append(&item)?;
    Ok(Row::Item(item))
}

/// AppKit's own item for the application roles (fixed shortcut, no app event).
fn system_item(role: MenuRole, label: &str) -> Option<PredefinedMenuItem> {
    match role {
        MenuRole::Hide => Some(PredefinedMenuItem::hide(Some(label))),
        MenuRole::HideOthers => Some(PredefinedMenuItem::hide_others(Some(label))),
        MenuRole::ShowAll => Some(PredefinedMenuItem::show_all(Some(label))),
        _ => None,
    }
}

impl Installed {
    /// Bring the system menu from `old` (what it shows now) to `new`.
    pub(super) fn apply(
        &mut self,
        old: &NativeMenuBar,
        new: &NativeMenuBar,
    ) -> Result<(), InstallError> {
        let failed = |error: muda::Error| InstallError::Failed(error.to_string());
        let titles_match = old.menus.len() == new.menus.len()
            && old
                .menus
                .iter()
                .zip(&new.menus)
                .all(|(a, b)| a.title == b.title && a.kind == b.kind);
        if !titles_match || self.tops.len() != new.menus.len() {
            *self = build(new).map_err(failed)?;
            return Ok(());
        }
        for ((top, old_menu), new_menu) in self.tops.iter_mut().zip(&old.menus).zip(&new.menus) {
            if old_menu == new_menu {
                continue;
            }
            if old_menu.same_shape(new_menu) {
                update_rows(&top.rows, &old_menu.items, &new_menu.items);
            } else {
                rebuild(top, new_menu).map_err(failed)?;
            }
        }
        Ok(())
    }
}

fn rebuild(top: &mut Top, model: &NativeMenu) -> Result<(), muda::Error> {
    while top.submenu.remove_at(0).is_some() {}
    top.rows = append_rows(&top.submenu, &model.items)?;
    Ok(())
}

fn update_rows(rows: &[Row], old: &[NativeMenuItem], new: &[NativeMenuItem]) {
    for ((row, before), after) in rows.iter().zip(old).zip(new) {
        if before == after {
            continue;
        }
        match (row, after) {
            (
                Row::Item(item),
                NativeMenuItem::Action {
                    label,
                    accelerator,
                    enabled,
                    ..
                }
                | NativeMenuItem::Role {
                    label,
                    accelerator,
                    enabled,
                    ..
                },
            ) => {
                if item.text() != *label {
                    item.set_text(label);
                }
                if item.is_enabled() != *enabled {
                    item.set_enabled(*enabled);
                }
                set_accelerator(item, *accelerator);
            }
            (
                Row::Sub { submenu, rows },
                NativeMenuItem::Submenu {
                    label,
                    enabled,
                    items,
                },
            ) => {
                if submenu.text() != *label {
                    submenu.set_text(label);
                }
                if submenu.is_enabled() != *enabled {
                    submenu.set_enabled(*enabled);
                }
                if let NativeMenuItem::Submenu {
                    items: old_items, ..
                } = before
                {
                    update_rows(rows, old_items, items);
                }
            }
            _ => {}
        }
    }
}
