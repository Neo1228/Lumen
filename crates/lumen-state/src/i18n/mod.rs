//! Localisation: a message catalog with stable ids, dependency-free formatting and
//! locale-aware numbers, dates and relative times.
//!
//! English is the source language and lives in the catalog. Every other language is a sparse
//! overlay in its own module (`lang_<code>.rs`) that falls back to English per message. New
//! messages are not added to those frozen files: each owner adds them, with all ten translations,
//! to its own `parts/<owner>.rs` (see `docs/development/parallel-work.md`). The
//! `language` module carries the data-driven language facts (code, native name, plural rule,
//! date/number format, direction, coverage). The view keeps the current language in
//! [`set_current`] once per frame, and state code passes the language it resolved from its
//! preferences, so background work never picks up another instance's language.

mod catalog;
mod format;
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
mod parts;
mod plural;
#[cfg(test)]
mod status_lint;
#[cfg(test)]
mod tests;

pub use catalog::{Message, catalog, lookup};
pub use format::{Arg, FormatError, argument_names, attach_particle, plural_selectors, render};
#[cfg(test)]
pub(crate) use language::first_supported_quoted_tag;
pub(crate) use language::seed_os_language;
pub use language::{
    ClockStyle, Direction, Language, LanguageSpec, LocaleCoverage, SHIPPED_MIN_PERCENT, coverage,
    current, detect_system_language, normalize_tag, resolve, set_current, template_for,
};
pub use numbers::{
    format_clock, format_date, format_datetime, format_datetime_at, format_float, format_number,
    format_time, message_time, relative_time,
};
pub use plural::PluralRule;

/// True when `id` names a catalog message.
pub(crate) fn has_message(id: &str) -> bool {
    lookup(id).is_some()
}

/// The stable id of the first catalog message whose English source equals `source`.
pub fn id_for_source(source: &str) -> Option<&'static str> {
    catalog().iter().find(|m| m.source == source).map(|m| m.id)
}

/// The localized `Settings > Pane` of every `{settings_<slug>}` placeholder `template` holds.
/// A cross-reference is built from the pane's own title, so it cannot name a pane that is gone.
fn settings_paths(language: Language, template: &str) -> Vec<(String, String)> {
    if !template.contains("{settings_") {
        return Vec::new();
    }
    crate::settings::SettingsPane::ALL
        .into_iter()
        .map(|pane| (format!("settings_{}", pane.slug()), pane))
        .filter(|(name, _)| template.contains(&format!("{{{name}}}")))
        .map(|(name, pane)| (name, settings_path(language, pane)))
        .collect()
}

/// `Settings > Pane` as `language` writes it.
fn settings_path(language: Language, pane: crate::settings::SettingsPane) -> String {
    let title = id_for_source(pane.title())
        .and_then(lookup)
        .map_or(pane.title(), |message| message.template(language));
    let root = lookup("agents.settings").map_or("Settings", |message| message.template(language));
    format!("{root} > {title}")
}

/// The pane `text` sends the reader to as `Settings > Pane`, in the interface language or in
/// English (lower layers write English). The longest path wins; the operating system's own
/// settings app is not ours.
pub fn referenced_pane(text: &str) -> Option<crate::settings::SettingsPane> {
    const SYSTEM: [&str; 5] = ["System ", "system ", "시스템 ", "系统", "系統"];
    if !text.contains(" > ") {
        return None;
    }
    [current(), Language::En]
        .into_iter()
        .flat_map(|language| {
            crate::settings::SettingsPane::ALL
                .into_iter()
                .map(move |pane| (settings_path(language, pane), pane))
        })
        .filter(|(path, _)| {
            text.match_indices(path.as_str()).any(|(at, _)| {
                let before = &text[..at];
                !SYSTEM.iter().any(|word| before.ends_with(word)) && !before.ends_with("システム")
            })
        })
        .max_by_key(|(path, _)| path.len())
        .map(|(_, pane)| pane)
}

