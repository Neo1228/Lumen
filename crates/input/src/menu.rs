//! Host-independent description of a native application menu bar.
//!
//! The app builds a [`NativeMenuBar`] from its own action table; the windowing host turns it into
//! the operating system's menu (macOS `NSMenu`) and reports a chosen row back as an action id.
//! Rows whose meaning the host owns (clipboard editing, window and application commands) are
//! [`MenuRole`]s, so they behave exactly as the matching key would.

use crate::Chord;

/// Rows the host carries out itself, the same way as the matching keyboard shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuRole {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Minimize,
    /// Zoom (toggle maximise).
    Zoom,
    Fullscreen,
    CloseWindow,
    Quit,
    /// Hide the application (native item with its own shortcut).
    Hide,
    HideOthers,
    ShowAll,
}

impl MenuRole {
    /// Stable id of the role inside the host menu; action ids never start with `role:`.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Undo => "role:undo",
            Self::Redo => "role:redo",
            Self::Cut => "role:cut",
            Self::Copy => "role:copy",
            Self::Paste => "role:paste",
            Self::SelectAll => "role:select_all",
            Self::Minimize => "role:minimize",
            Self::Zoom => "role:zoom",
            Self::Fullscreen => "role:fullscreen",
            Self::CloseWindow => "role:close_window",
            Self::Quit => "role:quit",
            Self::Hide => "role:hide",
            Self::HideOthers => "role:hide_others",
            Self::ShowAll => "role:show_all",
        }
    }

    /// The role behind a menu id, if `id` names one.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        const ALL: [MenuRole; 14] = [
            MenuRole::Undo,
            MenuRole::Redo,
            MenuRole::Cut,
            MenuRole::Copy,
            MenuRole::Paste,
            MenuRole::SelectAll,
            MenuRole::Minimize,
            MenuRole::Zoom,
            MenuRole::Fullscreen,
            MenuRole::CloseWindow,
            MenuRole::Quit,
            MenuRole::Hide,
            MenuRole::HideOthers,
            MenuRole::ShowAll,
        ];
        ALL.into_iter().find(|role| role.id() == id)
    }

    /// Roles the host builds from the system's own item (fixed shortcut, no app event).
    #[must_use]
    pub const fn is_system_item(self) -> bool {
        matches!(self, Self::Hide | Self::HideOthers | Self::ShowAll)
    }
}

/// One row of a native menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeMenuItem {
    /// An app action; the host reports `id` back when it is chosen. Ids must be unique in the bar.
    Action {
        id: String,
        label: String,
        accelerator: Option<Chord>,
        enabled: bool,
    },
    /// A host-owned row.
    Role {
        role: MenuRole,
        label: String,
        accelerator: Option<Chord>,
        enabled: bool,
    },
    Separator,
    Submenu {
        label: String,
        enabled: bool,
        items: Vec<NativeMenuItem>,
    },
}

impl NativeMenuItem {
    /// Same row kind, id/role and child structure; label, accelerator and enabled flags may differ.
    /// Rows with the same shape can be updated in place, others need the menu rebuilt.
    #[must_use]
    pub fn same_shape(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Action { id: a, .. }, Self::Action { id: b, .. }) => a == b,
            (Self::Role { role: a, .. }, Self::Role { role: b, .. }) => a == b,
            (Self::Separator, Self::Separator) => true,
            (Self::Submenu { items: a, .. }, Self::Submenu { items: b, .. }) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.same_shape(y))
            }
            _ => false,
        }
    }

    /// The same row with every accelerator removed (used while the keyboard must reach the window).
    #[must_use]
    pub fn without_accelerators(self) -> Self {
        match self {
            Self::Action {
                id, label, enabled, ..
            } => Self::Action {
                id,
                label,
                accelerator: None,
                enabled,
            },
            Self::Role {
                role,
                label,
                enabled,
                ..
            } => Self::Role {
                role,
                label,
                accelerator: None,
                enabled,
            },
            Self::Submenu {
                label,
                enabled,
                items,
            } => Self::Submenu {
                label,
                enabled,
                items: items.into_iter().map(Self::without_accelerators).collect(),
            },
            Self::Separator => Self::Separator,
        }
    }

    /// Every action id below this row (including itself).
    fn collect_action_ids<'a>(&'a self, out: &mut Vec<&'a str>) {
        match self {
            Self::Action { id, .. } => out.push(id),
            Self::Submenu { items, .. } => {
                items.iter().for_each(|item| item.collect_action_ids(out))
            }
            Self::Role { .. } | Self::Separator => {}
        }
    }
}

/// How the host treats a top-level menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NativeMenuKind {
    #[default]
    Plain,
    /// First menu, shown under the application name.
    Application,
    /// The window list menu.
    Window,
    /// Help menu (the system adds its search field).
    Help,
}

/// A top-level menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeMenu {
    pub title: String,
    pub kind: NativeMenuKind,
    pub items: Vec<NativeMenuItem>,
}

