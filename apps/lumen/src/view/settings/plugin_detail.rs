//! The expanded plugin in Settings → Plugins: execution profile, permissions and consent, what the
//! plugin adds, its settings (a declarative form drawn natively), activity, process state, update and
//! remove. Plus the install row at the top of the pane.

use crate::state::i18n::Arg;
use crate::state::{DetailSettingKind, GalleryAction, PluginDetail, SettingsField, State};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{outline_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, settings_action_row, settings_group_marker_desc, settings_info_row,
};
use crate::view::text::{text_width_px, text_width_px_weight};
use crate::view::widgets::small_button;

fn button_w(label: &str) -> f32 {
    (text_width_px(label, 12.0, false) + 24.0).ceil().max(58.0)
}

/// Width of a `size="sm"` outline button: 14px medium label plus `px-3` on both sides.
fn outline_w(label: &str) -> f32 {
    (text_width_px_weight(label, 14.0, lumen_framework::FontWeight::Medium) + 26.0)
        .ceil()
        .max(84.0)
}

/// The catalog gallery under the installed list: one row per plugin a catalog offers, with the
/// provenance line and an Install / Update button, and a line per catalog with how it loaded.
pub(in crate::view) fn gallery_rows(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    query: &str,
) -> Vec<El> {
    let gallery = state.plugin_gallery(query);
    let mut rows = vec![settings_group_marker_desc(
        "plugins.gallery.title",
        "plugins.gallery.desc",
    )];
    let refresh_label = tr("plugins.gallery.refresh");
    let refresh = outline_button(
        state,
        &refresh_label,
        &format!("{kp}settings.plugins.catalog.refresh"),
        outline_w(&refresh_label).max(120.0),
    )
    .on_press(|s: &mut State| s.plugin_catalog_refresh());
    if gallery.sources.is_empty() {
        // Only what ships with Lumen is listed; say how to add more.
        rows.push(settings_info_row(
            "plugins.gallery.empty_title",
            tr("plugins.gallery.empty_hint"),
        ));
    } else {
        rows.push(settings_action_row(
            cols,
            &if gallery.loading {
                tr("plugins.gallery.loading")
            } else {
                tr_args(
                    "plugins.gallery.source_count",
                    &[("n", Arg::Usize(gallery.sources.len()))],
                )
            },
            "",
            vec![refresh],
        ));
    }
    for source in &gallery.sources {
        let text = match (&source.trust, &source.error) {
            (_, Some(error)) => tr_args(
                "plugins.gallery.source_error",
                &[
                    ("name", Arg::Str(&source.name)),
                    ("error", Arg::Str(&crate::state::localized_error(error))),
                ],
            ),
            (Some(trust), None) => tr_args(
                "a11y_i18n.plural.plugins.gallery.source",
                &[
                    ("name", Arg::Str(&source.name)),
                    ("trust", Arg::Str(&trust_text(trust))),
                    ("count", Arg::Usize(source.plugins)),
                ],
            ),
            (None, None) => tr_args(
                "plugins.gallery.source_pending",
                &[("name", Arg::Str(&source.name))],
            ),
        };
        rows.push(crate::view::settings::fields::muted_line(
            text,
            cols.content_w - 40.0,
        ));
    }
    if gallery.rows.is_empty() && !gallery.loading {
        rows.push(settings_info_row("plugins.gallery.no_match", String::new()));
    }
    for entry in &gallery.rows {
        let label = match entry.action {
            GalleryAction::Install => tr("plugins.gallery.install"),
            GalleryAction::Update => tr("plugins.gallery.update"),
            GalleryAction::Installed => tr("plugins.gallery.installed"),
            GalleryAction::Installing => tr("plugins.gallery.installing"),
        };
        let button_key = format!(
            "{kp}settings.plugins.catalog.{}.{}",
            entry.catalog, entry.id
        );
        let mut button = small_button(state, &label, &button_key, button_w(&label).max(84.0));
        if matches!(entry.action, GalleryAction::Install | GalleryAction::Update) {
            let (catalog, id) = (entry.catalog.clone(), entry.id.clone());
            button = button.on_press(move |s: &mut State| s.plugin_catalog_install(&catalog, &id));
        }
        // What ships with Lumen is named in the user's language.
        let (name, description) = if entry.trust == "bundled" {
            let id = entry.id.replace('-', "_");
            (
                tr(&format!("plugins.bundled.{id}.name")),
                tr(&format!("plugins.bundled.{id}.description")),
            )
        } else {
            (entry.name.clone(), entry.description.clone())
        };
        rows.push(settings_action_row(
            cols,
            &format!("{name} {}", entry.version),
            &description,
            vec![button],
        ));
        let permissions = if entry.capabilities.is_empty() {
            tr("plugins.gallery.no_permissions")
        } else {
            tr_args(
                "plugins.gallery.needs",
                &[("list", Arg::Str(&entry.capabilities.join(", ")))],
            )
        };
        rows.push(crate::view::settings::fields::muted_line(
            tr_args(
                "plugins.gallery.meta",
                &[
                    ("author", Arg::Str(&entry.author)),
                    ("catalog", Arg::Str(&entry.catalog)),
                    ("trust", Arg::Str(&trust_text(&entry.trust))),
                    ("permissions", Arg::Str(&permissions)),
                ],
            ),
            cols.content_w - 40.0,
        ));
    }
    rows
}

