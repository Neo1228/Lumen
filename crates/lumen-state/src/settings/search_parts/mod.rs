//! Per-owner settings-search entries, appended to the frozen base list at first use.
//!
//! A row that should be findable in Settings search is one `entry(pane, anchor, title,
//! keywords)` in `search_parts/<owner>.rs`; the view gives the row the same `anchor`. The title is
//! the English text of a catalog message (add it to `crates/lumen-i18n/src/parts/<owner>.rs`). Anchors are
//! unique across the base list and every part, and a view test checks that every anchor exists on
//! its pane.

use super::nav::SettingsEntry;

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

/// Every owner's entries, in owner order. The registry never changes: a new owner file is added
/// here once, by the Fixup owner.
const PARTS: &[(&str, &[SettingsEntry])] = &[
    ("SidebarHome", sidebar_home::ENTRIES),
    ("ChatAgents", chat_agents::ENTRIES),
    ("SettingsA", settings_a::ENTRIES),
    ("SettingsB", settings_b::ENTRIES),
    ("EditorFiles", editor_files::ENTRIES),
    ("Git", git::ENTRIES),
    ("TerminalBrowser", terminal_browser::ENTRIES),
    ("PlatformCli", platform_cli::ENTRIES),
    ("A11yI18n", a11y_i18n::ENTRIES),
    ("Pixel", pixel::ENTRIES),
    ("Motion", motion::ENTRIES),
    ("Fixup", fixup::ENTRIES),
];

/// All owner entries, in owner order.
pub(super) fn entries() -> Vec<SettingsEntry> {
    PARTS
        .iter()
        .flat_map(|(_, part)| part.iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::PARTS;
    use crate::SETTINGS_ENTRIES;

    #[test]
    fn part_anchors_are_unique_across_the_base_list_and_every_part() {
        let mut seen: HashSet<&str> = HashSet::new();
        let base = SETTINGS_ENTRIES.len() - PARTS.iter().map(|(_, part)| part.len()).sum::<usize>();
        for entry in SETTINGS_ENTRIES.iter().take(base) {
            seen.insert(entry.anchor);
        }
        for (owner, part) in PARTS {
            for entry in *part {
                assert!(
                    seen.insert(entry.anchor),
                    "{owner}: anchor {:?} already exists in the base list or another part",
                    entry.anchor
                );
                assert!(
                    !entry.title.trim().is_empty(),
                    "{owner}: {} has no title",
                    entry.anchor
                );
            }
        }
    }

    #[test]
    fn part_owner_names_match_the_registry() {
        let owners: Vec<&str> = PARTS.iter().map(|(owner, _)| *owner).collect();
        assert_eq!(owners, crate::SCENE_OWNERS);
    }
}