/// The whole bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeMenuBar {
    pub menus: Vec<NativeMenu>,
}

impl NativeMenuBar {
    /// True when `other` has the same menus (titles, kinds) and row structure as `self`.
    #[must_use]
    pub fn same_shape(&self, other: &Self) -> bool {
        self.menus.len() == other.menus.len()
            && self
                .menus
                .iter()
                .zip(&other.menus)
                .all(|(a, b)| a.same_shape(b))
    }

    /// Every action id in the bar, in order.
    #[must_use]
    pub fn action_ids(&self) -> Vec<&str> {
        let mut ids = Vec::new();
        for menu in &self.menus {
            for item in &menu.items {
                item.collect_action_ids(&mut ids);
            }
        }
        ids
    }

    /// The bar without any accelerator.
    #[must_use]
    pub fn without_accelerators(self) -> Self {
        Self {
            menus: self
                .menus
                .into_iter()
                .map(|menu| NativeMenu {
                    items: menu
                        .items
                        .into_iter()
                        .map(NativeMenuItem::without_accelerators)
                        .collect(),
                    ..menu
                })
                .collect(),
        }
    }
}

impl NativeMenu {
    /// Same title, kind and row structure.
    #[must_use]
    pub fn same_shape(&self, other: &Self) -> bool {
        self.title == other.title
            && self.kind == other.kind
            && self.items.len() == other.items.len()
            && self
                .items
                .iter()
                .zip(&other.items)
                .all(|(a, b)| a.same_shape(b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ChordKey, ChordMods};

    fn action(id: &str, label: &str, enabled: bool) -> NativeMenuItem {
        NativeMenuItem::Action {
            id: id.to_owned(),
            label: label.to_owned(),
            accelerator: Some(Chord {
                key: ChordKey::Char('n'),
                mods: ChordMods {
                    cmd: true,
                    ..ChordMods::default()
                },
            }),
            enabled,
        }
    }

    fn bar(items: Vec<NativeMenuItem>) -> NativeMenuBar {
        NativeMenuBar {
            menus: vec![NativeMenu {
                title: "File".to_owned(),
                kind: NativeMenuKind::Plain,
                items,
            }],
        }
    }

    #[test]
    fn role_ids_round_trip_and_never_look_like_action_ids() {
        for role in [
            MenuRole::Undo,
            MenuRole::Redo,
            MenuRole::Cut,
            MenuRole::Copy,
            MenuRole::Paste,
            MenuRole::SelectAll,
            MenuRole::Minimize,
            MenuRole::Zoom,
            MenuRole::Fullscreen,
            MenuRole::CloseWindow,
            MenuRole::Quit,
            MenuRole::Hide,
            MenuRole::HideOthers,
            MenuRole::ShowAll,
        ] {
            assert_eq!(MenuRole::from_id(role.id()), Some(role));
        }
        assert_eq!(MenuRole::from_id("keymap:tab.close"), None);
    }

    #[test]
    fn same_shape_ignores_labels_flags_and_accelerators_but_not_ids_or_order() {
        let a = bar(vec![action("x", "One", true), NativeMenuItem::Separator]);
        let b = bar(vec![action("x", "Uno", false), NativeMenuItem::Separator]);
        assert!(a.same_shape(&b));
        assert_ne!(a, b);
        let renamed = bar(vec![action("y", "One", true), NativeMenuItem::Separator]);
        assert!(!a.same_shape(&renamed));
        let shorter = bar(vec![action("x", "One", true)]);
        assert!(!a.same_shape(&shorter));
    }

    #[test]
    fn nested_submenus_compare_by_structure() {
        let sub = |count: usize| {
            bar(vec![NativeMenuItem::Submenu {
                label: "Recent".to_owned(),
                enabled: true,
                items: (0..count)
                    .map(|n| action(&format!("r{n}"), "p", true))
                    .collect(),
            }])
        };
        assert!(sub(2).same_shape(&sub(2)));
        assert!(!sub(2).same_shape(&sub(3)));
        assert_eq!(sub(3).action_ids(), vec!["r0", "r1", "r2"]);
    }

    #[test]
    fn stripping_accelerators_keeps_everything_else() {
        let bar = bar(vec![
            action("x", "One", true),
            NativeMenuItem::Submenu {
                label: "More".to_owned(),
                enabled: true,
                items: vec![action("y", "Two", false)],
            },
        ]);
        let plain = bar.clone().without_accelerators();
        assert!(plain.same_shape(&bar));
        let NativeMenuItem::Action {
            accelerator, label, ..
        } = &plain.menus[0].items[0]
        else {
            panic!("first row is an action");
        };
        assert!(accelerator.is_none());
        assert_eq!(label, "One");
        let NativeMenuItem::Submenu { items, .. } = &plain.menus[0].items[1] else {
            panic!("second row is a submenu");
        };
        assert!(matches!(
            &items[0],
            NativeMenuItem::Action {
                accelerator: None,
                enabled: false,
                ..
            }
        ));
    }
}
