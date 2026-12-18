//! Extensions section of the Settings page: plugin, automation and project rows.

use crate::view::prelude::*;
use crate::view::settings::i18n::{count, tr};
use crate::view::settings::metrics::{DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{anchor_first_row, settings_group_marker, settings_info_row};
use crate::view::text::fit_text;
use crate::view::theme::{FS_LABEL, dim, fg_body, green};
use crate::view::widgets::small_button;

/// Plugin rows.
pub(in crate::view) fn plugins_rows(state: &State, content_w: f32, kp: &str) -> Vec<El> {
    let mut rows = vec![settings_group_marker("Plugins")];
    rows.extend(plugin_list_rows(state, content_w, kp));
    anchor_first_row(state, kp, "plugins", rows)
}

/// Automation rows.
pub(in crate::view) fn automations_rows(state: &State, content_w: f32, kp: &str) -> Vec<El> {
    let mut rows = vec![settings_group_marker("Automations")];
    rows.extend(automation_list_rows(state, content_w, kp));
    anchor_first_row(state, kp, "automations", rows)
}

/// Project rows.
pub(in crate::view) fn projects_rows(state: &State, content_w: f32, kp: &str) -> Vec<El> {
    let mut rows = vec![settings_group_marker("Projects")];
    rows.extend(project_list_rows(state, content_w, kp));
    anchor_first_row(state, kp, "projects", rows)
}

/// A 44px list row with its trailing controls (`gap-1.5`, 20px side inset).
fn extension_row() -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(44.0))
        .align(Align::Center)
        .gap(6.0)
        .padding(Edges::xy(20.0, 0.0))
}

/// The growing 14px title of an extension row, clipped to `budget` px.
fn extension_title(text: &str, budget: f32) -> El {
    El::text(
        fit_text(text, TITLE_FS_PX, budget, false),
        TITLE_FS_PX,
        fg_body(),
    )
    .size(Size::Grow(1.0), Size::Fixed(TITLE_LINE_H_PX))
}

/// The faint line shown when a list is empty.
fn extension_empty(message: &str, content_w: f32) -> El {
    El::text(
        fit_text(&tr(message), FS_LABEL, (content_w - 32.0).max(120.0), false),
        FS_LABEL,
        dim(),
    )
    .size(Size::Grow(1.0), Size::Fixed(44.0))
    .padding(Edges::xy(20.0, 0.0))
}

fn plugin_list_rows(state: &State, content_w: f32, key_prefix: &str) -> Vec<El> {
    let mut out = Vec::new();
    let enabled_plugins = state
        .extensions()
        .plugins
        .iter()
        .filter(|p| p.enabled && p.trusted)
        .count();
    out.push(settings_info_row(
        "Plugins",
        match crate::view::settings::i18n::lang() {
            crate::state::Language::En => format!(
                "{} discovered · {} active",
                state.extensions().plugins.len(),
                enabled_plugins
            ),
            crate::state::Language::Ko => format!(
                "{}개 발견 · {}개 사용 중",
                state.extensions().plugins.len(),
                enabled_plugins
            ),
        },
    ));
    for plugin in state.extensions().plugins {
        let id = plugin.id.clone();
        let id_trust = plugin.id.clone();
        let trust_label = if plugin.trusted { "Untrust" } else { "Trust" };
        let enable_label = if plugin.enabled { "Disable" } else { "Enable" };
        let trust_a11y = format!("{trust_label} plugin {}", plugin.id);
        let enable_a11y = format!("{enable_label} plugin {}", plugin.id);
        let status = if !plugin.trusted {
            "untrusted"
        } else if plugin.enabled {
            "active"
        } else {
            "disabled"
        };
        out.push(
            extension_row()
                .child(extension_title(
                    &format!("{} {}", plugin.id, plugin.manifest.version),
                    (content_w - 222.0).max(24.0),
                ))
                .child(
                    El::text(
                        tr(status).into_owned(),
                        FS_LABEL,
                        if status == "active" { green() } else { dim() },
                    )
                    .size(Size::Fixed(64.0), Size::Fixed(DESC_LINE_H_PX)),
                )
                .child(
                    small_button(
                        state,
                        &tr(trust_label),
                        &format!("{key_prefix}settings.plugin.trust.{id}"),
                        58.0,
                    )
                    .label(trust_a11y)
                    .on_press(move |s: &mut State| s.toggle_plugin_trusted(&id)),
                )
                .child(
                    small_button(
                        state,
                        &tr(enable_label),
                        &format!("{key_prefix}settings.plugin.toggle.{id_trust}"),
                        58.0,
                    )
                    .label(enable_a11y)
                    .on_press(move |s: &mut State| s.toggle_plugin_enabled(&id_trust)),
                ),
        );
    }
    if state.extensions().plugins.is_empty() {
        out.push(extension_empty("No plugins installed yet", content_w));
    }
    out
}

