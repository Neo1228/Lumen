//! The expanded plugin in Settings → Plugins: execution profile, permissions and consent, what the
//! plugin adds, its settings (a declarative form drawn natively), activity, process state, update and
//! remove. Plus the install row at the top of the pane.

use crate::state::{
    DetailSettingKind, GalleryAction, GalleryRow, PluginDetail, SettingsField, State,
};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{outline_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, settings_action_row, settings_bare_group_marker_desc, settings_info_row,
};
use crate::view::text::{fit_text, text_width_px, text_width_px_weight, wrap_to_width};
use crate::view::theme::{
    ALPHA_SOFT, CONTROL, CONTROL_INNER, CONTROL_LARGE, FS_CAPTION, FS_EMPHASIS, FS_SMALL,
    LINE_H_SMALL, RADIUS_MD, RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_XS, dim, fg_text, muted, over,
};
use crate::view::widgets::controls::ConfirmButton;
use crate::view::widgets::small_button;
use crate::view::widgets::{fixed_label, fixed_label_semibold};
use lumen_i18n::Arg;

fn button_w(label: &str) -> f32 {
    (text_width_px(label, FS_SMALL, false) + 24.0)
        .ceil()
        .max(58.0)
}

/// Width of an outline button: 14px medium label plus 12px on both sides.
fn outline_w(label: &str) -> f32 {
    (text_width_px_weight(label, FS_EMPHASIS, lumen_framework::FontWeight::Medium) + 26.0)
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
    // The offers first: installing is what this section is for. With no catalog added, what is
    // listed ships with Lumen.
    let mut rows = vec![if gallery.sources.is_empty() {
        settings_bare_group_marker_desc("ui_polish.plugins.included", "")
    } else {
        // Bare: the offers below are cards of their own.
        settings_bare_group_marker_desc("plugins.gallery.title", "plugins.gallery.desc")
    }];
    let outer = cols.content_w + 42.0;
    let two = outer >= 2.0 * MIN_CARD_W + CARD_GAP;
    let card_w = if two {
        ((outer - CARD_GAP) / 2.0).floor()
    } else {
        outer
    };
    for pair in gallery.rows.chunks(if two { 2 } else { 1 }) {
        let line = row()
            .size(Size::Fixed(outer), Size::Fixed(CARD_H + CARD_GAP))
            .gap(CARD_GAP)
            .align(Align::Start)
            .children(
                pair.iter()
                    .map(|entry| gallery_card(state, entry, kp, card_w)),
            );
        rows.push(line);
    }
    if gallery.sources.is_empty() {
        // Only what ships with Lumen is listed; say how to add more.
        rows.push(settings_bare_group_marker_desc(
            "plugins.gallery.title",
            "plugins.gallery.desc",
        ));
        rows.push(settings_info_row(
            "plugins.gallery.empty_title",
            tr("plugins.gallery.empty_hint"),
        ));
    } else {
        let refresh_label = tr("plugins.gallery.refresh");
        let refresh = outline_button(
            state,
            &refresh_label,
            &format!("{kp}settings.plugins.catalog.refresh"),
            outline_w(&refresh_label).max(120.0),
        )
        .on_press(|s: &mut State| s.plugin_catalog_refresh());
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
    rows
}

const CARD_H: f32 = 132.0;
const CARD_GAP: f32 = SPACE_MD;
const MIN_CARD_W: f32 = 300.0;

/// One offered plugin: its mark, name, what it does, who ships it, what it may do, and the button.
fn gallery_card(state: &State, entry: &GalleryRow, kp: &str, w: f32) -> El {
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
    let width = button_w(&label).max(84.0);
    let mut button = small_button(state, &label, &button_key, width)
        .border(over(t().border, t().surface_raised), 1.0);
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
    let permissions = if entry.capabilities.is_empty() {
        tr("plugins.gallery.no_permissions")
    } else {
        tr_args(
            "plugins.gallery.needs",
            &[("list", Arg::Str(&entry.capabilities.join(", ")))],
        )
    };
    let inner = w - 2.0 - 24.0;
    let text_w = inner - 32.0 - 10.0;
    let title = fit_text(&format!("{name} {}", entry.version), FS_SMALL, text_w, true);
    let mut lines = wrap_to_width(&description, FS_CAPTION, text_w, false);
    if lines.len() > 2 {
        let rest = lines.split_off(1).join(" ");
        lines.push(fit_text(&rest, FS_CAPTION, text_w, false));
    }
    let meta = format!("{} · {}", entry.author, trust_text(&entry.trust));
    let words = lines.iter().fold(
        col()
            .size(Size::Fixed(text_w), Size::Fixed(68.0))
            .child(fixed_label_semibold(
                &title,
                FS_SMALL,
                fg_text(),
                LINE_H_SMALL,
            )),
        |words, line| words.child(fixed_label(line, FS_CAPTION, muted(), LINE_H_SMALL)),
    );
    let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    let badge_w = (inner - width - 8.0).max(40.0);
    let badge = fit_text(&permissions, FS_CAPTION, badge_w - 12.0, false);
    col()
        .size(Size::Fixed(w), Size::Fixed(CARD_H))
        .fill(t().surface_raised)
        .border(over(t().border, t().surface_raised), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_LG, SPACE_MD))
        .gap(SPACE_XS)
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(68.0))
                .gap(SPACE_MD)
                .align(Align::Start)
                .child(
                    row()
                        .size(Size::Fixed(CONTROL_LARGE), Size::Fixed(CONTROL_LARGE))
                        .radius(RADIUS_MD)
                        .fill(fg_u8(ALPHA_SOFT))
                        .center()
                        .child(fixed_label_semibold(
                            &initial,
                            FS_SMALL,
                            fg_text(),
                            LINE_H_SMALL,
                        )),
                )
                .child(words),
        )
        .child(fixed_label(
            &fit_text(&meta, FS_CAPTION, inner, false),
            FS_CAPTION,
            dim(),
            LINE_H_SMALL,
        ))
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(CONTROL))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(
                    row()
                        .role("note")
                        .label(permissions)
                        .size(Size::Fixed(badge_w), Size::Fixed(CONTROL_INNER))
                        .align(Align::Center)
                        .child(
                            row()
                                .size(
                                    Size::Fixed(text_width_px(&badge, FS_CAPTION, false) + 13.0),
                                    Size::Fixed(20.0),
                                )
                                .radius(RADIUS_SM)
                                .fill(fg_u8(ALPHA_SOFT))
                                .center()
                                .child(fixed_label(&badge, FS_CAPTION, muted(), LINE_H_SMALL)),
                        ),
                )
                .child(button),
        )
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
            outline_button(
                state,
                &consent_label,
                &key(kp, &id, consent_key),
                outline_w(&consent_label).max(120.0),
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
                outline_button(
                    state,
                    &label,
                    &key(kp, &id, &format!("setting.{}", setting.key)),
                    64.0,
                )
                .on_press(move |s: &mut State| s.cycle_plugin_setting(&plugin, &name))
            }
            (DetailSettingKind::Choice(label), _) => outline_button(
                state,
                label,
                &key(kp, &id, &format!("setting.{}", setting.key)),
                outline_w(label).max(96.0),
            )
            .on_press(move |s: &mut State| s.cycle_plugin_setting(&plugin, &name)),
            (DetailSettingKind::Text(value), _) => outline_button(
                state,
                value,
                &key(kp, &id, &format!("setting.{}", setting.key)),
                outline_w(value).clamp(96.0, 220.0),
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
                outline_button(
                    state,
                    &label,
                    &key(kp, &id, &format!("open.{}", surface.id)),
                    outline_w(&label),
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
                outline_button(
                    state,
                    &check,
                    &key(kp, &id, "check"),
                    outline_w(&check).max(120.0),
                )
                .on_press(move |s: &mut State| s.check_plugin_update(&check_id)),
                outline_button(state, &update, &key(kp, &id, "update"), outline_w(&update))
                    .on_press(move |s: &mut State| s.update_plugin(&update_id)),
            ],
        ));
        let confirm = crate::state::Confirm::PluginRemove(remove_id.clone());
        let armed = state.settings_ui().confirm_armed(&confirm);
        rows.push(settings_action_row(
            cols,
            "plugins.detail.remove",
            "plugins.detail.remove_desc",
            vec![
                ConfirmButton {
                    key: &key(kp, &id, "remove"),
                    label: &tr("plugins.detail.remove"),
                    confirm: &tr("session.undo.confirm_again"),
                    armed,
                    height: CONTROL_LARGE,
                }
                .build(state, move |s: &mut State| {
                    if s.settings_confirm(confirm.clone()) {
                        s.uninstall_plugin(&remove_id);
                    }
                }),
            ],
        ));
    }
    rows
}
