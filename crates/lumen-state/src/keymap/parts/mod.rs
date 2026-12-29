//! Per-owner keymap rows, appended to the frozen base table at first use.
//!
//! A new shortcut is one [`PartAction`] in `parts/<owner>.rs`: the [`ActionDef`] row (id, title,
//! category, default chords per platform) and the function that runs it. Chord dispatch, the
//! Shortcuts pane, `/keys`, conflict detection and `keybindings.json` all read the merged table,
//! so the owner edits nothing else. The title doubles as the catalog lookup key in the Shortcuts
//! pane: add a message to `crates/lumen-i18n/src/parts/<owner>.rs` whose English text is exactly the title.
//!
//! Ids are `<area>.<verb>` like the base rows and must be unique across the base table and every
//! part (the `keymap` tests check it).

use crate::State;

use super::table::ActionDef;

mod a11y_i18n;
mod chat_agents;
mod editor_files;
mod fixup;
mod git;
mod motion;
mod pixel;
mod platform_cli;
mod settings_a;
mod settings_b;
mod sidebar_home;
mod terminal_browser;

/// One shortcut: the table row and the function a chord (or the menu bar) runs.
pub(super) struct PartAction {
    pub(super) def: ActionDef,
    pub(super) run: fn(&mut State),
}

/// Every owner's rows, in owner order. The registry never changes: a new owner file is added here
/// once, by the Fixup owner.
pub(super) const PARTS: &[(&str, &[PartAction])] = &[
    ("SidebarHome", sidebar_home::ACTIONS),
    ("ChatAgents", chat_agents::ACTIONS),
    ("SettingsA", settings_a::ACTIONS),
    ("SettingsB", settings_b::ACTIONS),
    ("EditorFiles", editor_files::ACTIONS),
    ("Git", git::ACTIONS),
    ("TerminalBrowser", terminal_browser::ACTIONS),
    ("PlatformCli", platform_cli::ACTIONS),
    ("A11yI18n", a11y_i18n::ACTIONS),
    ("Pixel", pixel::ACTIONS),
    ("Motion", motion::ACTIONS),
    ("Fixup", fixup::ACTIONS),
];

/// The rows of every part, in owner order.
pub(super) fn defs() -> Vec<ActionDef> {
    PARTS
        .iter()
        .flat_map(|(_, part)| part.iter().map(|action| action.def))
        .collect()
}

/// The function that runs the part action `id`, if a part defines it.
pub(super) fn runner(id: &str) -> Option<fn(&mut State)> {
    PARTS
        .iter()
        .flat_map(|(_, part)| part.iter())
        .find(|action| action.def.id == id)
        .map(|action| action.run)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::PARTS;
    use crate::keymap::table::{ACTIONS, action};

    #[test]
    fn part_action_ids_are_unique_titled_and_in_the_merged_table() {
        let mut seen: HashSet<&str> = HashSet::new();
        for def in super::super::table::base_rows() {
            assert!(seen.insert(def.id), "duplicate base action id {}", def.id);
        }
        for (owner, part) in PARTS {
            for entry in *part {
                let def = &entry.def;
                assert!(
                    seen.insert(def.id),
                    "{owner}: action id {} already exists in the base table or another part",
                    def.id
                );
                assert!(
                    !def.title.trim().is_empty(),
                    "{owner}: {} has no title",
                    def.id
                );
                assert!(
                    action(def.id).is_some(),
                    "{owner}: {} is missing from the merged table",
                    def.id
                );
            }
        }
        let parts: usize = PARTS.iter().map(|(_, part)| part.len()).sum();
        assert_eq!(
            ACTIONS.len(),
            super::super::table::base_rows().len() + parts
        );
    }

    #[test]
    fn part_owner_names_match_the_registry() {
        let owners: Vec<&str> = PARTS.iter().map(|(owner, _)| *owner).collect();
        assert_eq!(owners, crate::SCENE_OWNERS);
    }
}
