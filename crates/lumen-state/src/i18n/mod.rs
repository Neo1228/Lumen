//! Localisation for application state: the `lumen-i18n` catalog and rendering, plus the parts
//! that need state (opening a referenced settings pane, local time and the system language).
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
                .map(move |pane| (settings_path(language, pane.title()), pane))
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
