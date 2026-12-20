//! Localisation: a message catalog with stable ids, dependency-free formatting and
//! locale-aware numbers, dates and relative times.
//!
//! English is the source language and every catalog entry carries its Korean translation. The
//! language setting (`Lang`) can follow the system locale or pick English or Korean; the
//! resolved [`Language`] drives the catalog and formatters. The view keeps the current language
//! in [`set_current`] once per frame, and state code passes the language it resolved from its
//! preferences, so background work never picks up another instance's language.

mod catalog;
mod format;
mod numbers;
#[cfg(test)]
mod status_lint;
#[cfg(test)]
mod tests;

pub use catalog::{CATALOG, Message, lookup};
pub use format::{Arg, FormatError, argument_names, attach_particle, render};
pub use numbers::{
    format_date, format_datetime, format_float, format_number, format_time, message_time,
    relative_time,
};

use std::cell::Cell;

use crate::Lang;

/// A resolved interface language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Language {
    /// English (the source language).
    #[default]
    En,
    /// Korean.
    Ko,
}

impl Language {
    /// Every resolved language.
    pub const ALL: [Self; 2] = [Self::En, Self::Ko];

    /// The BCP 47 language subtag.
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ko => "ko",
        }
    }

    /// The language written in itself.
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Ko => "한국어",
        }
    }

    /// Resolve a locale tag such as `ko_KR.UTF-8` or `en-US`.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let primary = tag
            .split(['.', '@'])
            .next()
            .unwrap_or(tag)
            .split(['_', '-'])
            .next()
            .unwrap_or(tag)
            .trim()
            .to_ascii_lowercase();
        match primary.as_str() {
            "ko" => Some(Self::Ko),
            "en" => Some(Self::En),
            _ => None,
        }
    }
}

/// Resolve a language preference against the current process environment.
pub fn resolve(lang: Lang) -> Language {
    match lang {
        Lang::System => detect_system_language(),
        Lang::En => Language::En,
        Lang::Ko => Language::Ko,
    }
}

/// The locale the process runs under: `LC_ALL`, `LC_MESSAGES`, `LANG`, then the first entry of
/// `LANGUAGE`; unknown tags fall back to English.
pub fn detect_system_language() -> Language {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(value) = std::env::var(key) {
            let tag = value.split(':').next().unwrap_or(value.as_str());
            if let Some(language) = Language::from_tag(tag) {
                return language;
            }
        }
    }
    Language::En
}

thread_local! {
    static CURRENT: Cell<Language> = const { Cell::new(Language::En) };
}

/// Set the language [`tr`] and [`tr_args`] use on this thread.
pub fn set_current(language: Language) {
    CURRENT.with(|cell| cell.set(language));
}

/// The language [`tr`] and [`tr_args`] use on this thread.
pub fn current() -> Language {
    CURRENT.with(Cell::get)
}

/// True when `id` names a catalog message.
pub(crate) fn has_message(id: &str) -> bool {
    lookup(id).is_some()
}

/// The stable id of the first catalog message whose English source equals `source`.
pub fn id_for_source(source: &str) -> Option<&'static str> {
    CATALOG.iter().find(|m| m.source == source).map(|m| m.id)
}

/// Render one catalog message in `language`.
pub fn try_text(
    language: Language,
    id: &str,
    args: &[(&str, Arg<'_>)],
) -> Result<String, FormatError> {
    let message =
        lookup(id).ok_or_else(|| FormatError::Malformed(format!("unknown message id {id}")))?;
    // A plugin's language pack overlays the built-in text of its language.
    if let Some(template) = crate::plugin_language::lookup(language.code(), id)
        && let Ok(text) = render(language, &template, args)
    {
        return Ok(text);
    }
    render(language, message.template(language), args)
}

/// Render one catalog message in `language`, falling back to its id if the catalog or the
/// arguments are wrong (the catalog test catches both before release).
pub fn text_args(language: Language, id: &str, args: &[(&str, Arg<'_>)]) -> String {
    try_text(language, id, args).unwrap_or_else(|_| lookup(id).map_or(id, |m| m.source).to_owned())
}

/// Render one catalog message without arguments.
pub fn text(language: Language, id: &str) -> String {
    text_args(language, id, &[])
}

/// Render one catalog message in the thread's current language.
pub fn tr_args(id: &str, args: &[(&str, Arg<'_>)]) -> String {
    text_args(current(), id, args)
}

/// Render one catalog message without arguments in the thread's current language.
pub fn tr(id: &str) -> String {
    tr_args(id, &[])
}

/// Render any displayable value as an argument string.
///
/// State status messages often format a field, a path or a count for one placeholder; this keeps
/// that conversion in one place so call sites stay concise and allocation-correct.
pub fn display_arg(value: &impl std::fmt::Display) -> String {
    value.to_string()
}

/// Render the catalog message whose English source equals `source`, or return it unchanged.
///
/// This bridges stable English strings produced by helpers and enums that are not yet keyed by
/// catalog id; the catalog still owns the Korean wording.
pub fn tr_source(source: &str) -> String {
    id_for_source(source).map_or_else(|| source.to_owned(), tr)
}

/// A short count phrase: `n` plus the plural-named source entry (`one`/`many` English, Korean
/// counter in the entry's `count` template).
pub fn count(language: Language, n: usize, one_id: &str, many_id: &str) -> String {
    let id = if n == 1 { one_id } else { many_id };
    text_args(language, id, &[("n", Arg::Usize(n))])
}
