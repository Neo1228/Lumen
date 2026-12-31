//! Reads of the keymap for the Shortcuts pane, `/keys` and the palette.

use crate::State;
use crate::palette::PaletteCommand;

use lumen_keymap::table::{ACTIONS, Category, Kind, Scope};
use lumen_keymap::{KEYBINDINGS_FILE, Keymap};

/// One action row of the Shortcuts pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutRow {
    pub id: &'static str,
    pub title: &'static str,
    /// Effective chords, already formatted for this platform.
    pub chords: Vec<String>,
    /// The same chords split into key caps (`["Ctrl", "Shift", "T"]`).
    pub parts: Vec<Vec<String>>,
    /// Owned by the host or a text field: shown, never rebound.
    pub fixed: bool,
    /// The user changed it from the defaults.
    pub modified: bool,
    /// The chord slot waiting for a key press (`chords.len()` = a new one).
    pub recording: Option<usize>,
    /// Why the last captured chord was refused.
    pub error: Option<String>,
    /// Shares a chord with another action.
    pub conflict: bool,
    /// Disabled by the user, with its chords kept for Enable.
    pub restorable: bool,
    pub category: Category,
    pub scope: Scope,
    /// Titles of the actions this one shares a chord with.
    pub clashes: Vec<&'static str>,
    /// A key without a modifier was pressed while this row recorded.
    pub needs_modifier: bool,
    /// A captured chord another action owns, waiting for the user's choice.
    pub pending: Option<ShortcutConflict>,
}

/// A chord the recorder captured that another bindable action already uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutConflict {
    pub chord: String,
    pub other: &'static str,
    /// The slot being edited held a chord the other action can take in exchange.
    pub can_swap: bool,
}

/// The rows of one category.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutGroup {
    pub title: &'static str,
    pub rows: Vec<ShortcutRow>,
}

/// Title shown in the Shortcuts pane, matching the reference wording where it differs.
fn display_title(id: &str, fallback: &'static str) -> &'static str {
    match id {
        "worktree.navigateUp" => "Previous workspace",
        "worktree.navigateDown" => "Next workspace",
        _ => fallback,
    }
}

/// A digit binding stands for 1 to 9: show the range on its last key cap.
fn digit_range(digits: bool, mut parts: Vec<Vec<String>>) -> Vec<Vec<String>> {
    if digits {
        for chord in &mut parts {
            if let Some(last) = chord.last_mut() {
                *last = format!("{last}\u{2013}9");
            }
        }
    }
    parts
}

impl State {
    /// Every action, grouped by category in display order.
    pub fn shortcut_groups(&self) -> Vec<ShortcutGroup> {
        let map = &self.app.keys.map;
        let conflicts = map.conflicting_actions();
        Category::ALL
            .iter()
            .filter_map(|category| {
                let rows: Vec<ShortcutRow> = ACTIONS
                    .iter()
                    .filter(|def| def.category == *category)
                    .map(|def| ShortcutRow {
                        id: def.id,
                        title: display_title(def.id, def.title),
                        chords: map.labels(def.id),
                        parts: digit_range(def.digits, map.label_parts(def.id)),
                        fixed: def.kind == Kind::Fixed,
                        modified: map.is_modified(def.id),
                        recording: self
                            .app
                            .keys
                            .recording
                            .as_ref()
                            .filter(|(id, _)| id == def.id)
                            .map(|(_, slot)| *slot),
                        error: self
                            .app
                            .keys
                            .error
                            .as_ref()
                            .filter(|(id, _)| id == def.id)
                            .map(|(_, why)| why.clone()),
                        conflict: conflicts.contains(def.id),
                        restorable: self.app.settings_ui.shortcut_stash.contains_key(def.id),
                        category: def.category,
                        scope: def.scope,
                        clashes: if conflicts.contains(def.id) {
                            map.clash_titles(def.id)
                        } else {
                            Vec::new()
                        },
                        needs_modifier: self.app.keys.needs_modifier.as_deref() == Some(def.id),
                        pending: self
                            .app
                            .keys
                            .conflict
                            .as_ref()
                            .filter(|pending| pending.action == def.id)
                            .map(|pending| ShortcutConflict {
                                chord: lumen_input::chord::display(
                                    pending.chord,
                                    cfg!(target_os = "macos"),
                                ),
                                other: display_title(pending.other.id, pending.other.title),
                                can_swap: map.chords(def.id).get(pending.slot).is_some(),
                            }),
                    })
                    .collect();
                (!rows.is_empty()).then_some(ShortcutGroup {
                    title: category.title(),
                    rows,
                })
            })
            .collect()
    }

    /// Problems in `keybindings.json` and chords two actions share.
    pub fn shortcut_diagnostics(&self) -> &[String] {
        self.app.keys.map.diagnostics()
    }

    /// Where the user's bindings are stored.
    pub fn shortcuts_file(&self) -> String {
        let path = Keymap::path(&self.host.data_dir);
        let shown = self.tilde_path(&path.display().to_string());
        if shown.starts_with('~') {
            shown
        } else {
            "~/.lumen/keybindings.json".to_owned()
        }
    }

    /// Reset all waits for the user's confirmation.
    pub fn shortcuts_reset_pending(&self) -> bool {
        self.app.keys.confirm_reset_all
    }

    /// Some action differs from its defaults.
    #[cfg(any(test, feature = "test-support"))]
    pub fn shortcuts_modified(&self) -> bool {
        self.app.keys.map.any_modified()
    }

    /// First chord of an action as shown to the user, `""` when unbound.
    pub fn shortcut_label(&self, action_id: &str) -> String {
        self.app.keys.map.label(action_id)
    }

    /// The shortcut a palette row shows: the keymap's chord for the action that runs the
    /// command, else the command's own hint (`Esc`).
    pub fn palette_shortcut(&self, command: &PaletteCommand) -> String {
        match ACTIONS
            .iter()
            .find(|def| def.palette == command.id || def.id == command.id)
        {
            Some(def) => self.app.keys.map.label(def.id),
            None => lumen_i18n::localize_keys(command.shortcut, lumen_i18n::DesktopOs::current())
                .into_owned(),
        }
    }

    /// The `/keys` listing: one line per action, grouped.
    pub(crate) fn keys_listing(&self) -> String {
        let mut lines = vec![lumen_i18n::tr_with(
            "korean.msg.keyboard_shortcuts_rebind_in_settings_ke",
            &[("KEYBINDINGS_FILE", &KEYBINDINGS_FILE)],
        )];
        for group in self.shortcut_groups() {
            lines.push(String::new());
            lines.push(group.title.to_owned());
            for row in group.rows {
                let chords = if row.chords.is_empty() {
                    "unbound".to_owned()
                } else {
                    row.chords.join(", ")
                };
                lines.push(format!("  {chords}  {}", row.title));
            }
        }
        for problem in self.shortcut_diagnostics() {
            lines.push(String::new());
            lines.push(problem.clone());
        }
        lines.join("\n")
    }
}
