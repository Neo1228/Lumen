//! Central tooltip content registry. All key -> label/rich-tooltip lookups go through
//! `TooltipSpec` here; `overlays::tooltip_overlay` remains the single renderer.
#![allow(
    dead_code,
    clippy::type_complexity,
    reason = "shared design-system APIs adopted across migration waves"
)]

use crate::state::PickerKind;
use crate::state::i18n::Arg;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;

/// Resolved tooltip content for one hovered element key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::view) struct TooltipSpec {
    pub key: String,
    /// Plain label shown in the compact dark tooltip.
    pub label: Option<String>,
    /// Rich `(heading, body)` tooltip (wins over the plain label when present).
    pub rich: Option<(String, String)>,
}

impl TooltipSpec {
    pub(in crate::view) fn is_empty(&self) -> bool {
        self.label.is_none() && self.rich.is_none()
    }
}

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
            .map(|entry| format!("{} — {}", entry.label, entry.detail)),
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
            crate::view::i18n::tr("Paused")
        } else {
            "Listening / Idle".to_owned()
        };
        let agent = if bot.agent.model.is_empty() {
            crate::view::i18n::tr("Default agent")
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
            crate::view::i18n::tr("Open"),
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
        return Some((session.title.clone(), body));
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
    if let Some(label) = crate::view::composer_chrome::tooltip(state, key) {
        return Some(label);
    }
    if key.starts_with("scm.") || key.starts_with("inspector.tab.") {
        return crate::view::inspector::source_control::tooltip(state, key);
    }
    if key.contains("tasks.item.") || key.contains("pr.check.") || key.contains("checks.item.") {
        return crate::view::forge_pages::row_tooltip(state, key);
    }
    crate::view::overlays::tooltip_static_label(state, key)
}

/// Full tooltip registry lookup: rich content and/or plain label for `key`.
pub(in crate::view) fn lookup(state: &State, key: &str) -> Option<TooltipSpec> {
    let rich = rich(state, key);
    let label = label(state, key);
    let spec = TooltipSpec {
        key: key.to_owned(),
        label,
        rich,
    };
    (!spec.is_empty()).then_some(spec)
}
