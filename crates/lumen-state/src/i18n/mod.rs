//! Localisation for application state: the `lumen-i18n` catalog plus the parts of rendering that
//! need state (`Settings > Pane` references, plugin language packs, per-OS key names, errors from
//! lower crates, local time and the system language).
//!
//! New messages go to `crates/lumen-i18n/src/parts/<owner>.rs`, not here. Everything `lumen-i18n`
//! exports is re-exported, so callers keep using `i18n::` paths.

mod detect;
#[cfg(test)]
mod status_lint;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use detect::first_supported_quoted_tag;
pub(crate) use detect::seed_os_language;
pub use detect::{detect_system_language, preference, resolve};
pub use lumen_i18n::*;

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

/// A date and clock time in the language's convention, in the viewer's local time zone and
/// clock style (`Dec 19, 2026 · 2:05 PM`, `2026년 12월 19일 오후 2:05`, `19. Dez. 2026 · 14:05`).
pub fn format_datetime(language: Language, unix_secs: i64) -> String {
    format_datetime_at(
        language,
        unix_secs,
        // The offset of that day, so a date across a DST change keeps its own clock time.
        crate::notify::local_utc_offset_minutes_at(unix_secs),
    )
}

/// The time under a chat message: today's clock time, `Yesterday <time>` for the day before,
/// else the short date with the time (the year too when it is not the current one). `then_local`
/// and `now_local` are Unix seconds already shifted into the viewer's time zone.
pub fn message_time(language: Language, then_local: i64, now_local: i64) -> String {
    message_time_with(language, then_local, now_local, |id, args| {
        text_args(language, id, args)
    })
}

/// A relative time between `then_secs` and `now_secs` in the largest fitting unit.
pub fn relative_time(language: Language, then_secs: i64, now_secs: i64) -> String {
    relative_time_with(then_secs, now_secs, |id, args| {
        text_args(language, id, args)
    })
}
