//! Per-owner message fragments, merged with the base catalog when the catalog is first read.
//!
//! The base catalog (`catalog.rs`) and the ten overlays (`lang_<code>.rs`) are frozen: they hold
//! every id that existed when the parallel-work layout was introduced and nobody edits them
//! any more. A **new** message goes into exactly one part file, `parts/<owner>.rs`, owned by the
//! agent that adds it. One entry carries the English source and all ten translations, so a
//! message is never half-translated and two owners never touch the same lines:
//!
//! ```ignore
//! msg!("sidebar_home.rail.pin_tip",
//!     en: "Pin to the rail", ko: "레일에 고정", zh: "固定到侧栏", zh_hant: "固定到側欄",
//!     ja: "レールに固定", es: "Fijar en la barra", fr: "Épingler à la barre",
//!     pt: "Fixar na barra", ru: "Закрепить на панели", tr: "Çubuğa sabitle",
//!     de: "An Leiste anheften"),
//! ```
//!
//! Rules (enforced by the `i18n::` tests): entries are sorted by id inside a part, an id is
//! unique across the base catalog and every part, every locale text is non-empty, placeholder
//! names match the English source in every locale, and no text holds a literal escape.
//! Use the owner's id prefix (`<owner>.<area>.<name>`) so ids never collide by accident.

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
#[allow(
    unused_macros,
    reason = "a part file uses it once its owner adds a message; the tests always do"
)]
macro_rules! msg {
    ($id:literal,
     en: $en:literal, ko: $ko:literal, zh: $zh:literal, zh_hant: $zh_hant:literal,
     ja: $ja:literal, es: $es:literal, fr: $fr:literal, pt: $pt:literal,
     ru: $ru:literal, tr: $tr:literal, de: $de:literal $(,)?) => {
        $crate::i18n::parts::PartMessage {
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
#[allow(unused_imports, reason = "re-exported for the part files")]
pub(super) use msg;

mod a11y_i18n;
mod automation_dash;
mod chat_agents;
mod editor_files;
mod errors;
mod fixup;
mod git;
mod korean;
mod motion;
mod nav_flows;
mod perf;
mod pixel;
mod platform_cli;
mod portable;
mod settings_a;
mod settings_b;
mod shake;
mod sidebar_home;
mod state_fix;
mod surfaces;
mod terminal_browser;
mod ui_polish;
mod visual_fix;

/// Every part, in owner order. The registry itself never changes: a new owner file is added here
/// once, by the Fixup owner.
pub(super) const PARTS: &[(&str, &[PartMessage])] = &[
    ("SidebarHome", sidebar_home::MESSAGES),
    ("ChatAgents", chat_agents::MESSAGES),
    ("SettingsA", settings_a::MESSAGES),
    ("SettingsB", settings_b::MESSAGES),
    ("EditorFiles", editor_files::MESSAGES),
    ("Git", git::MESSAGES),
    ("TerminalBrowser", terminal_browser::MESSAGES),
    ("PlatformCli", platform_cli::MESSAGES),
    ("A11yI18n", a11y_i18n::MESSAGES),
    ("Pixel", pixel::MESSAGES),
    ("Motion", motion::MESSAGES),
    ("Fixup", fixup::MESSAGES),
    ("AutomationDash", automation_dash::MESSAGES),
    ("NavAndFlows", nav_flows::MESSAGES),
    ("VisualFix", visual_fix::MESSAGES),
    ("Korean", korean::MESSAGES),
    ("ErrorL10n", errors::MESSAGES),
    ("StateFix", state_fix::MESSAGES),
    ("Shake", shake::MESSAGES),
    ("Portable", portable::MESSAGES),
    ("Surfaces", surfaces::MESSAGES),
    ("UiPolish", ui_polish::MESSAGES),
    ("Perf", perf::MESSAGES),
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
