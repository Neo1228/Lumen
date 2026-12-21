//! Per-owner tick jobs, appended to the frozen base registry at first use.
//!
//! A background job or per-frame poller is one `slot(...)` row in `jobs_parts/<owner>.rs`, plus
//! the small wrapper functions it names (`fn poll_x(state: &mut State) -> bool`, and for a
//! settled job `fn x_pending(state: &State) -> bool`). The slot lists the struct fields it owns
//! (`"Struct.field"`) and the `poll_*` functions it drives, which the registration test in
//! `jobs.rs` checks against every `*_job` / `*_rx` / `Receiver` field and `fn poll_*` in the
//! crate. Slot names are unique across the base registry and every part.

use super::jobs::JobSlot;
#[allow(unused_imports, reason = "re-exported for the part files")]
pub(super) use super::jobs::slot;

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

/// Every owner's slots, in owner order. The registry never changes: a new owner file is added
/// here once, by the Fixup owner.
const PARTS: &[(&str, &[JobSlot])] = &[
    ("SidebarHome", sidebar_home::SLOTS),
    ("ChatAgents", chat_agents::SLOTS),
    ("SettingsA", settings_a::SLOTS),
    ("SettingsB", settings_b::SLOTS),
    ("EditorFiles", editor_files::SLOTS),
    ("Git", git::SLOTS),
    ("TerminalBrowser", terminal_browser::SLOTS),
    ("PlatformCli", platform_cli::SLOTS),
    ("A11yI18n", a11y_i18n::SLOTS),
    ("Pixel", pixel::SLOTS),
    ("Motion", motion::SLOTS),
    ("Fixup", fixup::SLOTS),
];

/// All owner slots, in owner order.
pub(super) fn slots() -> Vec<JobSlot> {
    PARTS
        .iter()
        .flat_map(|(_, part)| part.iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::PARTS;
    use crate::tick::jobs::{JOBS, PendingJob};

    #[test]
    fn part_slot_names_are_unique_across_the_base_registry_and_every_part() {
        let mut seen: HashSet<&str> = HashSet::new();
        let parts: usize = PARTS.iter().map(|(_, part)| part.len()).sum();
        let base = JOBS.len() - parts;
        for slot in JOBS.iter().take(base) {
            seen.insert(slot.name());
        }
        for (owner, part) in PARTS {
            for slot in *part {
                assert!(
                    seen.insert(slot.name()),
                    "{owner}: job slot {:?} already exists in the base registry or another part",
                    slot.name()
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
