//! Extensions section of the Settings page: plugin, automation and project rows.

use crate::icons::{self, AppIcon};
use crate::state::SettingsField;
use crate::theme_tokens::SPACE_2XS_PLUS;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, outline_button};
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, anchor_first_row, anchored, settings_action_row, settings_bare_group_marker_desc,
    settings_group_marker, settings_group_marker_desc, settings_info_row,
};
use crate::view::text::fit_text;
use crate::view::theme::ALPHA_SOFT;
use crate::view::theme::{
    CONTROL_SM, FS_BODY, FS_MD, ICON_LG, RADIUS_MD, RADIUS_SM, SPACE_2XS, SPACE_3XL, SPACE_MD,
    SPACE_SM,
};
use crate::view::theme::{FS_LABEL, dim, fg_body, green};
use crate::view::widgets::controls::ConfirmButton;
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::small_button;
use lumen_i18n::Arg;

/// Plugin rows: the wide plugin manager (filters, search, sort, list or empty state).
pub(in crate::view) fn plugins_rows(state: &State, content_w: f32, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let filter = prefs.plugin_filter.as_str();
    let search = state
        .settings_ui()
        .text(SettingsField::PluginSearch)
        .trim()
        .to_lowercase();
    let cols = SettingsCols {
        small: false,
        stacked: false,
        content_w,
        label_w: (content_w - 226.0).max(120.0),
    };
    let mut rows: Vec<El> = Vec::new();
    rows.push(plugin_toolbar(state, content_w, kp));
    // Sort row and list.
    let sort_index = if prefs.plugin_sort == "name" {
        1_u8
    } else {
        0_u8
    };
    let mut plugins: Vec<_> = state.extensions().plugins.iter().collect();
    match filter {
        "installed" => plugins.retain(|p| p.enabled && p.trusted),
        "not-installed" => plugins.retain(|p| !(p.enabled && p.trusted)),
        _ => {}
    }
    if !search.is_empty() {
        plugins.retain(|p| {
            p.id.to_lowercase().contains(&search)
                || p.manifest.name.to_lowercase().contains(&search)
        });
    }
    if prefs.plugin_sort == "name" {
        plugins.sort_by(|a, b| a.id.cmp(&b.id));
    }
    let total = plugins.len();
    // Nothing to sort until something is installed.
    if total > 0 {
        rows.push(crate::view::settings::rows::settings_select_row(
            state,
            cols,
            &tr_args(
                "settings.all_plugins_total",
                &[("total", Arg::Usize(total))],
            ),
            "",
            &[
                (
                    "settings.most_installed",
                    "settings.plugins.sort.popular",
                    sort_index == 0,
                    0_u8,
                ),
                (
                    "newws.name",
                    "settings.plugins.sort.name",
                    sort_index == 1,
                    1_u8,
                ),
            ],
            "plugins_sort",
            kp,
            State::set_plugin_sort,
        ));
    }
    if plugins.is_empty() {
        rows.extend(no_plugin_rows(state, content_w, kp));
        return rows;
    }
    // One width per button column, from the longest label either state shows.
    let column = |labels: &[&str]| {
        crate::view::widgets::column_width(labels, |label| {
            (crate::view::text::text_width_px(&tr(label), FS_LABEL, true) + 24.0)
                .ceil()
                .max(76.0)
        })
    };
    let details_btn_w = column(&["plugins.row.hide", "plugins.row.details"]);
    // Trust and enable share one width so the pair reads as one control group in every language.
    let trust_w = column(&[
        "settings.untrust",
        "settings.trust",
        "settings.disable",
        "settings.enable",
    ]);
    let enable_w = trust_w;
    for plugin in plugins {
        rows.extend(plugin_rows(
            state,
            &plugin.id,
            (content_w, trust_w, enable_w, details_btn_w),
            kp,
        ));
    }
    // The installed list ends flush; the catalog heading must not read as its last row.
    rows.push(row().size(Size::Grow(1.0), Size::Fixed(24.0)));
    rows.extend(crate::view::settings::plugin_detail::gallery_rows(
        state, cols, kp, &search,
    ));
    rows
}

