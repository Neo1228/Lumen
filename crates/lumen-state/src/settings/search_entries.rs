//! Every setting the search finds, in result order.
//!
//! A row that should be findable is one `entry(pane, anchor, title, keywords)` at the end of
//! `search_entries/more.rs`; the view gives the row the same `anchor`. The title is the English
//! text of a catalog message. Anchors are unique, and a view test checks that every anchor exists
//! on its pane.

use std::sync::LazyLock;

use super::SettingsPane;

mod base;
mod more;

/// One searchable setting: the pane it lives on and the row anchor the view gives that row.
#[derive(Clone, Copy, Debug)]
pub struct SettingsEntry {
    pub pane: SettingsPane,
    pub anchor: &'static str,
    pub title: &'static str,
    pub keywords: &'static str,
}

const fn entry(
    pane: SettingsPane,
    anchor: &'static str,
    title: &'static str,
    keywords: &'static str,
) -> SettingsEntry {
    SettingsEntry {
        pane,
        anchor,
        title,
        keywords,
    }
}

/// Every setting the search finds.
pub static SETTINGS_ENTRIES: LazyLock<Vec<SettingsEntry>> =
    LazyLock::new(|| [base::ENTRIES, more::ENTRIES].concat());

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::SETTINGS_ENTRIES;

    #[test]
    fn anchors_are_unique_and_every_entry_has_a_title() {
        let mut seen = HashSet::new();
        for entry in SETTINGS_ENTRIES.iter() {
            assert!(
                seen.insert(entry.anchor),
                "anchor {:?} is used twice",
                entry.anchor
            );
            assert!(!entry.title.trim().is_empty(), "{}", entry.anchor);
        }
    }
}
