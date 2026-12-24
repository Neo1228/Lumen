//! Automations page: list of scheduled automations with enable/run/edit/delete actions, a Runs
//! tab with run history and open-run actions, the editor dialog with schedule builder (preset,
//! time, IANA time zone, catch-up policy, fresh worktree per run) and the delete confirmation.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{AutomationField, AutomationPreset, AutomationTab, State};
use crate::view::dialog_scroll::scroll_body;
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{ALPHA_HOVER, ICON_SM};
use crate::view::theme::{ALPHA_HOVER_STRONG, ALPHA_SOFT, ICON_MD, ICON_XL, RADIUS_XS};
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_LG, RADIUS_MD, RADIUS_SM, dim, divider, edges,
    fg_text, green, muted, red, yellow,
};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::{
    dialog_surface, drop_shadow, fixed_label, fixed_label_medium, fixed_label_semibold, hairline,
    icon_button, is_hovered, modal_overlay, overlay_root, scrim, spacer,
};

const HEADER_H: f32 = 48.0;
const ROW_H: f32 = 58.0;
const GROUP_H: f32 = 32.0;
const RUN_ROW_H: f32 = 54.0;
const EMPTY_H: f32 = 176.0;
const GAP: f32 = 12.0;

fn tab_label(tab: AutomationTab) -> String {
    match tab {
        AutomationTab::Automations => tr("automations.tab.automations"),
        AutomationTab::Runs => tr("automations.tab.runs"),
    }
}

/// Width of the run-status column ("Skipped · precheck" and its translations).
const RUN_STATUS_W: f32 = 150.0;

fn preset_label(preset: AutomationPreset) -> String {
    match preset {
        AutomationPreset::Hourly => tr("automations.preset.hourly"),
        AutomationPreset::Daily => tr("automations.preset.daily"),
        AutomationPreset::Weekdays => tr("automations.preset.weekdays"),
        AutomationPreset::Weekly => tr("automations.preset.weekly"),
        AutomationPreset::Custom => tr("automations.preset.custom"),
    }
}

fn weekday_label(index: u8) -> String {
    match index.min(6) {
        0 => tr("automations.weekday.sunday"),
        1 => tr("automations.weekday.monday"),
        2 => tr("automations.weekday.tuesday"),
        3 => tr("automations.weekday.wednesday"),
        4 => tr("automations.weekday.thursday"),
        5 => tr("automations.weekday.friday"),
        _ => tr("automations.weekday.saturday"),
    }
}

fn primary_button(state: &State, label: &str, key: &str, icon: Option<AppIcon>, width: f32) -> El {
    let hovered = is_hovered(state, key);
    let fill = if hovered {
        crate::theme_tokens::mix(t().primary, t().background, 90.0)
    } else {
        t().primary
    };
    let mut el = crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(30.0))
        .fill(fill)
        .radius(RADIUS_MD)
        .center()
        .gap(5.0);
    if let Some(icon) = icon {
        el = el.child(El::icon(icons::svg(icon), ICON_MD, t().primary_foreground));
    }
    el.child(
        El::text(
            fit_text(
                label,
                FS_SMALL,
                width - if icon.is_some() { 34.0 } else { 16.0 },
                false,
            ),
            FS_SMALL,
            t().primary_foreground,
        )
        .medium()
        .fit_content()
        .height(Size::Fixed(17.0)),
    )
}

fn outline_button(state: &State, label: &str, key: &str, width: f32) -> El {
    let hovered = is_hovered(state, key);
    let label = fit_text(label, FS_SMALL, width - 16.0, false);
    crate::view::widgets::press::Pressable::new(key, label.clone())
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .fill(if hovered {
            crate::theme_tokens::fg_u8(ALPHA_HOVER_STRONG)
        } else {
            Color::TRANSPARENT
        })
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .center()
        .child(fixed_label_medium(&label, FS_SMALL, fg_text(), 17.0))
}