/// How far a catalog is trusted, in words; the signing key's fingerprint means nothing here.
fn trust_text(trust: &str) -> String {
    if trust.starts_with("signed") {
        tr("shell_ux.plugins.signed")
    } else if trust == "bundled" {
        tr("plugins.gallery.bundled")
    } else if trust == "unsigned" {
        tr("shell_ux.plugins.unsigned")
    } else {
        trust.to_owned()
    }
}

fn key(kp: &str, id: &str, part: &str) -> String {
    format!("{kp}settings.plugin.{id}.{part}")
}

/// The detail rows of the expanded format-2 plugin `detail`.
pub(in crate::view) fn detail_rows(
    state: &State,
    cols: SettingsCols,
    detail: &PluginDetail,
    kp: &str,
) -> Vec<El> {
    let id = detail.id.clone();
    let mut rows = vec![settings_info_row(
        "plugins.detail.execution",
        detail.profile_line.clone(),
    )];
    if let Some(source) = &detail.source {
        rows.push(settings_info_row("plugins.detail.source", source.clone()));
    }
    // Permissions, then the consent action.
    if detail.capabilities.is_empty() {
        rows.push(settings_info_row(
            "plugins.detail.permissions",
            tr("plugins.detail.no_permissions"),
        ));
    }
    for capability in &detail.capabilities {
        let scope = if capability.scope.is_empty() {
            String::new()
        } else {
            format!(" [{}]", capability.scope)
        };
        let state_text = if capability.granted {
            tr("plugins.detail.allowed")
        } else {
            tr("plugins.detail.not_allowed")
        };
        let mark = if capability.sensitive { "! " } else { "" };
        rows.push(settings_info_row(
            &format!("{mark}{}", capability.title),
            format!("{}{scope} · {state_text}", capability.description),
        ));
    }
    let consent_id = id.clone();
    let (consent_label, consent_key) = if detail.trusted && !detail.stale {
        (tr("plugins.detail.withdraw"), "withdraw")
    } else {
        (tr("plugins.detail.review"), "review")
    };
    rows.push(settings_action_row(
        cols,
        "plugins.detail.permissions",
        "plugins.detail.permissions_desc",
        vec![
            small_button(
                state,
                &consent_label,
                &key(kp, &id, consent_key),
                button_w(&consent_label).max(120.0),
            )
            .on_press(move |s: &mut State| s.toggle_plugin_trusted(&consent_id)),
        ],
    ));
    if !detail.contributions.is_empty() {
        rows.push(settings_info_row(
            "plugins.detail.adds",
            detail.contributions.join(" · "),
        ));
    }
    for warning in &detail.warnings {
        rows.push(crate::view::settings::fields::muted_line(
            warning.clone(),
            cols.content_w - 40.0,
        ));
    }
    // Declared settings: switches, choices and text.
    for setting in &detail.settings {
        let (plugin, name) = (id.clone(), setting.key.clone());
        let editing = state
            .plugin_editing_setting()
            .is_some_and(|(p, k)| p == id && k == setting.key);
        let control = match (&setting.kind, editing) {
            (_, true) => text_field(
                state,
                kp,
                SettingsField::PluginValue,
                "plugins.detail.empty_value",
                220.0,
            ),
            (DetailSettingKind::Switch(on), _) => {
                let label = if *on {
                    tr("plugins.detail.on")
                } else {
                    tr("plugins.detail.off")
                };
                small_button(
                    state,
                    &label,
                    &key(kp, &id, &format!("setting.{}", setting.key)),
                    64.0,
                )
                .on_press(move |s: &mut State| s.cycle_plugin_setting(&plugin, &name))
            }
            (DetailSettingKind::Choice(label), _) => small_button(
                state,
                label,
                &key(kp, &id, &format!("setting.{}", setting.key)),
                button_w(label).max(96.0),
            )
            .on_press(move |s: &mut State| s.cycle_plugin_setting(&plugin, &name)),
            (DetailSettingKind::Text(value), _) => small_button(
                state,
                value,
                &key(kp, &id, &format!("setting.{}", setting.key)),
                button_w(value).clamp(96.0, 220.0),
            )
            .on_press(move |s: &mut State| s.begin_plugin_setting_edit(&plugin, &name)),
        };
        rows.push(settings_action_row(
            cols,
            &setting.title,
            &setting.description,
            vec![control],
        ));
    }
    if let Some(process) = &detail.process {
        rows.push(settings_info_row("plugins.detail.process", process.clone()));
    }
    if !detail.surfaces.is_empty() {
        let controls: Vec<El> = detail
            .surfaces
            .iter()
            .map(|(surface, title)| {
                let label = tr_args("plugins.detail.open", &[("title", Arg::Str(title))]);
                let target = surface.clone();
                small_button(
                    state,
                    &label,
                    &key(kp, &id, &format!("open.{}", surface.id)),
                    button_w(&label),
                )
                .on_press(move |s: &mut State| {
                    s.open_plugin_surface(&target.plugin, target.page, &target.id)
                })
            })
            .collect();
        rows.push(settings_action_row(
            cols,
            "plugins.detail.open_panels",
            "",
            controls,
        ));
    }
    let activity = if detail.activity.is_empty() {
        tr("plugins.detail.no_activity")
    } else {
        detail.activity.join("\n")
    };
    rows.push(settings_info_row(
        "plugins.detail.activity",
        format!("{}\n{activity}", tr("plugins.detail.activity_desc")),
    ));
    if detail.installed {
        let (check_id, update_id, remove_id) = (id.clone(), id.clone(), id.clone());
        let (check, update) = (
            tr("plugins.detail.check_updates"),
            tr("plugins.detail.update"),
        );
        let note = detail
            .update_note
            .clone()
            .unwrap_or_else(|| tr("plugins.detail.updates_desc"));
        rows.push(settings_action_row(
            cols,
            "plugins.detail.updates",
            &note,
            vec![
                small_button(
                    state,
                    &check,
                    &key(kp, &id, "check"),
                    button_w(&check).max(120.0),
                )
                .on_press(move |s: &mut State| s.check_plugin_update(&check_id)),
                small_button(state, &update, &key(kp, &id, "update"), button_w(&update))
                    .on_press(move |s: &mut State| s.update_plugin(&update_id)),
            ],
        ));
        let confirm = crate::state::Confirm::PluginRemove(remove_id.clone());
        let remove = if state.settings_ui().confirm_armed(&confirm) {
            tr("session.undo.confirm_again")
        } else {
            tr("plugins.detail.remove")
        };
        rows.push(settings_action_row(
            cols,
            "plugins.detail.remove",
            "plugins.detail.remove_desc",
            vec![
                small_button(state, &remove, &key(kp, &id, "remove"), button_w(&remove)).on_press(
                    move |s: &mut State| {
                        if s.settings_confirm(confirm.clone()) {
                            s.uninstall_plugin(&remove_id);
                        }
                    },
                ),
            ],
        ));
    }
    rows
}
