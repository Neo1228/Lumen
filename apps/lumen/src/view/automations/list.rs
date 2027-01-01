//! The automations and runs lists.

use super::*;
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_SOFT, CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_CAPTION,
    FS_SMALL, ICON_LG, ICON_MD, ICON_XL, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, RADIUS_SM,
    RADIUS_XS, ROW_DETAIL_H, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_PAIR_H, dim, edges,
    green, muted, red, yellow,
};

pub(in super::super) fn automations_body(state: &State, width: f32) -> (El, f32) {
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
        .gap(SPACE_XS);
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
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(
            icon_button(
                state,
                AppIcon::Refresh,
                "automations.refresh",
                &tr("automations.refresh"),
                ICON_LG,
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
        .padding(edges(0.0, 0.0, 0.0, SPACE_MD));
    blocks.push(tabs);
    total += HEADER_H + 1.0;
    blocks.push(hairline(divider(), 1.0));
    total += 1.0 + GAP;
    if tab == AutomationTab::Automations {
        let query = state.automation_query().to_owned();
        let search_w = (width - 82.0 - 8.0).max(160.0);
        let mut tools = row()
            .key("automations.toolbar")
            .size(Size::Fixed(width), Size::Fixed(CONTROL_LARGE))
            .align(Align::Center)
            .gap(SPACE_MD);
        tools = tools.child(outline_button(
            state,
            &tr("forge.tasks.filters"),
            "automations.filters",
            82.0,
        ));
        tools = tools.child(
            row()
                .size(Size::Fixed(search_w), Size::Fixed(CONTROL_LARGE))
                .align(Align::Center)
                .gap(SPACE_SM)
                .padding(Edges::xy(SPACE_MD, 0.0))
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
                    .height(Size::Fixed(LINE_H_SMALL)),
                )
                .child(spacer())
                .child(fixed_label(
                    &state.shortcut_label("find"),
                    FS_CAPTION,
                    dim(),
                    LINE_H_SMALL,
                )),
        );
        blocks.push(tools);
        total += CONTROL_LARGE + GAP;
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
                .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
                .align(Align::Center)
                .gap(SPACE_MD)
                .child(fixed_label(
                    &fit_text(&count_line, FS_SMALL, width - 12.0, false),
                    FS_SMALL,
                    muted(),
                    LINE_H_SMALL,
                )),
        );
        total += CONTROL_COMPACT + GAP;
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
                        .child(fixed_label_semibold(
                            &header,
                            FS_SMALL,
                            muted(),
                            LINE_H_SMALL,
                        )),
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
                    .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
                    .align(Align::Center)
                    .child(fixed_label(&header_line, FS_SMALL, muted(), LINE_H_SMALL)),
            );
            total += CONTROL_COMPACT + GAP;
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

pub(super) fn empty_line(
    text: &str,
    size: f32,
    bold: bool,
    color: Color,
    h: f32,
    budget: f32,
) -> El {
    let shown = fit_text(text, size, (budget - 2.0).max(16.0), bold);
    let w = text_width_px(&shown, size, bold) + 1.0;
    El::text(shown, size, color)
        .then_if(bold, El::semibold)
        .size(Size::Fixed(w), Size::Fixed(h))
}

pub(super) fn empty_automations(state: &State, width: f32) -> El {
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
    let described =
        |title: &str| wrap_to_width(&tr(&format!("{title}_desc")), FS_CAPTION, text_w, false);
    let lines = templates
        .iter()
        .map(|(_, title)| described(title).len())
        .max()
        .unwrap_or(1)
        .max(1);
    // The category, the title and the description lines.
    let words_h = SPACE_XS + (2 + lines) as f32 * LINE_H_SMALL;
    let card_h = words_h + 2.0 * SPACE_MD;
    let card = |index: usize, cat: &str, title: &str| {
        let key = format!("automations.template.{index}");
        crate::view::widgets::press::Pressable::new(key, tr(title))
            .rest(t().surface_raised)
            .build(
                row()
                    .size(Size::Fixed(card_w), Size::Fixed(card_h))
                    .padding(Edges::xy(SPACE_LG, SPACE_MD))
                    .radius(RADIUS_MD)
                    .border(divider(), 1.0)
                    .child(
                        described(title).iter().fold(
                            col()
                                .size(Size::Fixed(text_w), Size::Fixed(words_h))
                                .gap(0.0)
                                .child(fixed_label_semibold(
                                    &tr(cat),
                                    FS_CAPTION,
                                    muted(),
                                    LINE_H_SMALL,
                                ))
                                .child(row().size(Size::Fixed(text_w), Size::Fixed(SPACE_XS)))
                                .child(fixed_label_medium(
                                    &fit_text(&tr(title), FS_SMALL, text_w, true),
                                    FS_SMALL,
                                    fg_text(),
                                    LINE_H_SMALL,
                                )),
                            |words, line| {
                                words.child(fixed_label(line, FS_CAPTION, muted(), LINE_H_SMALL))
                            },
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
        .gap(SPACE_MD);
    rows = rows
        .child(
            row()
                .size(
                    Size::Fixed((card_w * 2.0 + 8.0).min(width)),
                    Size::Fixed(card_h),
                )
                .gap(SPACE_MD)
                .child(card(0, templates[0].0, templates[0].1))
                .child(card(1, templates[1].0, templates[1].1)),
        )
        .child(
            row()
                .size(
                    Size::Fixed((card_w * 2.0 + 8.0).min(width)),
                    Size::Fixed(card_h),
                )
                .gap(SPACE_MD)
                .child(card(2, templates[2].0, templates[2].1))
                .child(card(3, templates[3].0, templates[3].1)),
        );
    col()
        .key("automations.empty")
        .size(Size::Fixed(width), Size::Fixed(192.0 + 2.0 * card_h))
        .align(Align::Center)
        .gap(SPACE_MD)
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
            LINE_H_BODY,
            budget,
        ))
        .child(row().size(Size::Fixed(width), Size::Fixed(8.0)))
        .child(fixed_label_semibold(
            &tr("settings_a.automations.template_title"),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ))
        .child(rows)
}

pub(super) fn empty_runs(state: &State, width: f32) -> El {
    let budget = (width - 32.0).max(40.0);
    let go_label = tr("automations.tab.automations");
    let mut actions = row()
        .size(Size::Fixed(width.min(360.0)), Size::Fixed(CONTROL_COMPACT))
        .gap(SPACE_MD)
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
        .gap(SPACE_MD)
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
            LINE_H_BODY,
            budget,
        ))
        .child(actions)
}

pub(super) fn automation_row(state: &State, width: f32, item: &crate::state::Automation) -> El {
    let id = item.id.clone();
    let id_toggle = id.clone();
    let id_run = id.clone();
    let selected = state.automation_selected() == Some(item.id.as_str());
    let row_key = format!("automation.row.{}", item.id);
    let hovered = is_hovered(state, &row_key);
    let wide = width >= 760.0;
    let last_w = if width >= 700.0 { 92.0 } else { 0.0 };
    let ws_w = if wide { 150.0 } else { 0.0 };
    // Divided by `fit_text`'s margin so a long translation is not cut.
    let chip_w = |label: &str| (text_width_px(label, FS_SMALL, true) / 0.97).ceil() + 14.0;
    // A switch, not an "On"/"Off" button: its position shows the state, a press changes it.
    let toggle_w = 40.0;
    let run_w = chip_w(&tr("automations.run_now")).max(64.0);
    // Switch, Run now and ⋯ with their gaps.
    let actions_w = toggle_w + run_w + OVERFLOW_W + 2.0 * 4.0;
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
            t().selected
        } else if hovered {
            crate::theme_tokens::fg_u8(ALPHA_SOFT)
        } else {
            Color::TRANSPARENT
        })
        .padding(edges(SPACE_MD, 0.0, SPACE_SM, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(
            row()
                .size(Size::Fixed(CONTROL), Size::Fixed(CONTROL))
                .fill(t().surface_raised)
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
                    .size(Size::Grow(1.0), Size::Fixed(ROW_DETAIL_H))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .child(
                        col()
                            .size(Size::Fixed(name_w), Size::Fixed(TEXT_PAIR_H))
                            .justify(Justify::Center)
                            .gap(0.0)
                            .child(
                                El::text(name, FS_BODY, fg_text())
                                    .semibold()
                                    .fit_content()
                                    .height(Size::Fixed(LINE_H_BODY)),
                            )
                            .child(
                                El::text(schedule, FS_SMALL, muted())
                                    .fit_content()
                                    .height(Size::Fixed(LINE_H_SMALL)),
                            ),
                    )
                    .then_if(ws_w > 0.0, |el| {
                        el.child(
                            row()
                                .size(Size::Fixed(ws_w), Size::Fixed(CONTROL_COMPACT))
                                .align(Align::Center)
                                .child(fixed_label(
                                    &fit_text(&workspace_short, FS_SMALL, ws_w - 8.0, false),
                                    FS_SMALL,
                                    muted(),
                                    LINE_H_SMALL,
                                )),
                        )
                    })
                    .then_if(last_w > 0.0, |el| {
                        el.child(
                            row()
                                .size(Size::Fixed(last_w), Size::Fixed(CONTROL_COMPACT))
                                .align(Align::Center)
                                .child(fixed_label(
                                    &fit_text(&last_run, FS_SMALL, last_w, false),
                                    FS_SMALL,
                                    muted(),
                                    LINE_H_SMALL,
                                )),
                        )
                    }),
                move |s: &mut State| s.automation_select(Some(id.clone())),
            ),
        )
        .child(
            row()
                .size(Size::Fixed(actions_w), Size::Fixed(CONTROL))
                .gap(SPACE_XS)
                .align(Align::Center)
                .justify(Justify::End)
                .child(
                    row()
                        .size(Size::Fixed(toggle_w), Size::Fixed(CONTROL))
                        .center()
                        .child(crate::view::widgets::switch_control_with(
                            state,
                            &format!("automations.toggle.{}", item.id),
                            &enable_a11y,
                            item.enabled,
                            move |s: &mut State, _| s.toggle_automation_enabled(&id_toggle),
                        )),
                )
                .child(
                    checkable_button(
                        state,
                        &tr("automations.run_now"),
                        &format!("automations.run.{}", item.id),
                        false,
                        run_w,
                    )
                    .on_press(move |s: &mut State| s.run_automation_now(&id_run)),
                )
                .child(row_overflow(
                    state,
                    &format!("automations.more.{}", item.id),
                    &item.name,
                )),
        )
}

