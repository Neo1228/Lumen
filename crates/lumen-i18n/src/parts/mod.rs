//! Message parts grouped by concern, merged with the base catalog when the
//! catalog is first read.
//!
//! The base catalog (`catalog.rs`) and the ten overlays (`lang_<code>.rs`) are
//! frozen: nobody adds to them. A **new** message goes into the part file of the
//! area that shows it, `parts/<area>.rs`. One entry carries the English source
//! and all ten translations, so a message is never half-translated:
//!
//! ```ignore
//! msg!("sidebar_home.rail.pin_tip",
//!     en: "Pin to the rail", ko: "레일에 고정", zh: "固定到侧栏", zh_hant: "固定到側欄",
//!     ja: "レールに固定", es: "Fijar en la barra", fr: "Épingler à la barre",
//!     pt: "Fixar na barra", ru: "Закрепить на панели", tr: "Çubuğa sabitle",
//!     de: "An Leiste anheften"),
//! ```
//!
//! Rules (enforced by the `lumen-i18n` tests): entries are sorted by id inside a
//! part, an id is unique across the base catalog and every part, every locale
//! text is non-empty, placeholder names match the English source in every
//! locale, and no text holds a literal escape.
//! Start a new id with a namespace for its feature (`<feature>.<name>`); ids
//! never change when a message moves between parts.

use std::sync::OnceLock;

use super::Language;
use super::catalog::{BASE, Message};

/// One new message: stable id, English source and one text per other locale.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PartMessage {
    id: &'static str,
    en: &'static str,
    ko: &'static str,
    zh: &'static str,
    zh_hant: &'static str,
    ja: &'static str,
    es: &'static str,
    fr: &'static str,
    pt: &'static str,
    ru: &'static str,
    tr: &'static str,
    de: &'static str,
}

impl PartMessage {
    /// The text for `language` (`en` is the source).
    pub(crate) fn text(&self, language: Language) -> &'static str {
        match language.code() {
            "ko" => self.ko,
            "zh" => self.zh,
            "zh-Hant" => self.zh_hant,
            "ja" => self.ja,
            "es" => self.es,
            "fr" => self.fr,
            "pt" => self.pt,
            "ru" => self.ru,
            "tr" => self.tr,
            "de" => self.de,
            _ => self.en,
        }
    }
}

/// One message with its English source and every locale text, in a fixed field order.
macro_rules! msg {
    ($id:literal,
     en: $en:literal, ko: $ko:literal, zh: $zh:literal, zh_hant: $zh_hant:literal,
     ja: $ja:literal, es: $es:literal, fr: $fr:literal, pt: $pt:literal,
     ru: $ru:literal, tr: $tr:literal, de: $de:literal $(,)?) => {
        $crate::parts::PartMessage {
            id: $id,
            en: $en,
            ko: $ko,
            zh: $zh,
            zh_hant: $zh_hant,
            ja: $ja,
            es: $es,
            fr: $fr,
            pt: $pt,
            ru: $ru,
            tr: $tr,
            de: $de,
        }
    };
}
mod agents;
mod browser;
mod chat;
mod documents;
mod editor;
mod errors;
mod git;
mod platform;
mod plurals;
mod settings;
mod shell;
mod terminal;
mod workspace;

/// Every part by area. A new area file is registered here.
pub(super) const PARTS: &[(&str, &[PartMessage])] = &[
    ("errors", errors::MESSAGES),
    ("plurals", plurals::MESSAGES),
    ("agents", agents::MESSAGES),
    ("chat", chat::MESSAGES),
    ("settings", settings::MESSAGES),
    ("workspace", workspace::MESSAGES),
    ("git", git::MESSAGES),
    ("editor", editor::MESSAGES),
    ("terminal", terminal::MESSAGES),
    ("browser", browser::MESSAGES),
    ("platform", platform::MESSAGES),
    ("shell", shell::MESSAGES),
    ("documents", documents::MESSAGES),
];

/// The merged catalog: base messages and every part message, sorted by id.
pub(super) struct Merged {
    pub(super) messages: Vec<Message>,
    /// Part messages sorted by id, for locale lookups.
    index: Vec<&'static PartMessage>,
}

static MERGED: OnceLock<Merged> = OnceLock::new();

/// The merged catalog, built once on first use.
pub(super) fn merged() -> &'static Merged {
    MERGED.get_or_init(|| {
        let mut messages: Vec<Message> = BASE.to_vec();
        let mut index: Vec<&'static PartMessage> = Vec::new();
        for (_, part) in PARTS {
            for entry in *part {
                messages.push(Message {
                    id: entry.id,
                    source: entry.en,
                });
                index.push(entry);
            }
        }
        // Stable sorts keep a base entry ahead of a part entry with the same id; the tests reject
        // such duplicates, the dedup only keeps a release build deterministic.
        messages.sort_by(|a, b| a.id.cmp(b.id));
        messages.dedup_by(|b, a| a.id == b.id);
        index.sort_by(|a, b| a.id.cmp(b.id));
        index.dedup_by(|b, a| a.id == b.id);
        Merged { messages, index }
    })
}

/// The part text of `id` in `language`, if a part defines the id.
pub(super) fn translation(language: Language, id: &str) -> Option<&'static str> {
    let index = &merged().index;
    index
        .binary_search_by(|entry| entry.id.cmp(id))
        .ok()
        .and_then(|at| index.get(at))
        .map(|entry| entry.text(language))
}

/// Number of part messages with a non-empty text in `language`.
pub(super) fn translated_count(language: Language) -> usize {
    merged()
        .index
        .iter()
        .filter(|entry| !entry.text(language).trim().is_empty())
        .count()
}

#[cfg(test)]
mod tests;
