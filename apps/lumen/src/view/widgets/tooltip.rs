//! Central tooltip content registry. All key -> label/rich-tooltip lookups go through
//! `TooltipSpec` here; `overlays::tooltip_overlay` remains the single renderer.
#![allow(clippy::type_complexity, reason = "boxed press handlers")]

use crate::state::PickerKind;
use crate::state::i18n::Arg;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;

fn picker_row_tooltip(state: &State, key: &str) -> Option<String> {
    let rest = key
        .strip_prefix("quick.")
        .or_else(|| key.strip_prefix("jump."))?;
    let index = rest.parse::<usize>().ok()?;
    match state.picker().kind {
        PickerKind::Quick => state.picker().quick_results.get(index).cloned(),
        PickerKind::Jump => state
            .picker()
            .jump_results
            .get(index)
            // The row already names the entry; the tooltip reads its second line whole.
            .map(|entry| {
                if entry.detail.is_empty() {
                    entry.label.clone()
                } else {
                    entry.detail.clone()
                }
            }),
        _ => None,
    }
}

/// Rich tooltips (file rows and session rows) with heading and body.
pub(in crate::view) fn rich(state: &State, key: &str) -> Option<(String, String)> {
    if let Some(path) = key
        .strip_prefix("file.")
        .or_else(|| key.strip_prefix("dir."))
    {
        let name = path.rsplit('/').next().unwrap_or(path);
        let parent = path
            .strip_suffix(name)
            .unwrap_or("")
            .trim_end_matches('/')
            .to_owned();
        let body = if parent.is_empty() {
            path.to_owned()
        } else {
            tr_args(
                "overlays.tooltip_in_folder",
                &[("path", Arg::Str(path)), ("folder", Arg::Str(&parent))],
            )
        };
        return Some((name.to_owned(), body));
    }
    if let Some(id) = key.strip_prefix("sidebar.bot.") {
        let bot = state.bots_list().iter().find(|bot| bot.id == id)?;
        let status = if bot.paused {
            crate::state::i18n::tr_source("Paused")
        } else {
            crate::state::i18n::tr_source("Listening / Idle")
        };
        let agent = if bot.agent.model.is_empty() {
            crate::state::i18n::tr_source("Default agent")
        } else {
            bot.agent.model.clone()
        };
        let purpose = if bot.instructions.trim().is_empty() {
            String::new()
        } else {
            format!("\n{}", bot.instructions.trim())
        };
        let body = format!(
            "{} · {} · {}{}\n{}: {} · {}: {}",
            status,
            crate::view::i18n::tr("settings_a.bot_sidebar.hover_agent"),
            agent,
            purpose,
            crate::view::i18n::tr("settings_a.bot_sidebar.hover_host"),
            crate::view::i18n::tr("settings_a.bot_new.host_this"),
            crate::view::i18n::tr("settings_a.bot_sidebar.hover_open"),
            crate::state::i18n::tr_source("Open"),
        );
        return Some((bot.name.clone(), body));
    }
    if let Some(index) = key
        .strip_prefix("session.")
        .and_then(|rest| rest.parse::<usize>().ok())
        && let Some(session) = state.sessions().get(index)
    {
        let body = tr_args(
            "a11y_i18n.plural.overlays.tooltip_session_detail",
            &[("messages", Arg::Usize(session.messages.len()))],
        );
        return Some((State::display_session_title(&session.title), body));
    }
    None
}

/// Plain tooltip label for `key`, consulting every feature provider in one place.
pub(in crate::view) fn label(state: &State, key: &str) -> Option<String> {
    if let Some(label) = crate::view::shell::tooltip::label(state, key) {
        return Some(label);
    }
    if let Some(label) = crate::view::chat::tooltip::label(state, key) {
        return Some(label);
    }
    if let Some(label) = picker_row_tooltip(state, key) {
        return Some(label);
    }
    if let Some(label) = crate::view::terminal::toolbar_tooltip(key) {
        return Some(label);
    }
    if let Some(label) = crate::view::composer_chrome::tooltip(state, key) {
        return Some(label);
    }
    if key.contains("|author.") {
        return crate::view::inspector::diff_author_tooltip(key);
    }
    if key.starts_with("scm.") || key.starts_with("inspector.tab.") {
        return crate::view::inspector::source_control::tooltip(state, key);
    }
    if key.contains("tasks.item.") || key.contains("pr.check.") || key.contains("checks.item.") {
        return crate::view::forge_pages::row_tooltip(state, key);
    }
    crate::view::overlays::tooltip_static_label(state, key)
}