fn chip_button(state: &State, label: &str, key: &str, active: bool, width: f32) -> El {
    let hovered = is_hovered(state, key);
    let label = fit_text(label, FS_SMALL, width - 12.0, false);
    crate::view::widgets::press::Pressable::new(key, label.clone())
        .frame(row())
        .checked(active)
        .size(Size::Fixed(width), Size::Fixed(26.0))
        .fill(if active {
            t().accent
        } else if hovered {
            crate::theme_tokens::fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        // One shape for both states; only the fill and the ink change.
        .border(divider(), 1.0)
        .radius(RADIUS_SM)
        .center()
        .child(fixed_label_medium(
            &label,
            FS_SMALL,
            if active { fg_text() } else { muted() },
            17.0,
        ))
}

/// Explanatory text on as many lines as `width` needs, so no language loses its ending.
fn wrapped_text(text: &str, size: f32, color: Color, width: f32, line_h: f32) -> (El, f32) {
    let lines = crate::view::text::wrap_to_width(text, size, width, false);
    let height = lines.len().max(1) as f32 * line_h;
    let mut column = col().size(Size::Fixed(width), Size::Fixed(height)).gap(0.0);
    for line in lines {
        column = column.child(fixed_label(
            &fit_text(&line, size, width, false),
            size,
            color,
            line_h,
        ));
    }
    (column, height)
}

/// The width a button label asks for, never under `min` and never past `max`.
fn button_width(label: &str, min: f32, max: f32) -> f32 {
    (text_width_px(label, FS_SMALL, true) + 28.0)
        .max(min)
        .min(max)
}

pub(super) fn automations_body(state: &State, width: f32) -> (El, f32) {
    let tab = state.automation_tab();
    let mut blocks: Vec<El> = Vec::new();
    let mut total = 0.0_f32;

    // Tabs + refresh + New Automation on one band.
    let tab_len =
        100.0_f32.max(text_width_px(&tab_label(AutomationTab::Automations), FS_BODY, false) + 28.0);
    let runs_len =
        70.0_f32.max(text_width_px(&tab_label(AutomationTab::Runs), FS_BODY, false) + 28.0);
    let new_w = 136.0_f32.max(text_width_px(&tr("automations.new"), FS_SMALL, false) + 44.0);
    let mut tabs = row()
        .key("automations.tabs")
        .role("tablist")
        .label(tr("automations.title"))
        .size(Size::Grow(1.0), Size::Fixed(HEADER_H))
        .align(Align::End)
        .gap(4.0);
    for (kind, len) in [
        (AutomationTab::Automations, tab_len),
        (AutomationTab::Runs, runs_len),
    ] {
        let active = tab == kind;
        let key = format!("automations.tab.{}", kind.key());
        let hovered = is_hovered(state, &key);
        let mut b = crate::view::widgets::press::Pressable::new(key, tab_label(kind)).build(
            col()
                .role("tab")
                .checked(active)
                .size(Size::Fixed(len), Size::Fixed(HEADER_H))
                .justify(Justify::Center)
                .align(Align::Center)
                .gap(0.0)
                .child({
                    let text = El::text(
                        tab_label(kind),
                        FS_BODY,
                        if active || hovered {
                            fg_text()
                        } else {
                            muted()
                        },
                    );
                    let text = if active {
                        text.semibold()
                    } else {
                        text.medium()
                    };
                    text.fit_content().height(Size::Fixed(20.0))
                })
                .child(
                    row()
                        .size(Size::Fixed(len), Size::Fixed(2.0))
                        .absolute(0.0, HEADER_H - 2.0)
                        .fill(if active {
                            fg_text()
                        } else {
                            Color::TRANSPARENT
                        }),
                ),
            move |s: &mut State| s.set_automation_tab(kind),
        );
        let _ = &mut b;
        tabs = tabs.child(b);
    }
    // Centred on each other: the refresh icon is shorter than the button beside it.
    let tab_actions = row()
        .size(
            Size::Fixed(24.0 + 4.0 + new_w),
            Size::Fixed(HEADER_H - 10.0),
        )
        .gap(4.0)
        .align(Align::Center)
        .child(
            icon_button(
                state,
                AppIcon::Refresh,
                "automations.refresh",
                &tr("automations.refresh"),
                15.0,
                muted(),
            )
            .on_press(|s: &mut State| s.refresh_automations()),
        )
        .child(
            primary_button(
                state,
                &tr("automations.new"),
                "automations.new",
                Some(AppIcon::Plus),
                new_w,
            )
            .on_press(|s: &mut State| s.automation_editor_open_create()),
        );
    tabs = tabs
        .child(spacer())
        .child(tab_actions)
        .padding(edges(0.0, 0.0, 0.0, 10.0));
    blocks.push(tabs);
    total += HEADER_H + 1.0;
    blocks.push(hairline(divider(), 1.0));
    total += 1.0 + GAP;
    if tab == AutomationTab::Automations {
        let query = state.automation_query().to_owned();
        let search_w = (width - 82.0 - 8.0).max(160.0);
        let mut tools = row()
            .key("automations.toolbar")
            .size(Size::Fixed(width), Size::Fixed(34.0))
            .align(Align::Center)
            .gap(8.0);
        tools = tools.child(outline_button(
            state,
            &tr("forge.tasks.filters"),
            "automations.filters",
            82.0,
        ));
        tools = tools.child(
            row()
                .size(Size::Fixed(search_w), Size::Fixed(32.0))
                .align(Align::Center)
                .gap(6.0)
                .padding(Edges::xy(10.0, 0.0))
                .radius(RADIUS_MD)
                .fill(crate::view::settings::fields::control_fill())
                .border(crate::view::theme::control_border(), 1.0)
                .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()))
                .child(
                    El::text(
                        if query.is_empty() {
                            tr("settings_a.automations.search_placeholder")
                        } else {
                            query.clone()
                        },
                        FS_SMALL,
                        if query.is_empty() { muted() } else { fg_text() },
                    )
                    .fit_content()
                    .height(Size::Fixed(17.0)),
                )
                .child(spacer())
                .child(fixed_label(
                    &tr("settings_a.automations.search_hint"),
                    FS_TINY,
                    dim(),
                    15.0,
                )),
        );
        blocks.push(tools);
        total += 34.0 + GAP;
    }

    if tab == AutomationTab::Automations {
        let rows = state.automation_rows();
        let active_count = rows.iter().filter(|item| item.enabled).count();
        let count_line = tr_args(
            "a11y_i18n.plural.automations.count_summary",
            &[
                ("total", Arg::Usize(rows.len())),
                ("active", Arg::Usize(active_count)),
            ],
        );
        blocks.push(
            row()
                .key("automations.summary")
                .size(Size::Fixed(width), Size::Fixed(26.0))
                .align(Align::Center)
                .gap(8.0)
                .child(fixed_label(
                    &fit_text(&count_line, FS_SMALL, width - 12.0, false),
                    FS_SMALL,
                    muted(),
                    17.0,
                )),
        );
        total += 26.0 + GAP;
        if rows.is_empty() {
            let empty = empty_automations(state, width);
            if let Size::Fixed(height) = empty.style.height {
                total += height + GAP;
            }
            blocks.push(empty);
        } else {
            for (enabled, group_key, group_label) in [
                (true, "active", tr("automations.group.active")),
                (false, "paused", tr("automations.group.paused")),
            ] {
                let group_rows: Vec<_> = rows
                    .iter()
                    .filter(|item| item.enabled == enabled)
                    .cloned()
                    .collect();
                if group_rows.is_empty() {
                    continue;
                }
                let header = tr_args(
                    "automations.group_count",
                    &[
                        ("label", Arg::Str(&group_label)),
                        ("n", Arg::Usize(group_rows.len())),
                    ],
                );
                blocks.push(
                    row()
                        .key(format!("automations.group.{group_key}"))
                        .size(Size::Fixed(width), Size::Fixed(GROUP_H))
                        .align(Align::Center)
                        .child(fixed_label_semibold(&header, FS_SMALL, muted(), 17.0)),
                );
                total += GROUP_H;
                for item in group_rows {
                    blocks.push(automation_row(state, width, &item));
                    total += ROW_H;
                }
                total += 4.0;
            }
        }
    } else {
        let runs = state.automation_runs();
        if runs.is_empty() {
            blocks.push(empty_runs(state, width));
            total += EMPTY_H + GAP;
        } else {
            let header_line = tr_args(
                "a11y_i18n.plural.automations.runs.count",
                &[("n", Arg::Usize(runs.len()))],
            );
            blocks.push(
                row()
                    .key("automations.runs.summary")
                    .size(Size::Fixed(width), Size::Fixed(26.0))
                    .align(Align::Center)
                    .child(fixed_label(&header_line, FS_SMALL, muted(), 17.0)),
            );
            total += 26.0 + GAP;
            for (index, row_data) in runs.iter().enumerate() {
                blocks.push(run_row(state, width, index, row_data));
                total += RUN_ROW_H;
            }
        }
    }

    total += 12.0;
    let body = col()
        .key("automations.body")
        .size(Size::Fixed(width), Size::Fixed(total))
        .gap(GAP)
        .children(blocks);
    (body, total)
}

fn empty_line(text: &str, size: f32, bold: bool, color: Color, h: f32, budget: f32) -> El {
    let shown = fit_text(text, size, (budget - 2.0).max(16.0), bold);
    let w = text_width_px(&shown, size, bold) + 1.0;
    El::text(shown, size, color)
        .then_if(bold, El::semibold)
        .size(Size::Fixed(w), Size::Fixed(h))
}

fn empty_automations(state: &State, width: f32) -> El {
    let budget = (width - 32.0).max(40.0);
    let card_w = ((width - 24.0) / 2.0).floor().max(180.0);
    let templates = [
        (
            "settings_a.automations.tpl.audit_cat",
            "settings_a.automations.tpl.audit",
        ),
        (
            "settings_a.automations.tpl.release_cat",
            "settings_a.automations.tpl.release",
        ),
        (
            "settings_a.automations.tpl.review_cat",
            "settings_a.automations.tpl.review",
        ),
        (
            "settings_a.automations.tpl.queue_cat",
            "settings_a.automations.tpl.queue",
        ),
    ];
    // Each card says what its automation does, on as many lines as the language needs.
    let text_w = card_w - 24.0;
    let described = |title: &str| {
        crate::view::text::wrap_to_width(&tr(&format!("{title}_desc")), FS_TINY, text_w, false)
    };
    let lines = templates
        .iter()
        .map(|(_, title)| described(title).len())
        .max()
        .unwrap_or(1)
        .max(1);
    let card_h = 61.0 + 16.0 * lines as f32;
    let card = |index: usize, cat: &str, title: &str| {
        let key = format!("automations.template.{index}");
        crate::view::widgets::press::Pressable::new(key.clone(), tr(title))
            .rest(t().card)
            .build(
                row()
                    .size(Size::Fixed(card_w), Size::Fixed(card_h))
                    .padding(Edges::xy(12.0, 10.0))
                    .radius(RADIUS_MD)
                    .border(divider(), 1.0)
                    .child(
                        described(title).iter().fold(
                            col()
                                .size(Size::Fixed(text_w), Size::Fixed(card_h - 20.0))
                                .gap(2.0)
                                .child(fixed_label_semibold(&tr(cat), FS_TINY, muted(), 15.0))
                                .child(fixed_label_medium(
                                    &fit_text(&tr(title), FS_SMALL, text_w, true),
                                    FS_SMALL,
                                    fg_text(),
                                    18.0,
                                )),
                            |words, line| words.child(fixed_label(line, FS_TINY, muted(), 16.0)),
                        ),
                    ),
                |s: &mut State| s.automation_editor_open_create(),
            )
            .hover_wash(state)
    };
    let mut rows = col()
        .size(
            Size::Fixed((card_w * 2.0 + 8.0).min(width)),
            Size::Fixed(2.0 * card_h + 8.0),
        )
        .gap(8.0);
    rows = rows
        .child(
            row()
                .size(
                    Size::Fixed((card_w * 2.0 + 8.0).min(width)),
                    Size::Fixed(card_h),
                )
                .gap(8.0)
                .child(card(0, templates[0].0, templates[0].1))
                .child(card(1, templates[1].0, templates[1].1)),
        )
        .child(
            row()
                .size(
                    Size::Fixed((card_w * 2.0 + 8.0).min(width)),
                    Size::Fixed(card_h),
                )
                .gap(8.0)
                .child(card(2, templates[2].0, templates[2].1))
                .child(card(3, templates[3].0, templates[3].1)),
        );
    col()
        .key("automations.empty")
        .size(Size::Fixed(width), Size::Fixed(226.0 + 2.0 * card_h))
        .align(Align::Center)
        .gap(8.0)
        .child(El::icon(icons::svg(AppIcon::CircleDot), ICON_XL, muted()))
        .child(empty_line(
            &tr("automations.empty_title"),
            FS_BODY,
            true,
            fg_text(),
            20.0,
            budget,
        ))
        .child(empty_line(
            &tr("automations.empty_detail"),
            FS_SMALL,
            false,
            muted(),
            18.0,
            budget,
        ))
        .child(row().size(Size::Fixed(width), Size::Fixed(8.0)))
        .child(fixed_label_semibold(
            &tr("settings_a.automations.template_title"),
            FS_SMALL,
            muted(),
            17.0,
        ))
        .child(rows)
        .child(
            crate::view::widgets::small_button(
                state,
                &tr("settings_a.automations.add_new"),
                "automations.empty.new",
                (text_width_px(&tr("settings_a.automations.add_new"), FS_SMALL, true) + 28.0)
                    .max(140.0),
            )
            .border(divider(), 1.0)
            .on_press(|s: &mut State| s.automation_editor_open_create()),
        )
}