fn automation_list_rows(state: &State, content_w: f32, key_prefix: &str) -> Vec<El> {
    let mut out = Vec::new();
    out.push(settings_info_row("Automations", {
        let saved = state.extensions().automations.items.len();
        let on = state
            .extensions()
            .automations
            .items
            .iter()
            .filter(|item| item.enabled)
            .count();
        match crate::view::settings::i18n::lang() {
            crate::state::Language::En => format!("{saved} saved · {on} enabled"),
            crate::state::Language::Ko => format!("{saved}개 저장됨 · {on}개 사용 중"),
        }
    }));
    for item in state.extensions().automations.items.iter() {
        let id_toggle = item.id.clone();
        let id_run = item.id.clone();
        let id_remove = item.id.clone();
        let toggle_label = if item.enabled { "Disable" } else { "Enable" };
        let toggle_a11y = format!("{toggle_label} automation {}", item.name);
        let run_a11y = format!("Run automation {}", item.name);
        let remove_a11y = format!("Remove automation {}", item.name);
        out.push(
            extension_row()
                .child(extension_title(
                    &format!("{} · {}", item.name, item.schedule),
                    (content_w - 200.0).max(24.0),
                ))
                .child(
                    small_button(
                        state,
                        &tr(toggle_label),
                        &format!("{key_prefix}settings.auto.toggle.{id_toggle}"),
                        58.0,
                    )
                    .label(toggle_a11y)
                    .on_press(move |s: &mut State| s.toggle_automation_enabled(&id_toggle)),
                )
                .child(
                    small_button(
                        state,
                        &tr("Run"),
                        &format!("{key_prefix}settings.auto.run.{id_run}"),
                        42.0,
                    )
                    .label(run_a11y)
                    .on_press(move |s: &mut State| s.run_automation_now(&id_run)),
                )
                .child(
                    small_button(
                        state,
                        &tr("Remove"),
                        &format!("{key_prefix}settings.auto.remove.{id_remove}"),
                        58.0,
                    )
                    .label(remove_a11y)
                    .on_press(move |s: &mut State| s.remove_automation(&id_remove)),
                ),
        );
    }
    if state.extensions().automations.items.is_empty() {
        out.push(extension_empty("No automations yet", content_w));
    }
    out
}

fn project_list_rows(state: &State, content_w: f32, key_prefix: &str) -> Vec<El> {
    let mut out = Vec::new();
    out.push(settings_info_row(
        "Projects",
        count(
            state.extensions().projects.projects.len(),
            "registered",
            "registered",
            "개 등록됨",
        ),
    ));
    for project in state.extensions().projects.projects.iter() {
        let id = project.id.clone();
        let active = state.extensions().projects.active.as_deref() == Some(project.id.as_str());
        out.push(
            extension_row()
                .child(extension_title(
                    &format!(
                        "{} · {} repo{}",
                        project.name,
                        project.members.len(),
                        if project.members.len() == 1 { "" } else { "s" }
                    ),
                    (content_w - 88.0).max(24.0),
                ))
                .child(
                    small_button(
                        state,
                        &tr(if active { "Active" } else { "Use" }),
                        &format!("{key_prefix}settings.project.use.{id}"),
                        58.0,
                    )
                    .label(if active {
                        format!("Active project: {}", project.name)
                    } else {
                        format!("Use project: {}", project.name)
                    })
                    .on_press(move |s: &mut State| s.activate_project(&id)),
                ),
        );
    }
    if state.extensions().projects.projects.is_empty() {
        out.push(extension_empty("No multi-repo projects yet", content_w));
    }
    out
}