/// The label of the button that opens `pane`.
pub fn open_pane_label(pane: crate::settings::SettingsPane) -> String {
    let name = tr_source(pane.title());
    tr_args("nav_flows.open_pane", &[("name", Arg::Str(&name))])
}

/// Render one catalog message in `language`.
pub fn try_text(
    language: Language,
    id: &str,
    args: &[(&str, Arg<'_>)],
) -> Result<String, FormatError> {
    let message =
        lookup(id).ok_or_else(|| FormatError::Malformed(format!("unknown message id {id}")))?;
    let causes: Vec<(usize, String)> = args
        .iter()
        .enumerate()
        .filter_map(|(at, (name, value))| match value {
            Arg::Str(raw)
                if matches!(
                    *name,
                    "err" | "error" | "reason" | "detail" | "why" | "io" | "e" | "said" | "message"
                ) =>
            {
                Some((at, crate::error_text::localize_in(language, raw)))
            }
            _ => None,
        })
        .collect();
    let fill = |template: &str| {
        let paths = settings_paths(language, template);
        let mut all = args.to_vec();
        for (at, cause) in &causes {
            if let Some((_, value)) = all.get_mut(*at) {
                *value = Arg::Str(cause);
            }
        }
        all.extend(
            paths
                .iter()
                .map(|(name, path)| (name.as_str(), Arg::Str(path))),
        );
        // Key names in the built-in text are Mac ones; arguments are left as given.
        let template = crate::os_ui::localize_keys(template, crate::os_ui::DesktopOs::current());
        render(language, &template, &all)
    };
    // A plugin's language pack overlays the built-in text of its language.
    if let Some(template) = crate::plugin_language::lookup(language.code(), id)
        && let Ok(text) = fill(&template)
    {
        return Ok(text);
    }
    fill(message.template(language))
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

/// Wrap a thread body so messages it builds use the spawning thread's language.
pub(crate) fn inherit<T>(body: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let language = current();
    move || {
        set_current(language);
        body()
    }
}

/// Render any displayable value as an argument string.
///
/// Render one catalog message in the current language, filling each named placeholder with the
/// display form of its value, so paths, names and counts read exactly as the caller prints them.
pub fn tr_with(id: &str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    let values: Vec<String> = args.iter().map(|(_, value)| value.to_string()).collect();
    let args: Vec<(&str, Arg<'_>)> = args
        .iter()
        .zip(&values)
        .map(|((name, _), value)| (*name, Arg::Str(value)))
        .collect();
    tr_args(id, &args)
}

/// State status messages often format a field, a path or a count for one placeholder; this keeps
/// that conversion in one place so call sites stay concise and allocation-correct.
pub fn display_arg(value: &impl std::fmt::Display) -> String {
    value.to_string()
}

/// Render the catalog message whose English source equals `source`, or return it unchanged.
///
/// This bridges stable English strings produced by helpers and enums that are not yet keyed by
/// catalog id; the catalog still owns the translated wording.
pub fn tr_source(source: &str) -> String {
    let Some(id) = id_for_source(source) else {
        return source.to_owned();
    };
    // A source that shows braces to the reader (`{user}`) keeps them in every language.
    let names = argument_names(source).unwrap_or_default();
    let shown: Vec<String> = names.iter().map(|name| format!("{{{name}}}")).collect();
    let args: Vec<(&str, Arg<'_>)> = names
        .iter()
        .zip(&shown)
        .map(|(name, text)| (name.as_str(), Arg::Str(text)))
        .collect();
    tr_args(id, &args)
}

/// A short count phrase: `n` plus the plural-named source entry (`one_id` when the language's
/// CLDR rule selects `one`, else `many_id`).
pub fn count(language: Language, n: usize, one_id: &str, many_id: &str) -> String {
    let count = i64::try_from(n).unwrap_or(i64::MAX);
    let id = if language.plural_rule().category(count) == "one" {
        one_id
    } else {
        many_id
    };
    text_args(language, id, &[("n", Arg::Usize(n))])
}
