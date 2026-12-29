//! Per-owner scene tables, concatenated after the base table at startup.
//!
//! The base table (`BASE_SCENES` in `scenes.rs`) is frozen. A new scene goes into the
//! `SCENES` table of `parts/<owner>.rs`, together with the `impl State` helper that builds it, so
//! two owners never edit the same lines. [`super::scenes`] returns base scenes first, then each
//! owner in the order below; the view tests audit the base chunks by index and every owner's
//! scenes through one sharded test per owner, so adding a scene needs no test-constant edit.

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
mod ui_polish;

use super::SceneBuilder;

/// One owner's scene table.
pub(super) struct OwnerScenes {
    pub(super) owner: &'static str,
    pub(super) scenes: &'static [(&'static str, SceneBuilder)],
}

/// Every owner's table, in the order the merged table lists them. The registry never changes:
/// a new owner is added here once, by the Fixup owner.
pub(super) const OWNERS: &[OwnerScenes] = &[
    OwnerScenes {
        owner: "SidebarHome",
        scenes: sidebar_home::SCENES,
    },
    OwnerScenes {
        owner: "ChatAgents",
        scenes: chat_agents::SCENES,
    },
    OwnerScenes {
        owner: "SettingsA",
        scenes: settings_a::SCENES,
    },
    OwnerScenes {
        owner: "SettingsB",
        scenes: settings_b::SCENES,
    },
    OwnerScenes {
        owner: "EditorFiles",
        scenes: editor_files::SCENES,
    },
    OwnerScenes {
        owner: "Git",
        scenes: git::SCENES,
    },
    OwnerScenes {
        owner: "TerminalBrowser",
        scenes: terminal_browser::SCENES,
    },
    OwnerScenes {
        owner: "PlatformCli",
        scenes: platform_cli::SCENES,
    },
    OwnerScenes {
        owner: "A11yI18n",
        scenes: a11y_i18n::SCENES,
    },
    OwnerScenes {
        owner: "Pixel",
        scenes: pixel::SCENES,
    },
    OwnerScenes {
        owner: "Motion",
        scenes: motion::SCENES,
    },
    OwnerScenes {
        owner: "Fixup",
        scenes: fixup::SCENES,
    },
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::OWNERS;
    use crate::{SCENE_OWNERS, base_scene_count, owner_scenes, scenes};

    /// Rows the frozen base table repeats verbatim (the same builder twice); they stay so the
    /// base chunk boundaries in the view tests keep their indices.
    const BASE_REPEATS: [&str; 2] = ["light-settings-mcp", "light-settings-mobile"];

    #[test]
    fn scene_names_are_unique_across_the_base_table_and_every_owner() {
        let mut seen = HashSet::new();
        for (name, _) in scenes() {
            assert!(
                name.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                    && !name.is_empty(),
                "scene name {name:?} must be lowercase kebab-case"
            );
            assert!(
                seen.insert(*name) || BASE_REPEATS.contains(name),
                "duplicate scene name {name:?}"
            );
        }
    }

    #[test]
    fn owner_tables_follow_the_base_table_in_owner_order() {
        let owners: Vec<&str> = OWNERS.iter().map(|part| part.owner).collect();
        assert_eq!(owners, SCENE_OWNERS);
        let mut expected = base_scene_count();
        for part in OWNERS {
            let merged = owner_scenes(part.owner);
            assert_eq!(merged.len(), part.scenes.len(), "{}", part.owner);
            let at = scenes()
                .iter()
                .position(|(name, _)| part.scenes.first().is_some_and(|(first, _)| first == name));
            if !part.scenes.is_empty() {
                assert_eq!(at, Some(expected), "{} starts out of order", part.owner);
            }
            expected += part.scenes.len();
        }
        assert_eq!(scenes().len(), expected);
        assert!(owner_scenes("NoSuchOwner").is_empty());
    }
}