/// Filter tabs, search field and refresh on one line.
fn plugin_toolbar(state: &State, content_w: f32, kp: &str) -> El {
    let prefs = state.pane_prefs();
    let filter = prefs.plugin_filter.as_str();
    // Filter tabs, search field and refresh on one line.
    let inactive = crate::view::theme::muted();
    let mut filter_row = row()
        .size(Size::Grow(1.0), Size::Fixed(36.0))
        .align(Align::Center)
        .gap(SPACE_MD);
    let mut tab_group_w = 8.0 - 2.0;
    let mut tab_group = row()
        .size(Size::Fixed(0.0), Size::Fixed(36.0))
        .align(Align::Center)
        .fill(fg_u8(ALPHA_SOFT))
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::all(SPACE_2XS_PLUS))
        .gap(SPACE_2XS);
    for (id, label) in [
        ("all", "All"),
        ("installed", "agents.installed"),
        ("not-installed", "agents.not_installed"),
    ] {
        let active = filter == id;
        let name = tr(label);
        let text = name;
        let text_w = crate::view::text::text_width_px_weight(
            &text,
            13.0,
            lumen_framework::FontWeight::Medium,
        ) + 1.0;
        let w = (text_w + 20.0).ceil();
        tab_group_w += w + 2.0;
        let key = format!("{kp}settings.plugins.filter.{id}");
        let target = id.to_owned();
        tab_group = tab_group.child(
            crate::view::widgets::press::Pressable::new(key, text.clone())
                .rest(if active {
                    fg_u8(ALPHA_SOFT)
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(w), Size::Fixed(28.0))
                        .radius(RADIUS_SM)
                        .center()
                        .child(
                            El::text(
                                text,
                                FS_BODY,
                                if active {
                                    crate::view::theme::fg_text()
                                } else {
                                    inactive
                                },
                            )
                            .medium()
                            .size(Size::Fixed(text_w), Size::Fixed(18.0)),
                        ),
                    move |s: &mut State| s.set_plugin_filter(&target),
                ),
        );
    }
    tab_group.style.width = Size::Fixed(tab_group_w);
    filter_row = filter_row.child(tab_group);
    // The toolbar ends on the same edge as the cards below, 42px past their content.
    let plugin_search_w = (content_w + 42.0 - tab_group_w - 36.0 - 16.0).clamp(140.0, 900.0);
    filter_row = filter_row.child(crate::view::settings::fields::search_field(
        state,
        kp,
        SettingsField::PluginSearch,
        "settings.search_plugins",
        plugin_search_w,
        36.0,
    ));
    let refresh_key = format!("{kp}settings.plugins.refresh");
    let refresh_hovered = crate::view::widgets::is_hovered(state, &refresh_key);
    filter_row = filter_row.child(
        crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(
                &refresh_key,
                &tr("agents.refresh"),
                icons::svg(AppIcon::Refresh),
            )
            .size(36.0)
            .icon_size(ICON_LG)
            .ink(crate::view::theme::muted())
            .fill(if refresh_hovered {
                t().accent
            } else {
                crate::view::settings::fields::control_fill()
            })
            .radius(RADIUS_MD),
            |s: &mut State| {
                s.reload_plugins();
            },
        )
        .border(crate::view::theme::control_border(), 1.0),
    );
    anchored(state, kp, "plugins", filter_row)
}

/// The empty state and the gallery to install from.
fn no_plugin_rows(state: &State, content_w: f32, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let filter = prefs.plugin_filter.as_str();
    let search = state
        .settings_ui()
        .text(SettingsField::PluginSearch)
        .trim()
        .to_lowercase();
    let cols = SettingsCols {
        small: false,
        stacked: false,
        content_w,
        label_w: (content_w - 226.0).max(120.0),
    };
    let mut rows: Vec<El> = Vec::new();
    let gallery = crate::view::settings::plugin_detail::gallery_rows(state, cols, kp, &search);
    // One empty state: the plugins that ship with Lumen are the next step, so say "none
    // installed" only when a search or filter hides everything or nothing is offered.
    if !search.is_empty() || filter == "installed" || state.plugin_gallery(&search).rows.is_empty()
    {
        rows.push(settings_group_marker(""));
        rows.push(settings_info_row(
            if search.is_empty() {
                "settings_a.plugins.empty_title"
            } else {
                "settings.no_plugins_found"
            },
            if search.is_empty() {
                tr("settings_a.plugins.empty_desc")
            } else {
                tr("settings.plugins_no_match")
            },
        ));
    } else {
        // The gallery's heading has no card above it: keep it off the filter bar.
        rows.push(row().size(Size::Grow(1.0), Size::Fixed(12.0)));
    }
    rows.extend(gallery);
    rows
}

