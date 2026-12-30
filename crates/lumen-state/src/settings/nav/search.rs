//! Ranking the search table against what was typed.

use super::*;
use crate::settings::{SETTINGS_ENTRIES, SettingsEntry};

/// Which part of an entry a query matched, best tier first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SettingsMatch {
    Title,
    Section,
    Description,
    Keyword,
}

/// A matching catalogue entry with its rank.
#[derive(Clone, Copy, Debug)]
pub struct SettingsHit {
    pub entry: &'static SettingsEntry,
    /// The best tier any query word matched in.
    pub matched: SettingsMatch,
}

/// Edit distance between `a` and `b`, or `None` once it exceeds `max` (bounded, so a long word
/// costs at most `max + 1` cells per row).
pub(super) fn bounded_distance(a: &str, b: &str, max: usize) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        let mut best = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            let v = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
            best = best.min(v);
            cur.push(v);
        }
        if best > max {
            return None;
        }
        prev = cur;
    }
    prev.last().copied().filter(|d| *d <= max)
}

/// Typos tolerated for a query word: none below four letters, one up to six, two beyond.
pub(super) const fn typo_budget(len: usize) -> usize {
    match len {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

pub(super) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

/// Rank of `term` against one lowercase `text` (lower is better): exact word 0, text prefix 1,
/// word prefix 2, substring 4, typo 6, relative to the tier base.
pub(super) fn rank_in(text: &str, term: &str) -> Option<u32> {
    if text.starts_with(term) {
        return Some(if text == term { 0 } else { 1 });
    }
    if words(text).any(|word| word == term) {
        return Some(0);
    }
    if words(text).any(|word| word.starts_with(term)) {
        return Some(2);
    }
    if text.contains(term) {
        return Some(4);
    }
    let budget = typo_budget(term.chars().count());
    if budget > 0
        && words(text).any(|word| {
            let head: String = word.chars().take(term.chars().count()).collect();
            bounded_distance(term, word, budget).is_some()
                || (word.chars().count() > term.chars().count()
                    && bounded_distance(term, &head, budget).is_some())
        })
    {
        return Some(6);
    }
    None
}

/// Whether the pane draws the row of `anchor`: sound rows need a sound player, the unread badge
/// does not exist on Windows, and the permission row needs a system page to open.
pub(super) fn row_shown(anchor: &str, sound_ok: bool, os: lumen_i18n::DesktopOs) -> bool {
    match anchor {
        "notify-sound" | "notify-agent-sound" | "notify-custom-file" => sound_ok,
        "notify-dock-unread" => os != lumen_i18n::DesktopOs::Windows,
        "permissions" => crate::settings_page(os, "notifications").is_some(),
        _ => true,
    }
}

/// Whether this machine shows the settings row of `anchor`.
#[must_use]
pub fn settings_row_shown(anchor: &str) -> bool {
    row_shown(
        anchor,
        crate::notify::sound_supported(),
        lumen_i18n::DesktopOs::current(),
    )
}

/// Entries matching every word of `query`, best first. Tiers: title, then section (the pane
/// name), then the pane description, then keywords; inside a tier an exact word beats a prefix,
/// a prefix beats a substring, and a small typo ranks last. Hits are grouped by pane, the pane
/// holding the best hit first.
pub fn search_settings(query: &str, shortcuts_available: bool) -> Vec<SettingsHit> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(u32, usize, SettingsMatch, &'static SettingsEntry)> = Vec::new();
    let sound_ok = crate::notify::sound_supported();
    for (index, entry) in SETTINGS_ENTRIES.iter().enumerate() {
        if entry.pane == SettingsPane::Shortcuts && !shortcuts_available {
            continue;
        }
        // A result must lead to a row that this machine shows.
        if !row_shown(entry.anchor, sound_ok, lumen_i18n::DesktopOs::current()) {
            continue;
        }
        let title = entry.title.to_lowercase();
        let section = entry.pane.title().to_lowercase();
        let description = entry.pane.description().unwrap_or("").to_lowercase();
        let keywords = entry.keywords.to_lowercase();
        let mut score = 0;
        let mut best = SettingsMatch::Keyword;
        let mut all = true;
        for term in &terms {
            let hit = rank_in(&title, term)
                .map(|r| (r, SettingsMatch::Title))
                .or_else(|| rank_in(&section, term).map(|r| (10 + r, SettingsMatch::Section)))
                .or_else(|| {
                    (term.chars().count() >= 3)
                        .then(|| rank_in(&description, term))
                        .flatten()
                        .map(|r| (20 + r, SettingsMatch::Description))
                })
                .or_else(|| rank_in(&keywords, term).map(|r| (30 + r, SettingsMatch::Keyword)));
            let Some((rank, tier)) = hit else {
                all = false;
                break;
            };
            score += rank;
            best = best.min(tier);
        }
        if all {
            scored.push((score, index, best, entry));
        }
    }
    let panes = SettingsPane::ALL;
    let rank_of = |pane: SettingsPane| panes.iter().position(|p| *p == pane).unwrap_or(0);
    let mut group_best: Vec<(SettingsPane, u32)> = Vec::new();
    for (score, _, _, entry) in &scored {
        match group_best.iter_mut().find(|(pane, _)| *pane == entry.pane) {
            Some((_, best)) => *best = (*best).min(*score),
            None => group_best.push((entry.pane, *score)),
        }
    }
    let group_key = |pane: SettingsPane| {
        let best = group_best
            .iter()
            .find(|(p, _)| *p == pane)
            .map_or(u32::MAX, |(_, b)| *b);
        (best, rank_of(pane))
    };
    scored.sort_by_key(|&(score, index, _, entry)| (group_key(entry.pane), score, index));
    scored
        .into_iter()
        .map(|(_, _, matched, entry)| SettingsHit { entry, matched })
        .collect()
}