fn empty_runs(state: &State, width: f32) -> El {
    let budget = (width - 32.0).max(40.0);
    let go_label = tr("automations.tab.automations");
    let mut actions = row()
        .size(Size::Fixed(width.min(360.0)), Size::Fixed(24.0))
        .gap(8.0)
        .justify(Justify::Center)
        .child(
            crate::view::widgets::small_button(
                state,
                &go_label,
                "automations.runs.empty.go",
                124.0,
            )
            .on_press(|s: &mut State| s.set_automation_tab(AutomationTab::Automations)),
        );
    if let Some(automation) = state
        .automation_rows()
        .into_iter()
        .find(|item| item.enabled)
    {
        let id = automation.id;
        actions = actions.child(
            crate::view::widgets::small_button(
                state,
                &tr("automations.run_now"),
                "automations.runs.empty.run",
                96.0,
            )
            .on_press(move |s: &mut State| s.run_automation_now(&id)),
        );
    }
    actions = actions.key("automations.runs.empty.actions");
    col()
        .key("automations.runs.empty")
        .size(Size::Fixed(width), Size::Fixed(EMPTY_H))
        .center()
        .gap(8.0)
        .child(El::icon(icons::svg(AppIcon::History), ICON_XL, muted()))
        .child(empty_line(
            &tr("automations.runs.empty_title"),
            FS_BODY,
            true,
            fg_text(),
            20.0,
            budget,
        ))
        .child(empty_line(
            &tr("automations.runs.empty_detail"),
            FS_SMALL,
            false,
            muted(),
            18.0,
            budget,
        ))
        .child(actions)
}

