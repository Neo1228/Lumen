//! Rendering a catalog message for the reader: the thread's current language, plugin language
//! packs, translated causes, per-OS key names and `Settings > Pane` references.

use crate::error_text::localize_in;
use crate::{
    Arg, DesktopOs, FormatError, Language, argument_names, current, id_for_source, localize_keys,
    lookup, message_time_with, packs, relative_time_with, render,
};

/// The `(slug, English title)` of every settings pane, in the order of the app's `SettingsPane`,
/// which reads its own slug and title from here.
pub const SETTINGS_PANES: [(&str, &str); 25] = [
    ("general", "General"),
    ("appearance", "Appearance"),
    ("notifications", "Notifications"),
    ("shortcuts", "Keyboard shortcuts"),
    ("privacy", "Privacy & security"),
    ("sharing", "Sharing"),
    ("usage", "Usage & history"),
    ("agent", "Agents"),
    ("voice", "Voice & dictation"),
    ("orchestration", "Orchestration"),
    ("accounts", "AI Accounts"),
    ("bots", "Bots"),
    ("projects", "Workspaces"),
    ("repository", "Repository"),
    ("git", "Git & source control"),
    ("editor", "Editor"),
    ("terminal", "Terminal"),
    ("integrations", "Integrations"),
    ("mcp", "MCP servers"),
    ("plugins", "Plugins"),
    ("browser", "Browser & computer use"),
    ("remote", "SSH hosts"),
    ("mobile", "Mobile"),
    ("advanced", "Advanced"),
    ("about", "About"),
];

/// The localized `Settings > Pane` of every `{settings_<slug>}` placeholder `template` holds.
/// A cross-reference is built from the pane's own title, so it cannot name a pane that is gone.
fn settings_paths(language: Language, template: &str) -> Vec<(String, String)> {
    if !template.contains("{settings_") {
        return Vec::new();
    }
    SETTINGS_PANES
        .iter()
        .map(|(slug, title)| (format!("settings_{slug}"), *title))
        .filter(|(name, _)| template.contains(&format!("{{{name}}}")))
        .map(|(name, title)| (name, settings_path(language, title)))
        .collect()
}

/// `Settings > Pane` as `language` writes it, for the pane with the English `title`.
#[must_use]
pub fn settings_path(language: Language, title: &str) -> String {
    let title = id_for_source(title)
        .and_then(lookup)
        .map_or(title, |message| message.template(language));
    let root = lookup("agents.settings").map_or("Settings", |message| message.template(language));
    format!("{root} > {title}")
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
                Some((at, localize_in(language, raw)))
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
        let template = localize_keys(template, DesktopOs::current());
        render(language, &template, &all)
    };
    // A plugin's language pack overlays the built-in text of its language.
    if let Some(template) = packs::lookup(language.code(), id)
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