/// One installed plugin, and its card when open.
fn plugin_rows(
    state: &State,
    id: &str,
    (content_w, trust_w, enable_w, details_btn_w): (f32, f32, f32, f32),
    kp: &str,
) -> Vec<El> {
    let plugins = &state.extensions().plugins;
    let Some(plugin) = plugins.iter().find(|plugin| plugin.id == id) else {
        return Vec::new();
    };
    let cols = SettingsCols {
        small: false,
        stacked: false,
        content_w,
        label_w: (content_w - 226.0).max(120.0),
    };
    let mut rows: Vec<El> = Vec::new();
    let id = plugin.id.clone();
    let id_trust = plugin.id.clone();
    let trust_label = if plugin.trusted {
        "settings.untrust"
    } else {
        "settings.trust"
    };
    let enable_label = if plugin.enabled {
        "settings.disable"
    } else {
        "settings.enable"
    };
    let trust_a11y = tr_args(
        "settings.action_plugin_id",
        &[
            ("action", Arg::Str(&tr(trust_label))),
            ("id", Arg::Str(&plugin.id)),
        ],
    );
    let enable_a11y = tr_args(
        "settings.action_plugin_id",
        &[
            ("action", Arg::Str(&tr(enable_label))),
            ("id", Arg::Str(&plugin.id)),
        ],
    );
    let is_v2 = plugin.v2.is_some();
    let status = if plugin.changed && is_v2 {
        "plugins.row.changed"
    } else if !plugin.trusted && is_v2 {
        "plugins.row.needs_consent"
    } else if !plugin.trusted {
        "settings.untrusted"
    } else if plugin.enabled {
        "settings.active"
    } else {
        "settings.disabled"
    };
    let status_w = if is_v2 {
        (crate::view::text::text_width_px(&tr(status), FS_LABEL, false) + 8.0)
            .ceil()
            .max(64.0)
    } else {
        64.0
    };
    let details_w = if is_v2 { details_btn_w + 6.0 } else { 0.0 };
    // The list is not boxed in a card: its rows start on the headings' edge.
    let mut line = extension_row()
        .padding(Edges::xy(0.0, 0.0))
        .child(extension_title(
            &format!("{} {}", plugin.id, plugin.manifest.version),
            (content_w - 106.0 - trust_w - enable_w - (status_w - 64.0) - details_w).max(24.0),
        ))
        .child(
            El::text(
                tr(status),
                FS_LABEL,
                if status == "settings.active" {
                    green()
                } else {
                    dim()
                },
            )
            .size(Size::Fixed(status_w), Size::Fixed(DESC_LINE_H_PX)),
        );
    if is_v2 {
        let selected = state.plugin_selected() == Some(plugin.id.as_str());
        let details_id = plugin.id.clone();
        line = line.child(
            outline_button(
                state,
                &tr(if selected {
                    "plugins.row.hide"
                } else {
                    "plugins.row.details"
                }),
                &format!("{kp}settings.plugin.details.{details_id}"),
                details_btn_w,
            )
            .on_press(move |s: &mut State| s.toggle_plugin_selected(&details_id)),
        );
    }
    rows.push(
        line.child(
            outline_button(
                state,
                &tr(trust_label),
                &format!("{kp}settings.plugin.trust.{id}"),
                trust_w,
            )
            .label(trust_a11y)
            .on_press(move |s: &mut State| s.toggle_plugin_trusted(&id)),
        )
        .child(
            outline_button(
                state,
                &tr(enable_label),
                &format!("{kp}settings.plugin.toggle.{id_trust}"),
                enable_w,
            )
            .label(enable_a11y)
            .on_press(move |s: &mut State| s.toggle_plugin_enabled(&id_trust)),
        ),
    );
    if state.plugin_selected() == Some(plugin.id.as_str())
        && let Some(detail) = state.plugin_detail(&plugin.id)
    {
        // The open plugin's facts and controls sit in their own card under its name.
        rows.push(settings_group_marker(&plugin.manifest.name));
        rows.extend(crate::view::settings::plugin_detail::detail_rows(
            state, cols, &detail, kp,
        ));
        rows.push(settings_bare_group_marker_desc("", ""));
    }
    rows
}

