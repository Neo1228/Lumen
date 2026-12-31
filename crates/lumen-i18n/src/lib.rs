//! Localised message catalog for Lumen: stable ids, dependency-free formatting and locale-aware
//! numbers, dates and relative times.
//!
//! English is the source language and lives in the frozen catalog (`catalog.rs`). Every other
//! language is a sparse overlay in its own module (`lang_<code>.rs`) that falls back to English
//! per message. **New messages are not added to those frozen files**: they go, with all ten
//! translations, into the part of the area that shows them, `parts/<area>.rs` (see the `parts`
//! module and `docs/development/i18n.md`). The `language` module carries the
//! data-driven language facts (code, native name, plural rule, date/number format, direction,
//! coverage).
//!
//! This crate depends on no other Lumen crate, so editing application code does not rebuild the
//! catalog, and every crate can render messages (`tr`, `text_args`). Rendering covers plugin
//! language packs, per-OS key names, errors from lower crates ([`error_text`]) and
//! `Settings > Pane` references; system language detection and local time stay in
//! `lumen_state::i18n`, which re-exports everything here. The view keeps the current language in
//! [`set_current`] once per frame, and state code passes the language it resolved from its
//! preferences, so background work never picks up another instance's language.

mod catalog;
pub mod error_text;
mod format;
mod keys;
mod lang_de;
mod lang_es;
mod lang_fr;
mod lang_ja;
mod lang_ko;
mod lang_pt;
mod lang_ru;
mod lang_tr;
mod lang_zh;
mod lang_zh_hant;
mod language;
mod numbers;
mod packs;
mod parts;
mod plural;
mod pseudo;
#[cfg(test)]
mod tests;
mod tr;

use std::{collections::HashMap, sync::LazyLock};

pub use catalog::{Message, catalog, lookup};
pub use format::{Arg, FormatError, argument_names, attach_particle, plural_selectors, render};
pub use keys::{DesktopOs, localize_keys};
pub use language::{
    ClockStyle, Direction, Language, LanguageSpec, LocaleCoverage, SHIPPED_MIN_PERCENT, coverage,
    current, normalize_tag, set_current, template_for,
};
pub use numbers::{
    format_clock, format_date, format_datetime_at, format_float, format_number, format_time,
    message_time_with, relative_time_with,
};
pub use packs::{PackOverlay, set_packs};
pub use plural::PluralRule;
pub use pseudo::{PSEUDO_ENV, pseudolocalize};
pub use tr::{
    SETTINGS_PANES, count, message_time, relative_time, settings_path, text, text_args, tr,
    tr_args, tr_source, tr_with, try_text,
};

/// True when `id` names a catalog message.
pub fn has_message(id: &str) -> bool {
    lookup(id).is_some()
}

/// The stable id of the first catalog message whose English source equals `source`.
///
/// Every frame asks this for many labels, most of them not in the catalog, so the sources are
/// indexed once instead of walked per call.
pub fn id_for_source(source: &str) -> Option<&'static str> {
    static BY_SOURCE: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
        let mut index = HashMap::with_capacity(catalog().len());
        for message in catalog() {
            index.entry(message.source).or_insert(message.id);
        }
        index
    });
    BY_SOURCE.get(source).copied()
}

/// Wrap a thread body so messages it builds use the spawning thread's language.
pub fn inherit<T>(body: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let language = current();
    move || {
        set_current(language);
        body()
    }
}

/// Render any displayable value as an argument string.
///
/// State status messages often format a field, a path or a count for one placeholder; this keeps
/// that conversion in one place so call sites stay concise and allocation-correct.
pub fn display_arg(value: &impl std::fmt::Display) -> String {
    value.to_string()
}