fn automation_row(state: &State, width: f32, item: &crate::state::Automation) -> El {
    let id = item.id.clone();
    let id_toggle = id.clone();
    let id_run = id.clone();
    let id_edit = id.clone();
    let id_delete = id.clone();
    let selected = state.automation_selected() == Some(item.id.as_str());
    let row_key = format!("automation.row.{}", item.id);
    let hovered = is_hovered(state, &row_key);
    let wide = width >= 760.0;
    let last_w = if width >= 700.0 { 92.0 } else { 0.0 };
    let ws_w = if wide { 150.0 } else { 0.0 };
    // Divided by `fit_text`'s margin so a long translation is not cut.
    let chip_w = |label: &str| (text_width_px(label, FS_SMALL, true) / 0.97).ceil() + 14.0;
    let toggle_w = crate::view::widgets::column_width(
        &[&tr("automations.state.on"), &tr("automations.state.off")],
        chip_w,
    )
    .max(42.0);
    let run_w = chip_w(&tr("automations.run_now")).max(64.0);
    // Two chips, two 24px icon buttons, three gaps and the 10px that sets them off.
    let actions_w = toggle_w + run_w + 2.0 * 24.0 + 3.0 * 4.0 + 10.0;
    let name_w = (width - 28.0 - 16.0 - actions_w - last_w - ws_w - 8.0 * 5.0).max(90.0);
    let name = fit_text(&item.name, FS_BODY, name_w, true);
    let schedule = fit_text(&schedule_summary(&item.schedule), FS_SMALL, name_w, false);
    let workspace_short = item
        .workspace
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(&item.workspace)
        .to_owned();
    let last_run = item.last_run_unix.map_or_else(
        || tr("automations.never_run"),
        |ts| {
            let now = state.display_now_secs();
            crate::view::text::short_time_ago(ts, now)
        },
    );
    let enable_label = if item.enabled {
        tr("automations.disable")
    } else {
        tr("automations.enable")
    };
    let enable_a11y = tr_args(
        "automations.row.toggle_aria",
        &[
            ("action", Arg::Str(&enable_label)),
            ("name", Arg::Str(&item.name)),
        ],
    );
    row()
        .key(format!("automation.card.{}", item.id))
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .radius(RADIUS_MD)
        .fill(if selected {
            t().accent
        } else if hovered {
            crate::theme_tokens::fg_u8(ALPHA_SOFT)
        } else {
            Color::TRANSPARENT
        })
        .padding(edges(8.0, 0.0, 6.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(
            row()
                .size(Size::Fixed(28.0), Size::Fixed(28.0))
                .fill(t().panel_surface)
                .border(t().border, 1.0)
                .radius(RADIUS_MD)
                .center()
                .child(El::icon(
                    icons::svg(AppIcon::CircleDot),
                    ICON_MD,
                    if item.enabled { green() } else { muted() },
                )),
        )
        .child(
            crate::view::widgets::press::Pressable::new(
                row_key,
                format!("{} — {}", item.name, schedule),
            )
            .focusable(false)
            .build(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(46.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .child(
                        col()
                            .size(Size::Fixed(name_w), Size::Fixed(38.0))
                            .justify(Justify::Center)
                            .gap(1.0)
                            .child(
                                El::text(name, FS_BODY, fg_text())
                                    .semibold()
                                    .fit_content()
                                    .height(Size::Fixed(18.0)),
                            )
                            .child(
                                El::text(schedule, FS_SMALL, muted())
                                    .fit_content()
                                    .height(Size::Fixed(17.0)),
                            ),
                    )
                    .then_if(ws_w > 0.0, |el| {
                        el.child(
                            row()
                                .size(Size::Fixed(ws_w), Size::Fixed(24.0))
                                .align(Align::Center)
                                .child(fixed_label(
                                    &fit_text(&workspace_short, FS_SMALL, ws_w - 8.0, false),
                                    FS_SMALL,
                                    muted(),
                                    17.0,
                                )),
                        )
                    })
                    .then_if(last_w > 0.0, |el| {
                        el.child(
                            row()
                                .size(Size::Fixed(last_w), Size::Fixed(24.0))
                                .align(Align::Center)
                                .child(fixed_label(
                                    &fit_text(&last_run, FS_SMALL, last_w, false),
                                    FS_SMALL,
                                    muted(),
                                    17.0,
                                )),
                        )
                    }),
                move |s: &mut State| s.automation_select(Some(id.clone())),
            ),
        )
        .child(
            row()
                .size(Size::Fixed(actions_w), Size::Fixed(28.0))
                .gap(4.0)
                .align(Align::Center)
                .justify(Justify::End)
                .child(
                    chip_button(
                        state,
                        &if item.enabled {
                            tr("automations.state.on")
                        } else {
                            tr("automations.state.off")
                        },
                        &format!("automations.toggle.{}", item.id),
                        item.enabled,
                        toggle_w,
                    )
                    .label(enable_a11y)
                    .on_press(move |s: &mut State| s.toggle_automation_enabled(&id_toggle)),
                )
                .child(
                    chip_button(
                        state,
                        &tr("automations.run_now"),
                        &format!("automations.run.{}", item.id),
                        false,
                        run_w,
                    )
                    .on_press(move |s: &mut State| s.run_automation_now(&id_run)),
                )
                .child(
                    icon_button(
                        state,
                        AppIcon::Pencil,
                        &format!("automations.edit.{}", item.id),
                        &tr_args(
                            "automations.row.edit_aria",
                            &[("name", Arg::Str(&item.name))],
                        ),
                        13.0,
                        muted(),
                    )
                    .on_press(move |s: &mut State| s.automation_editor_open_edit(&id_edit)),
                )
                .child(
                    icon_button(
                        state,
                        AppIcon::Close,
                        &format!("automations.delete.{}", item.id),
                        &tr_args(
                            "automations.row.delete_aria",
                            &[("name", Arg::Str(&item.name))],
                        ),
                        13.0,
                        muted(),
                    )
                    .on_press(move |s: &mut State| s.automation_request_delete(&id_delete)),
                ),
        )
}

const TZ_PREFIX: &str = "TZ="; // i18n-ignore
const CATCHUP_PREFIX: &str = "CATCHUP="; // i18n-ignore
const UTC_ZONE: &str = "UTC"; // i18n-ignore

/// `HH:MM` for plain numeric cron fields.
fn clock_time(hour: &str, minute: &str) -> Option<String> {
    let hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.parse().ok()?;
    Some(format!("{hour:02}:{minute:02}"))
}

/// One-line human summary of a schedule (time zone and catch-up prefix included).
fn schedule_summary(schedule: &str) -> String {
    let mut zone = String::new();
    let mut catchup = String::new();
    let mut fields = Vec::new();
    for word in schedule.split_whitespace() {
        if let Some(value) = word.strip_prefix(TZ_PREFIX) {
            // i18n-ignore
            zone = value.to_owned();
        } else if let Some(value) = word.strip_prefix(CATCHUP_PREFIX) {
            // i18n-ignore
            catchup = value.to_owned();
        } else {
            fields.push(word.to_owned());
        }
    }
    let cron = fields.join(" ");
    if !catchup.is_empty() && matches!(catchup.as_str(), "all" | "once" | "skip") {
        catchup = tr(&format!("automations.schedule.catchup.{catchup}"));
    }
    let base = match fields.as_slice() {
        [minute, hour, dom, mon, dow] if *dom == "*" && *mon == "*" => {
            let time = clock_time(hour, minute);
            if *hour == "*" && *dow == "*" {
                tr_args(
                    "automations.schedule.hourly",
                    &[("minute", Arg::Str(minute))],
                )
            } else if let Some(time) = time {
                match dow.as_str() {
                    "*" => tr_args("automations.schedule.daily", &[("time", Arg::Str(&time))]),
                    "1-5" => tr_args(
                        "automations.schedule.weekdays",
                        &[("time", Arg::Str(&time))],
                    ),
                    other => match other.parse::<u8>() {
                        Ok(day @ 0..=7) => tr_args(
                            "automations.schedule.weekly",
                            &[
                                (
                                    "dow",
                                    Arg::Str(&tr(&format!("automations.weekday.{}", day % 7))),
                                ),
                                ("time", Arg::Str(&time)),
                            ],
                        ),
                        _ => cron,
                    },
                }
            } else {
                cron
            }
        }
        _ => cron,
    };
    if zone.is_empty() || zone.eq_ignore_ascii_case(UTC_ZONE) {
        // i18n-ignore
        if catchup.is_empty() {
            base
        } else {
            tr_args(
                "automations.schedule.with_catchup",
                &[
                    ("schedule", Arg::Str(&base)),
                    ("catchup", Arg::Str(&catchup)),
                ],
            )
        }
    } else if catchup.is_empty() {
        tr_args(
            "automations.schedule.with_zone",
            &[("schedule", Arg::Str(&base)), ("zone", Arg::Str(&zone))],
        )
    } else {
        tr_args(
            "automations.schedule.with_zone_catchup",
            &[
                ("schedule", Arg::Str(&base)),
                ("zone", Arg::Str(&zone)),
                ("catchup", Arg::Str(&catchup)),
            ],
        )
    }
}

/// The second line of a run: a launch record (`workspace=.. prompt=..`) reads as its prompt, the
/// words the user wrote; any other detail (an error) reads as it is.
fn run_summary(detail: &str) -> &str {
    let launch = "workspace="; // i18n-ignore
    let asked = " prompt="; // i18n-ignore
    let branch = " worktree="; // i18n-ignore
    let Some((_, rest)) = detail
        .strip_prefix(launch)
        .and_then(|rest| rest.split_once(asked))
    else {
        return detail;
    };
    rest.rsplit_once(branch).map_or(rest, |(prompt, _)| prompt)
}

fn run_row(
    state: &State,
    width: f32,
    index: usize,
    row_data: &crate::state::AutomationRunRow,
) -> El {
    let run = &row_data.run;
    let color = match &run.status {
        crate::state::RunStatus::Ready
        | crate::state::RunStatus::Dispatched
        | crate::state::RunStatus::Completed => green(),
        crate::state::RunStatus::Failed | crate::state::RunStatus::DispatchFailed => red(),
        crate::state::RunStatus::SkippedPrecheck | crate::state::RunStatus::Dispatching => yellow(),
        _ => muted(),
    };
    let status_label = match &run.status {
        crate::state::RunStatus::Ready => tr("automations.run.status.ready"),
        crate::state::RunStatus::Failed => tr("automations.run.status.failed"),
        crate::state::RunStatus::Dispatching => tr("automation_dash.run.dispatching"),
        crate::state::RunStatus::Dispatched => tr("automation_dash.run.dispatched"),
        crate::state::RunStatus::DispatchFailed => tr("automation_dash.run.dispatch_failed"),
        crate::state::RunStatus::Completed => tr("automation_dash.run.completed"),
        crate::state::RunStatus::SkippedPrecheck => tr("automations.run.status.skipped_precheck"),
        crate::state::RunStatus::SkippedSleeping => tr("automations.run.status.skipped_sleeping"),
        crate::state::RunStatus::SkippedArchived => tr("automations.run.status.skipped_archived"),
        crate::state::RunStatus::Other(_) => tr("automations.run.status.other"),
    };
    let now = state.display_now_secs();
    let when = crate::view::text::short_time_ago(run.started_unix, now);
    let open_w = 56.0;
    let when_w = 72.0;
    let failed = matches!(
        run.status,
        crate::state::RunStatus::Failed | crate::state::RunStatus::DispatchFailed
    );
    let show_rerun = failed && width >= 620.0;
    let rerun_w = if width >= 620.0 {
        (text_width_px(&tr("fixup.automations.run.rerun"), FS_SMALL, true) + 24.0).max(56.0)
    } else {
        0.0
    };
    let extra_gap = if width >= 620.0 { 8.0 } else { 0.0 };
    let name_w =
        (width - 28.0 - 16.0 - open_w - rerun_w - when_w - 8.0 * 5.0 - extra_gap - RUN_STATUS_W)
            .max(80.0);
    let name = fit_text(&row_data.name, FS_BODY, name_w, true);
    let detail = fit_text(run_summary(&run.detail), FS_SMALL, name_w, false);
    row()
        .key(format!("automation.run.row.{index}"))
        .size(Size::Fixed(width), Size::Fixed(RUN_ROW_H))
        .radius(RADIUS_MD)
        .fill(t().panel_surface)
        .border(t().border, 1.0)
        .padding(edges(10.0, 0.0, 6.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(
            row()
                .size(Size::Fixed(8.0), Size::Fixed(8.0))
                .fill(color)
                .radius(RADIUS_XS),
        )
        .child(
            col()
                .size(Size::Fixed(name_w), Size::Fixed(38.0))
                .justify(Justify::Center)
                .gap(1.0)
                .child(
                    El::text(name, FS_BODY, fg_text())
                        .semibold()
                        .fit_content()
                        .height(Size::Fixed(18.0)),
                )
                .child(
                    El::text(detail, FS_SMALL, muted())
                        .fit_content()
                        .height(Size::Fixed(17.0)),
                ),
        )
        .child(
            row()
                .size(Size::Fixed(RUN_STATUS_W), Size::Fixed(24.0))
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&status_label, FS_SMALL, RUN_STATUS_W, false),
                    FS_SMALL,
                    color,
                    17.0,
                )),
        )
        .child(
            row()
                .size(Size::Fixed(when_w), Size::Fixed(24.0))
                .justify(Justify::End)
                .align(Align::Center)
                .child(fixed_label(&when, FS_SMALL, muted(), 17.0)),
        )
        .then_if(show_rerun, |el| {
            let disabled = state.automation_rerunning();
            let label = fit_text(
                &tr("fixup.automations.run.rerun"),
                FS_SMALL,
                rerun_w - 12.0,
                false,
            );
            let hovered = is_hovered(state, &format!("automations.run.rerun.{index}"));
            let mut button = crate::view::widgets::press::Pressable::new(
                format!("automations.run.rerun.{index}"),
                label.clone(),
            )
            .frame(row())
            .size(Size::Fixed(rerun_w), Size::Fixed(26.0))
            .fill(if hovered && !disabled {
                crate::theme_tokens::fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .border(divider(), 1.0)
            .radius(RADIUS_SM)
            .center()
            .access(lumen_framework::AccessInfo::default().with_disabled(disabled))
            .focusable(!disabled)
            .child(fixed_label_medium(
                &label,
                FS_SMALL,
                if disabled { dim() } else { fg_text() },
                17.0,
            ));
            if !disabled {
                button = button.on_press(move |s: &mut State| {
                    s.automation_run_rerun(index);
                });
            }
            el.child(button)
        })
        .then_if(!show_rerun && rerun_w > 0.0, |el| {
            el.child(row().size(Size::Fixed(rerun_w), Size::Fixed(26.0)))
        })
        .child(
            row()
                .size(Size::Fixed(open_w), Size::Fixed(28.0))
                .center()
                .child(
                    chip_button(
                        state,
                        &tr("automations.run.open"),
                        &format!("automations.run.open.{index}"),
                        false,
                        open_w,
                    )
                    .on_press(move |s: &mut State| {
                        s.automation_run_open(index);
                    }),
                ),
        )
}

/// Overlay layer for the editor dialog and the delete confirmation.
pub(in crate::view) fn automations_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if state.automation_delete_target().is_some() {
        return Some(delete_dialog(state, width, height));
    }
    if state.automation_editor_open() {
        return Some(editor_dialog(state, width, height));
    }
    None
}

fn editor_dialog(state: &State, width: f32, height: f32) -> El {
    let Some(draft) = state.automation_editor() else {
        return row().size(Size::Fixed(width), Size::Fixed(height));
    };
    let is_edit = draft.id.is_some();
    let dialog_w = (1040.0_f32).min(width - 48.0).max(360.0);
    let dialog_h = (760.0_f32).min(height - 40.0).max(320.0);
    let left = ((width - dialog_w) / 2.0).round().max(0.0);
    let top = ((height - dialog_h) / 2.0).round().max(0.0);
    let pad = 20.0;
    let header_h = 44.0;
    let footer_h = 52.0;
    let body_h = dialog_h - header_h - footer_h - 2.0;
    // Two columns need room for both; otherwise the schedule follows the other fields and the
    // whole body scrolls between header and footer.
    let single = dialog_w < 720.0 || body_h < 560.0;
    let sidebar_w = if single { 0.0 } else { 320.0 };
    let main_w = dialog_w - sidebar_w - if single { 2.0 } else { 3.0 };

    let title = if is_edit {
        tr("automations.editor.title_edit")
    } else {
        tr("automations.editor.title_new")
    };
    let header = row()
        .size(Size::Fixed(dialog_w), Size::Fixed(header_h))
        .padding(edges(20.0, 0.0, 12.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(fixed_label_semibold(&title, FS_BODY, fg_text(), 20.0))
        .child(spacer())
        .child(
            icon_button(
                state,
                AppIcon::Close,
                "automations.editor.close",
                &tr("automations.editor.close"),
                14.0,
                muted(),
            )
            .on_press(|s: &mut State| s.automation_editor_close()),
        );

    let mut main_blocks: Vec<(El, f32)> = Vec::new();
    let mut main_y = 0.0_f32;
    let main_inner = main_w - pad * 2.0;

    // Name
    main_blocks.push((
        field_block(
            state,
            "automations.editor.name",
            "automation.field.name",
            &tr("automations.editor.name"),
            &tr("automations.editor.name_placeholder"),
            main_inner,
            &draft.name,
            draft.field == AutomationField::Name,
            false,
            54.0,
            34.0,
        ),
        62.0,
    ));
    main_y += 62.0;

    // Prompt: taller editor area.
    let prompt_field_h = 112.0;
    let prompt_body = state
        .automation_editor_field(AutomationField::Prompt)
        .map_or_else(
            || row().size(Size::Fixed(main_inner - 20.0), Size::Fixed(18.0)),
            |field| {
                let focused = draft.field == AutomationField::Prompt;
                let mut display = field.clone();
                if !focused {
                    let fitted =
                        fit_text(field.text(), FS_BODY, (main_inner - 26.0).max(20.0), false);
                    if fitted != field.text() {
                        display.set_text(&fitted);
                    }
                }
                single_line_body(
                    state,
                    "automation.field.prompt",
                    &display,
                    focused,
                    &tr("automations.editor.prompt_placeholder"),
                    main_inner - 20.0,
                    FieldLook {
                        font: FS_BODY,
                        color: if display.is_empty() { dim() } else { fg_text() },
                        placeholder_color: dim(),
                        height: 18.0,
                    },
                    None,
                )
            },
        );
    let prompt_card = col()
        .key("automations.editor.prompt_card")
        .size(Size::Fixed(main_inner), Size::Fixed(prompt_field_h))
        .fill(t().background)
        .border(
            if draft.field == AutomationField::Prompt {
                t().ring
            } else {
                t().input
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .padding(edges(10.0, 10.0, 10.0, 10.0))
        .child(prompt_body)
        // The press target lies over the card's first line and takes no room above the text.
        .child(
            crate::view::widgets::press::Pressable::new(
                "automation.field.prompt",
                tr("automations.editor.prompt"),
            )
            .build(
                row()
                    .role("text")
                    .size(Size::Fixed(main_inner - 20.0), Size::Fixed(24.0))
                    .absolute(10.0, 7.0),
                |_s: &mut State| {},
            ),
        );
    let prompt_label = tr("automations.editor.prompt");
    let prompt_block = col()
        .size(Size::Fixed(main_inner), Size::Fixed(prompt_field_h + 22.0))
        .gap(4.0)
        .child(fixed_label_semibold(
            &prompt_label,
            FS_SMALL,
            fg_text(),
            17.0,
        ))
        .child(prompt_card);
    main_blocks.push((prompt_block, prompt_field_h + 26.0));
    main_y += prompt_field_h + 26.0;
    let _ = main_y;

    // Workspace
    main_blocks.push((
        field_block(
            state,
            "automations.editor.workspace",
            "automation.field.workspace",
            &tr("automations.editor.workspace"),
            &tr("automations.editor.workspace_placeholder"),
            main_inner,
            &draft.workspace,
            draft.field == AutomationField::Workspace,
            false,
            54.0,
            34.0,
        ),
        62.0,
    ));

    // Agent
    main_blocks.push((agent_block(state, main_inner), 74.0));

    // Precheck
    main_blocks.push((
        field_block(
            state,
            "automations.editor.precheck",
            "automation.field.precheck",
            &tr("automations.editor.precheck"),
            &tr("automations.editor.precheck_placeholder"),
            main_inner,
            &draft.precheck,
            draft.field == AutomationField::Precheck,
            false,
            54.0,
            34.0,
        ),
        62.0,
    ));
    main_blocks.push(wrapped_text(
        &tr("automations.editor.precheck_hint"),
        FS_SMALL,
        muted(),
        main_inner,
        17.0,
    ));
    if let Some(error) = draft.error.as_deref() {
        main_blocks.push((
            fixed_label(
                &fit_text(error, FS_SMALL, main_inner, false),
                FS_SMALL,
                red(),
                17.0,
            ),
            17.0,
        ));
    }
    let mut blocks: Vec<El> = main_blocks.into_iter().map(|(el, _)| el).collect();
    if single {
        blocks.append(&mut editor_sidebar(state, main_w, body_h).children);
    }
    let main_col = col()
        .key("automations.editor.main")
        .size(Size::Fixed(main_w), Size::Fixed(body_h))
        .padding(edges(20.0, 16.0, 20.0, 16.0))
        .gap(10.0)
        .children(blocks);
    let (main_col, _, offset) = if single {
        scroll_body(state, "automations.editor", main_col, main_w, body_h)
    } else {
        (main_col, body_h, 0.0)
    };
    let mut body = row()
        .key("automations.editor.body")
        .size(Size::Fixed(dialog_w), Size::Fixed(body_h))
        .align(Align::Start)
        .child(main_col);
    if !single {
        body = body
            .child(
                row()
                    .size(Size::Fixed(1.0), Size::Fixed(body_h))
                    .fill(divider()),
            )
            .child(editor_sidebar(state, sidebar_w, body_h));
    }

    let cancel = tr("automations.editor.cancel");
    let save = tr("automations.editor.save");
    let cancel_w = button_width(&cancel, 76.0, dialog_w / 3.0);
    let save_w = button_width(&save, 108.0, dialog_w / 2.0);
    // Padding, the spacer's two gaps and the gap between the buttons.
    let note_w = (dialog_w - 36.0 - cancel_w - save_w - 32.0).max(80.0);
    let (note, _) = wrapped_text(
        &tr("automations.editor.footer_note"),
        FS_SMALL,
        muted(),
        note_w,
        17.0,
    );
    let footer = row()
        .size(Size::Fixed(dialog_w), Size::Fixed(footer_h))
        .padding(edges(20.0, 0.0, 16.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(note)
        .child(spacer())
        .child(
            outline_button(state, &cancel, "automations.editor.cancel", cancel_w)
                .on_press(|s: &mut State| s.automation_editor_close()),
        )
        .child(
            primary_button(state, &save, "automations.editor.save", None, save_w)
                .on_press(|s: &mut State| s.automation_editor_save()),
        );

    let panel = dialog_surface("automations.editor")
        .role("dialog")
        .label(title)
        .size(Size::Fixed(dialog_w), Size::Fixed(dialog_h))
        .absolute(left, top)
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(body)
        .child(hairline(divider(), 1.0))
        .child(footer);
    report_editor_fields(state, left, top - offset, header_h, pad, main_w);
    let mut root = overlay_root(width, height);
    for layer in drop_shadow(
        left,
        top,
        dialog_w,
        dialog_h,
        RADIUS_LG,
        12.0,
        32.0,
        (0.45, 0.22),
    ) {
        root = root.child(layer);
    }
    let scrim_el = scrim(
        "automations.editor.scrim",
        &tr("automations.editor.cancel"),
        width,
        height,
        140,
        |s: &mut State| s.automation_editor_close(),
    );
    let _ = scrim_el;
    modal_overlay(
        width,
        height,
        scrim(
            "automations.editor.scrim",
            &tr("automations.editor.cancel"),
            width,
            height,
            120,
            |s: &mut State| s.automation_editor_close(),
        ),
        panel,
    )
}

/// Agent picker: previous / value / next over Lumen chat and the installed agent CLIs.
fn agent_block(state: &State, width: f32) -> El {
    let label = state.automation_editor_agent_label();
    let title = tr("chat_agents.automations.agent");
    col()
        .size(Size::Fixed(width), Size::Fixed(51.0))
        .gap(4.0)
        .child(fixed_label_semibold(&title, FS_SMALL, fg_text(), 17.0))
        .child(
            row()
                .key("automations.editor.agent")
                .size(Size::Fixed(width), Size::Fixed(30.0))
                .gap(4.0)
                .align(Align::Center)
                .child(
                    icon_button(
                        state,
                        AppIcon::ChevronLeft,
                        "automations.editor.agent.prev",
                        &tr("chat_agents.automations.agent_prev"),
                        12.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.automation_editor_cycle_agent(-1)),
                )
                .child(
                    crate::view::widgets::press::Pressable::new(
                        "automations.editor.agent.value",
                        tr_args(
                            "chat_agents.automations.agent_aria",
                            &[("agent", Arg::Str(&label))],
                        ),
                    )
                    .rest(t().background)
                    .build(
                        row()
                            .size(Size::Fixed(width - 56.0), Size::Fixed(28.0))
                            .border(t().input, 1.0)
                            .radius(RADIUS_MD)
                            .center()
                            .child(fixed_label(
                                &fit_text(&label, FS_SMALL, width - 68.0, false),
                                FS_SMALL,
                                fg_text(),
                                17.0,
                            )),
                        |s: &mut State| s.automation_editor_cycle_agent(1),
                    )
                    .hover_wash(state),
                )
                .child(
                    icon_button(
                        state,
                        AppIcon::ChevronRight,
                        "automations.editor.agent.next",
                        &tr("chat_agents.automations.agent_next"),
                        12.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.automation_editor_cycle_agent(1)),
                ),
        )
}

#[allow(clippy::too_many_arguments, reason = "editor field geometry")]
fn field_block(
    state: &State,
    key: &str,
    field_key: &str,
    label: &str,
    placeholder: &str,
    width: f32,
    field: &lumen_core::textfield::TextField,
    focused: bool,
    _multiline: bool,
    _block_h: f32,
    field_h: f32,
) -> El {
    let Some(value) = state.field_by_key(field_key) else {
        return row().size(Size::Fixed(width), Size::Fixed(54.0));
    };
    let _ = field;
    let body = single_line_body(
        state,
        field_key,
        value,
        focused,
        placeholder,
        width - 20.0,
        FieldLook {
            font: FS_BODY,
            color: if value.is_empty() { dim() } else { fg_text() },
            placeholder_color: dim(),
            height: 18.0,
        },
        None,
    );
    let _ = field_h;
    col()
        .key(key)
        .size(Size::Fixed(width), Size::Fixed(54.0))
        .gap(4.0)
        .child(fixed_label_semibold(label, FS_SMALL, fg_text(), 17.0))
        .child(
            crate::view::widgets::press::Pressable::new(field_key, label.to_owned())
                .rest(t().background)
                .build(
                    row()
                        .role("text")
                        .size(Size::Fixed(width), Size::Fixed(34.0))
                        .border(if focused { t().ring } else { t().input }, 1.0)
                        .radius(RADIUS_MD)
                        .padding(edges(10.0, 0.0, 10.0, 0.0))
                        .align(Align::Center)
                        .child(body),
                    |_s: &mut State| {},
                ),
        )
}

/// Report absolute text origins for the editor's main fields so pointer clicks place the caret.
fn report_editor_fields(state: &State, left: f32, top: f32, header_h: f32, pad: f32, main_w: f32) {
    let x = left + pad + 11.0;
    let width = main_w - pad * 2.0 - 20.0;
    let base = top + header_h + 1.0 + 16.0;
    let boxed = |y: f32| crate::state::FieldBox {
        x,
        y,
        w: width,
        h: 18.0,
        font: FS_BODY,
    };
    state.report_field_box("automation.field.name", boxed(base + 29.0));
    let prompt_y = base + 54.0 + 10.0 + 17.0 + 4.0 + 10.0 + 18.0 + 4.0;
    state.report_field_box("automation.field.prompt", boxed(prompt_y));
    let workspace_y = base + 54.0 + 10.0 + 134.0 + 10.0 + 29.0;
    state.report_field_box("automation.field.workspace", boxed(workspace_y));
    let precheck_y = workspace_y + 54.0 + 10.0 + 21.0;
    state.report_field_box("automation.field.precheck", boxed(precheck_y));
}

fn editor_sidebar(state: &State, width: f32, height: f32) -> El {
    let Some(draft) = state.automation_editor() else {
        return row().size(Size::Fixed(width), Size::Fixed(height));
    };
    let inner = width - 36.0;
    let mut rows: Vec<El> = Vec::new();
    // Workspace mode (Existing workspace vs New run / fresh worktree per run).
    let existing_w = (inner - 8.0) / 2.0;
    rows.push(fixed_label_semibold(
        &tr("automations.editor.workspace_mode"),
        FS_SMALL,
        fg_text(),
        17.0,
    ));
    rows.push(
        row()
            .key("automations.editor.workspace_mode")
            .role("group")
            .label(tr("automations.editor.workspace_mode"))
            .size(Size::Fixed(inner), Size::Fixed(32.0))
            .gap(4.0)
            .child(
                chip_button(
                    state,
                    &tr("automations.editor.mode.existing"),
                    "automations.editor.mode.existing",
                    !draft.fresh_worktree,
                    existing_w,
                )
                .role("radio")
                .on_press(|s: &mut State| s.automation_editor_set_fresh_worktree(false)),
            )
            .child(
                chip_button(
                    state,
                    &tr("automations.editor.mode.new_run"),
                    "automations.editor.mode.new_run",
                    draft.fresh_worktree,
                    existing_w,
                )
                .role("radio")
                .on_press(|s: &mut State| s.automation_editor_set_fresh_worktree(true)),
            ),
    );
    let option_w = inner - 24.0;
    let option_lines = crate::view::text::wrap_to_width(
        &tr("automations.editor.fresh_worktree_option"),
        FS_SMALL,
        option_w,
        true,
    );
    let option_h = option_lines.len().max(1) as f32 * 17.0;
    let mut option = col()
        .size(Size::Fixed(option_w), Size::Fixed(option_h))
        .gap(0.0);
    for line in option_lines {
        option = option.child(fixed_label_medium(&line, FS_SMALL, fg_text(), 17.0));
    }
    rows.push(
        crate::view::widgets::press::Pressable::new(
            "automations.editor.fresh_worktree",
            tr("automations.editor.fresh_worktree"),
        )
        .frame(row().key("automations.editor.fresh_worktree"))
        .role("checkbox")
        .checked(draft.fresh_worktree)
        .size(Size::Fixed(inner), Size::Fixed((option_h + 13.0).max(30.0)))
        .align(Align::Center)
        .gap(8.0)
        .on_press(|s: &mut State| s.automation_editor_toggle_fresh_worktree())
        .child(
            row()
                .size(Size::Fixed(16.0), Size::Fixed(16.0))
                .fill(if draft.fresh_worktree {
                    t().primary
                } else {
                    Color::TRANSPARENT
                })
                .border(
                    if draft.fresh_worktree {
                        Color::TRANSPARENT
                    } else {
                        t().input
                    },
                    1.0,
                )
                .radius(RADIUS_XS)
                .center()
                .then_if(draft.fresh_worktree, |el| {
                    el.child(El::icon(
                        icons::svg(AppIcon::Check),
                        ICON_SM,
                        t().primary_foreground,
                    ))
                }),
        )
        .child(option),
    );
    rows.push(
        wrapped_text(
            &tr("automations.editor.fresh_worktree_hint"),
            FS_TINY,
            muted(),
            inner,
            16.0,
        )
        .0,
    );
    rows.push(hairline(divider(), 1.0));

    // Schedule preset.
    rows.push(fixed_label_semibold(
        &tr("automations.editor.schedule"),
        FS_SMALL,
        fg_text(),
        17.0,
    ));
    // Chips take their label's width and wrap, then each line shares what is left over, so
    // the group keeps both edges and no label is cut.
    let mut lines: Vec<Vec<(AutomationPreset, String, f32)>> = Vec::new();
    let mut used = 0.0_f32;
    for preset in [
        AutomationPreset::Hourly,
        AutomationPreset::Daily,
        AutomationPreset::Weekdays,
        AutomationPreset::Weekly,
        AutomationPreset::Custom,
    ] {
        let label = preset_label(preset);
        let chip_w = button_width(&label, 72.0, inner);
        match lines.last_mut() {
            Some(line) if used + 4.0 + chip_w <= inner => {
                used += 4.0 + chip_w;
                line.push((preset, label, chip_w));
            }
            _ => {
                used = chip_w;
                lines.push(vec![(preset, label, chip_w)]);
            }
        }
    }
    let preset_h = lines.len() as f32 * 30.0 - 4.0;
    let mut preset_col = col()
        .size(Size::Fixed(inner), Size::Fixed(preset_h))
        .gap(4.0);
    for line in lines {
        let count = line.len() as f32;
        let natural: f32 = line.iter().map(|(_, _, w)| w).sum();
        let extra = ((inner - natural - 4.0 * (count - 1.0)) / count)
            .max(0.0)
            .floor();
        let mut line_row = row().size(Size::Fixed(inner), Size::Fixed(26.0)).gap(4.0);
        for (preset, label, chip_w) in line {
            let key = format!("automations.editor.preset.{}", preset.key());
            line_row = line_row.child(
                chip_button(state, &label, &key, draft.preset == preset, chip_w + extra)
                    .role("radio")
                    .on_press(move |s: &mut State| s.automation_editor_set_preset(preset)),
            );
        }
        preset_col = preset_col.child(line_row);
    }
    rows.push(preset_col);

    // Time field with stepper.
    if draft.preset == AutomationPreset::Custom {
        rows.push(fixed_label_semibold(
            &tr("automations.editor.cron"),
            FS_SMALL,
            fg_text(),
            17.0,
        ));
        rows.push(field_row(
            state,
            "automation.field.custom",
            &tr("automations.editor.cron_placeholder"),
            &draft.custom,
            draft.field == AutomationField::Custom,
            inner,
        ));
    } else {
        rows.push(fixed_label_semibold(
            &tr(if draft.preset == AutomationPreset::Hourly {
                "automations.editor.minute"
            } else {
                "automations.editor.time"
            }),
            FS_SMALL,
            fg_text(),
            17.0,
        ));
        let step = 24.0;
        let field_w = (inner - step * 2.0 - 8.0).max(60.0);
        rows.push(
            row()
                .key("automations.editor.time_row")
                .size(Size::Fixed(inner), Size::Fixed(32.0))
                .gap(4.0)
                .align(Align::Center)
                .child(
                    icon_button(
                        state,
                        AppIcon::Minus,
                        "automations.editor.time.minus",
                        &tr("automations.editor.time.minus"),
                        12.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.automation_editor_step_time(-60)),
                )
                .child(field_row(
                    state,
                    "automation.field.time",
                    &tr("automations.editor.time_placeholder"),
                    &draft.time,
                    draft.field == AutomationField::Time,
                    field_w,
                ))
                .child(
                    icon_button(
                        state,
                        AppIcon::Plus,
                        "automations.editor.time.plus",
                        &tr("automations.editor.time.plus"),
                        12.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.automation_editor_step_time(60)),
                ),
        );
    }
    if draft.preset == AutomationPreset::Weekly {
        rows.push(fixed_label_semibold(
            &tr("automations.editor.weekday"),
            FS_SMALL,
            fg_text(),
            17.0,
        ));
        let label = weekday_label(draft.weekday);
        rows.push(
            row()
                .key("automations.editor.weekday")
                .size(Size::Fixed(inner), Size::Fixed(30.0))
                .gap(4.0)
                .align(Align::Center)
                .child(
                    icon_button(
                        state,
                        AppIcon::ChevronLeft,
                        "automations.editor.weekday.prev",
                        &tr("automations.editor.weekday.prev"),
                        12.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| {
                        let next = s
                            .automation_editor()
                            .map_or(1, |d| if d.weekday == 0 { 6 } else { d.weekday - 1 });
                        s.automation_editor_set_weekday(next);
                    }),
                )
                .child(
                    row()
                        .size(Size::Fixed(inner - 56.0), Size::Fixed(28.0))
                        .fill(t().background)
                        .border(t().input, 1.0)
                        .radius(RADIUS_MD)
                        .center()
                        .child(fixed_label_medium(&label, FS_SMALL, fg_text(), 17.0)),
                )
                .child(
                    icon_button(
                        state,
                        AppIcon::ChevronRight,
                        "automations.editor.weekday.next",
                        &tr("automations.editor.weekday.next"),
                        12.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| {
                        let next = s
                            .automation_editor()
                            .map_or(1, |d| if d.weekday >= 6 { 0 } else { d.weekday + 1 });
                        s.automation_editor_set_weekday(next);
                    }),
                ),
        );
    }

    // Time zone (IANA).
    rows.push(fixed_label_semibold(
        &tr("automations.editor.timezone"),
        FS_SMALL,
        fg_text(),
        17.0,
    ));
    let zone = draft.timezone.clone();
    rows.push(
        row()
            .key("automations.editor.timezone")
            .size(Size::Fixed(inner), Size::Fixed(30.0))
            .gap(4.0)
            .align(Align::Center)
            .child(
                icon_button(
                    state,
                    AppIcon::ChevronLeft,
                    "automations.editor.timezone.prev",
                    &tr("automations.editor.timezone.prev"),
                    12.0,
                    muted(),
                )
                .on_press(|s: &mut State| s.automation_editor_cycle_timezone(-1)),
            )
            .child(
                crate::view::widgets::press::Pressable::new(
                    "automations.editor.timezone.value",
                    tr_args(
                        "automations.editor.timezone_aria",
                        &[("zone", Arg::Str(&zone))],
                    ),
                )
                .rest(t().background)
                .build(
                    row()
                        .size(Size::Fixed(inner - 56.0), Size::Fixed(28.0))
                        .border(t().input, 1.0)
                        .radius(RADIUS_MD)
                        .center()
                        .child(fixed_label(
                            &fit_text(&zone, FS_SMALL, inner - 68.0, false),
                            FS_SMALL,
                            fg_text(),
                            17.0,
                        )),
                    |s: &mut State| s.automation_editor_cycle_timezone(1),
                )
                .hover_wash(state),
            )
            .child(
                icon_button(
                    state,
                    AppIcon::ChevronRight,
                    "automations.editor.timezone.next",
                    &tr("automations.editor.timezone.next"),
                    12.0,
                    muted(),
                )
                .on_press(|s: &mut State| s.automation_editor_cycle_timezone(1)),
            ),
    );
    // Catch-up policy.
    rows.push(fixed_label_semibold(
        &tr("automations.editor.catchup"),
        FS_SMALL,
        fg_text(),
        17.0,
    ));
    let policy_w = (inner - 8.0) / 3.0;
    rows.push(
        row()
            .key("automations.editor.catchup")
            .role("group")
            .label(tr("automations.editor.catchup"))
            .size(Size::Fixed(inner), Size::Fixed(30.0))
            .gap(4.0)
            .child(
                chip_button(
                    state,
                    &tr("automations.editor.catchup.skip"),
                    "automations.editor.catchup.skip",
                    draft.catchup == crate::state::CatchUp::Skip,
                    policy_w,
                )
                .role("radio")
                .on_press(|s: &mut State| {
                    s.automation_editor_set_catchup(crate::state::CatchUp::Skip)
                }),
            )
            .child(
                chip_button(
                    state,
                    &tr("automations.editor.catchup.once"),
                    "automations.editor.catchup.once",
                    draft.catchup == crate::state::CatchUp::Once,
                    policy_w,
                )
                .role("radio")
                .on_press(|s: &mut State| {
                    s.automation_editor_set_catchup(crate::state::CatchUp::Once)
                }),
            )
            .child(
                chip_button(
                    state,
                    &tr("automations.editor.catchup.all"),
                    "automations.editor.catchup.all",
                    draft.catchup == crate::state::CatchUp::All,
                    policy_w,
                )
                .role("radio")
                .on_press(|s: &mut State| {
                    s.automation_editor_set_catchup(crate::state::CatchUp::All)
                }),
            ),
    );
    let catchup_hint = match draft.catchup {
        crate::state::CatchUp::Skip => tr("automations.editor.catchup.skip_hint"),
        crate::state::CatchUp::Once => tr("automations.editor.catchup.once_hint"),
        crate::state::CatchUp::All => tr("automations.editor.catchup.all_hint"),
    };
    rows.push(wrapped_text(&catchup_hint, FS_TINY, muted(), inner, 16.0).0);

    // Live schedule preview.
    let schedule_text = schedule_summary(&draft.schedule_text());
    rows.push(hairline(divider(), 1.0));
    rows.push(wrapped_text(&schedule_text, FS_TINY, dim(), inner, 16.0).0);

    col()
        .key("automations.editor.sidebar")
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(16.0, 16.0, 16.0, 16.0))
        .gap(8.0)
        .children(rows)
}

fn field_row(
    state: &State,
    field_key: &str,
    placeholder: &str,
    field: &lumen_core::textfield::TextField,
    focused: bool,
    width: f32,
) -> El {
    let Some(value) = state.field_by_key(field_key) else {
        return row().size(Size::Fixed(width), Size::Fixed(30.0));
    };
    let body = single_line_body(
        state,
        field_key,
        value,
        focused,
        placeholder,
        width - 16.0,
        FieldLook {
            font: FS_SMALL,
            color: if value.is_empty() { dim() } else { fg_text() },
            placeholder_color: dim(),
            height: 16.0,
        },
        None,
    );
    let _ = field;
    crate::view::widgets::press::Pressable::new(field_key, placeholder.to_owned())
        .rest(t().background)
        .build(
            row()
                .role("text")
                .size(Size::Fixed(width), Size::Fixed(30.0))
                .border(if focused { t().ring } else { t().input }, 1.0)
                .radius(RADIUS_MD)
                .padding(edges(8.0, 0.0, 8.0, 0.0))
                .align(Align::Center)
                .child(body),
            |_s: &mut State| {},
        )
}

fn delete_dialog(state: &State, width: f32, height: f32) -> El {
    let target = state.automation_delete_target().unwrap_or_default();
    let name = state.automation_name(target);
    let dialog_w = 420.0_f32.min(width - 48.0);
    let dialog_h = 184.0;
    let left = ((width - dialog_w) / 2.0).round().max(0.0);
    let top = ((height - dialog_h) / 2.0).round().max(0.0);
    let inner = dialog_w - 40.0;
    let panel = dialog_surface("automation.delete.dialog")
        .role("dialog")
        .label(tr("automations.delete.title"))
        .size(Size::Fixed(dialog_w), Size::Fixed(dialog_h))
        .absolute(left, top)
        .padding(edges(20.0, 18.0, 20.0, 16.0))
        .gap(8.0)
        .child(fixed_label_semibold(
            &tr("automations.delete.title"),
            FS_LABEL,
            fg_text(),
            18.0,
        ))
        .child(fixed_label(
            &fit_text(
                &tr_args("automations.delete.detail", &[("name", Arg::Str(&name))]),
                FS_SMALL,
                inner,
                false,
            ),
            FS_SMALL,
            muted(),
            18.0,
        ))
        .child(spacer())
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(32.0))
                .gap(8.0)
                .justify(Justify::End)
                .align(Align::Center)
                .child(
                    outline_button(
                        state,
                        &tr("automations.delete.cancel"),
                        "automation.delete.cancel",
                        76.0,
                    )
                    .on_press(|s: &mut State| s.automation_cancel_delete()),
                )
                .child(
                    crate::view::widgets::press::Pressable::new(
                        "automation.delete.confirm",
                        tr("automations.delete.confirm"),
                    )
                    .rest(t().destructive)
                    .build(
                        row()
                            .size(Size::Fixed(84.0), Size::Fixed(30.0))
                            .radius(RADIUS_MD)
                            .center()
                            .child(fixed_label_medium(
                                &tr("automations.delete.confirm"),
                                FS_SMALL,
                                t().destructive_foreground,
                                17.0,
                            )),
                        |s: &mut State| s.automation_confirm_delete(),
                    ),
                ),
        );
    modal_overlay(
        width,
        height,
        scrim(
            "automation.delete.scrim",
            &tr("automations.delete.cancel"),
            width,
            height,
            120,
            |s: &mut State| s.automation_cancel_delete(),
        ),
        panel,
    )
}

#[cfg(test)]
mod schedule_tests {
    use super::*;

    #[test]
    fn schedules_read_as_clock_times_and_day_names() {
        crate::view::i18n::set_lang(crate::state::i18n::Language::En);
        assert!(schedule_summary("0 9 * * 1-5").ends_with("09:00"));
        let weekly = schedule_summary("0 16 * * 5");
        assert!(
            weekly.starts_with("Fridays") && weekly.ends_with("16:00"),
            "{weekly}"
        );
    }
}