/// An outline button made of `parts` (icons and a label) with 10px side padding and 6px gaps.
fn icon_outline_button(
    state: &State,
    key: String,
    name: &str,
    width: f32,
    parts: Vec<El>,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = crate::view::widgets::is_hovered(state, &key);
    crate::view::widgets::press::Pressable::new(key, name.to_owned())
        .rest(if hovered {
            t().accent
        } else {
            crate::view::settings::fields::control_fill()
        })
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(32.0))
                .border(
                    if hovered {
                        t().ring
                    } else {
                        crate::view::theme::control_border()
                    },
                    1.0,
                )
                .radius(RADIUS_MD)
                .align(Align::Center)
                .justify(Justify::Center)
                .gap(SPACE_SM)
                .children(parts),
            on_press,
        )
}

/// The Add plugin and overflow buttons that sit at the right of the Plugins title: a plus icon,
/// the label and a chevron, then an icon-only ellipsis button.
pub(in crate::view) fn plugins_header_actions(state: &State, kp: &str) -> El {
    use crate::icons::{self, AppIcon};
    let label = tr("settings.add_plugin")
        .trim_start_matches('+')
        .trim()
        .to_owned();
    let label_w = crate::view::text::text_width_px(&label, 14.0, true) + 1.0;
    let add_w = (2.0 + 20.0 + 16.0 + 6.0 + label_w + 6.0 + 16.0).ceil();
    let icon = |app: AppIcon| El::icon(icons::svg(app), ICON_LG, crate::view::theme::fg_text());
    let add = icon_outline_button(
        state,
        format!("{kp}settings.plugins.add"),
        &label,
        add_w,
        vec![
            icon(AppIcon::Plus),
            El::text(label.clone(), FS_MD, crate::view::theme::fg_text())
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(20.0)),
            icon(AppIcon::ChevronDown),
        ],
        |s| s.settings_focus_field(SettingsField::PluginSource),
    );
    let more_label = tr("forge.tasks.more_actions");
    let more = icon_outline_button(
        state,
        format!("{kp}settings.plugins.more"),
        &more_label,
        32.0,
        vec![icon(AppIcon::Ellipsis)],
        |s| {
            s.settings_show_note(&tr("settings.plugin_sources_are_read_from_the_data_folder"));
        },
    );
    row()
        .key(format!("{kp}settings.plugins.actions"))
        .size(Size::Fixed(add_w + 6.0 + 32.0), Size::Fixed(32.0))
        .align(Align::Center)
        .gap(SPACE_SM)
        .child(add)
        .child(more)
}

/// Automation rows: the sidebar button and one link to the Automations page, which holds the
/// list, its actions and how automations work.
pub(in crate::view) fn automations_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let items = &state.extensions().automations.items;
    let on = items.iter().filter(|item| item.enabled).count();
    let summary = tr_args(
        "settings.saved_saved_on_enabled",
        &[("saved", Arg::Usize(items.len())), ("on", Arg::Usize(on))],
    );
    let rows = vec![
        settings_group_marker("shell.rail.automations"),
        settings_action_row(
            cols,
            "settings.automations",
            &summary,
            vec![action_button(
                state,
                kp,
                "automations.open",
                "settings_a.automations.open_row",
                |s| s.open_automations_page(),
            )],
        ),
        crate::view::settings::rows::settings_switch_row(
            state,
            cols,
            "settings.show_automations_button",
            "settings_a.automations.show_button_desc",
            state.pane_prefs().show_automations_button,
            &format!("{kp}settings.automations.show_button"),
            State::set_show_automations_button,
        ),
    ];
    anchor_first_row(state, kp, "automations", rows)
}