pub(super) const TZ_PREFIX: &str = "TZ="; // i18n-ignore

pub(super) const CATCHUP_PREFIX: &str = "CATCHUP="; // i18n-ignore

pub(super) const UTC_ZONE: &str = "UTC"; // i18n-ignore

/// `HH:MM` for plain numeric cron fields.
pub(super) fn clock_time(hour: &str, minute: &str) -> Option<String> {
    let hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.parse().ok()?;
    Some(format!("{hour:02}:{minute:02}"))
}

/// One-line human summary of a schedule (time zone and catch-up prefix included).
pub(super) fn schedule_summary(schedule: &str) -> String {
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
pub(super) fn run_summary(detail: &str) -> &str {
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

pub(super) fn run_row(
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
        .fill(t().surface_raised)
        .border(t().border, 1.0)
        .padding(edges(SPACE_MD, 0.0, SPACE_SM, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(
            row()
                .size(Size::Fixed(8.0), Size::Fixed(8.0))
                .fill(color)
                .radius(RADIUS_XS),
        )
        .child(
            col()
                .size(Size::Fixed(name_w), Size::Fixed(TEXT_PAIR_H))
                .justify(Justify::Center)
                .gap(0.0)
                .child(
                    El::text(name, FS_BODY, fg_text())
                        .semibold()
                        .fit_content()
                        .height(Size::Fixed(LINE_H_BODY)),
                )
                .child(
                    El::text(detail, FS_SMALL, muted())
                        .fit_content()
                        .height(Size::Fixed(LINE_H_SMALL)),
                ),
        )
        .child(
            row()
                .size(Size::Fixed(RUN_STATUS_W), Size::Fixed(CONTROL_COMPACT))
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&status_label, FS_SMALL, RUN_STATUS_W, false),
                    FS_SMALL,
                    color,
                    LINE_H_SMALL,
                )),
        )
        .child(
            row()
                .size(Size::Fixed(when_w), Size::Fixed(CONTROL_COMPACT))
                .justify(Justify::End)
                .align(Align::Center)
                .child(fixed_label(&when, FS_SMALL, muted(), LINE_H_SMALL)),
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
            .size(Size::Fixed(rerun_w), Size::Fixed(CONTROL_COMPACT))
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
                LINE_H_SMALL,
            ));
            if !disabled {
                button = button.on_press(move |s: &mut State| {
                    s.automation_run_rerun(index);
                });
            }
            el.child(button)
        })
        .then_if(!show_rerun && rerun_w > 0.0, |el| {
            el.child(row().size(Size::Fixed(rerun_w), Size::Fixed(CONTROL_COMPACT)))
        })
        .child(
            row()
                .size(Size::Fixed(open_w), Size::Fixed(CONTROL))
                .center()
                .child(
                    checkable_button(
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