/// Project rows.
pub(in crate::view) fn projects_rows(state: &State, content_w: f32, kp: &str) -> Vec<El> {
    let cols = SettingsCols {
        small: false,
        stacked: false,
        content_w,
        label_w: (content_w - 226.0).max(120.0),
    };
    let mut rows = vec![settings_group_marker_desc(
        "settings.workspace_cleanup",
        "settings.delete_old_workspaces_after_reviewing_unsaved_work_first",
    )];
    rows.push(anchored(
        state,
        kp,
        "workspace-cleanup",
        settings_action_row(
            cols,
            "settings.review_workspaces",
            "settings.delete_workspaces_you_pick_lumen_rechecks_unsaved_work_first",
            vec![action_button(
                state,
                kp,
                "workspace.cleanup",
                "settings.review_workspaces",
                |s: &mut State| s.open_cleanup(),
            )],
        ),
    ));
    rows.push(settings_group_marker_desc(
        "forge.tasks.tab.projects",
        "settings.projects_registered_on_this_computer_and_their_checkouts",
    ));
    rows.extend(project_list_rows(state, content_w, kp));
    anchor_first_row(state, kp, "projects", rows)
}

/// A 44px list row with its trailing controls (6px gaps, 20px side inset).
fn extension_row() -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(44.0))
        .align(Align::Center)
        .gap(SPACE_SM)
        .padding(Edges::xy(SPACE_3XL, 0.0))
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

fn project_list_rows(state: &State, content_w: f32, key_prefix: &str) -> Vec<El> {
    let mut out = Vec::new();
    let registered = state.extensions().projects.projects.len();
    let summary = if registered == 0 {
        tr("settings.no_multi_repo_projects_yet")
    } else {
        tr_args("settings.n_registered", &[("n", Arg::Usize(registered))])
    };
    out.push(crate::view::settings::fields::muted_line(
        summary,
        content_w - 40.0,
    ));
    for project in &state.extensions().projects.projects {
        let id = project.id.clone();
        let rename_id = project.id.clone();
        let delete_id = project.id.clone();
        let armed = state.project_delete_armed(&project.id);
        let active = state.extensions().projects.active.as_deref() == Some(project.id.as_str());
        out.push(
            extension_row()
                .child(extension_title(
                    &tr_args(
                        "settings.name_members_plural_one_repo_other_repos",
                        &[
                            ("name", Arg::Str(&project.name)),
                            ("members", Arg::Usize(project.members.len())),
                        ],
                    ),
                    (content_w - 232.0).max(24.0),
                ))
                .child(
                    small_button(
                        state,
                        &tr(if active {
                            "settings.active"
                        } else {
                            "settings.use"
                        }),
                        &format!("{key_prefix}settings.project.use.{id}"),
                        58.0,
                    )
                    .label(if active {
                        tr_args(
                            "settings.active_project_name",
                            &[("name", Arg::Str(&project.name))],
                        )
                    } else {
                        tr_args(
                            "settings.use_project_name",
                            &[("name", Arg::Str(&project.name))],
                        )
                    })
                    .on_press(move |s: &mut State| s.activate_project(&id)),
                )
                .child(
                    small_button(
                        state,
                        &tr("settings.project.rename"),
                        &format!("{key_prefix}settings.project.rename.{rename_id}"),
                        64.0,
                    )
                    .on_press(move |s: &mut State| s.begin_project_rename(&rename_id)),
                )
                .child(
                    ConfirmButton {
                        key: &format!("{key_prefix}settings.project.delete.{delete_id}"),
                        label: &tr("settings.project.delete"),
                        confirm: &tr("settings.project.confirm_delete"),
                        armed,
                        height: CONTROL_SM,
                    }
                    .build(state, move |s: &mut State| s.delete_project(&delete_id)),
                ),
        );
    }
    out
}
