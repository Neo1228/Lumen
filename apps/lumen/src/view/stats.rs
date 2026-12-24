//! Stats page: usage and cost by day, model and session with native bar charts, a date-range
//! filter and CSV export.

use crate::state::i18n::Arg;
use crate::state::{DayStat, ModelStat, StatsSnapshot};
use crate::view::i18n::{tr, tr_args};
use crate::view::pages::{ToolPill, bar, pill_toolbar};
use crate::view::prelude::*;
use crate::view::text::{fit_text, format_tokens, text_width_px};
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, accent, cyan, dim, divider, fg_text, green, muted, red,
};
use crate::view::theme::{RADIUS_LG, RADIUS_MD, RADIUS_XS};
use crate::view::widgets::{fixed_label, fixed_label_medium, fixed_label_semibold, spacer};

const BLOCK_GAP: f32 = 12.0;
const CARD_PAD: f32 = 14.0;
const CARD_PAD_Y: f32 = 10.0;
const CARD_GAP: f32 = 6.0;
/// Title, values, bars, date range and note: five rows and the four gaps between them.
const CHART_CARD_H: f32 =
    CARD_PAD_Y * 2.0 + CARD_TITLE_H + 18.0 + CHART_H + CHART_LABEL_H + 16.0 + CARD_GAP * 4.0;
const TOKEN_CARD_H: f32 =
    CARD_PAD_Y * 2.0 + CARD_TITLE_H + 18.0 + CHART_H + CHART_LABEL_H + 24.0 + CARD_GAP * 6.0;
const CARD_TITLE_H: f32 = 22.0;
const CHART_H: f32 = 116.0;
const CHART_LABEL_H: f32 = 18.0;
const SUMMARY_H: f32 = 84.0;
const TOOLBAR_H: f32 = 38.0;
const MODEL_ROW_H: f32 = 42.0;
const SESSION_ROW_H: f32 = 44.0;

fn line(text: impl Into<String>, size: f32, color: Color, h: f32) -> El {
    El::text(text, size, color)
        .fit_content()
        .height(Size::Fixed(h))
}

fn card(key: String, width: f32, height: f32, rows: Vec<El>) -> El {
    col()
        .key(key)
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().panel_surface)
        .border(t().border, 1.0)
        .radius(RADIUS_LG)
        .padding(Edges::xy(CARD_PAD, CARD_PAD_Y))
        .gap(CARD_GAP)
        .children(rows)
}

pub(super) fn stats_body(state: &State, width: f32) -> (El, f32) {
    let snapshot = state.stats_snapshot();
    let mut blocks: Vec<El> = Vec::new();
    let mut total = 0.0_f32;

    blocks.push(toolbar(state, width, &snapshot));
    total += TOOLBAR_H + BLOCK_GAP;

    blocks.push(summary_row(width, &snapshot));
    total += SUMMARY_H + BLOCK_GAP;

    let (external, external_h) = external_usage_card(state, width);
    blocks.push(external);
    total += external_h + BLOCK_GAP;

    if snapshot.days.is_empty() {
        let h = 120.0;
        blocks.push(empty_card(width, h));
        total += h + BLOCK_GAP;
    } else {
        blocks.push(daily_chart_card(width, &snapshot, TOKEN_CARD_H));
        total += TOKEN_CARD_H + BLOCK_GAP;
        blocks.push(cost_chart_card(width, &snapshot, CHART_CARD_H));
        total += CHART_CARD_H + BLOCK_GAP;
    }

    let model_rows = snapshot.models.len().max(1);
    let models_h = CARD_PAD_Y * 2.0 + CARD_TITLE_H + model_rows as f32 * (MODEL_ROW_H + CARD_GAP);
    blocks.push(models_card(width, &snapshot, models_h));
    total += models_h + BLOCK_GAP;

    let session_rows = snapshot.sessions.len().clamp(1, 50);
    let sessions_h =
        CARD_PAD_Y * 2.0 + CARD_TITLE_H + session_rows as f32 * (SESSION_ROW_H + CARD_GAP);
    blocks.push(sessions_card(width, &snapshot, sessions_h));
    total += sessions_h + BLOCK_GAP + 8.0;

    let body = col()
        .key("stats.body")
        .size(Size::Fixed(width), Size::Fixed(total))
        .gap(BLOCK_GAP)
        .children(blocks);
    (body, total)
}

fn toolbar(state: &State, width: f32, snapshot: &StatsSnapshot) -> El {
    let range = state.stats_range();
    let export_note = if snapshot.turns == 0 {
        tr("stats.no_turns")
    } else {
        tr_args(
            "stats.turns_summary",
            &[
                ("turns", Arg::Usize(snapshot.turns as usize)),
                (
                    "tokens",
                    Arg::Str(format_tokens(snapshot.total_tokens()).as_str()),
                ),
                ("cost", Arg::Str(format_cost(snapshot.cost).as_str())),
            ],
        )
    };
    let mut pills: Vec<ToolPill> = crate::state::StatsRange::ALL
        .iter()
        .map(|option| {
            let option = *option;
            ToolPill::new(
                range_label(option),
                format!("stats.range.{}", option.short_label()),
                48.0,
                option == range,
                move |s: &mut State| s.set_stats_range(option),
            )
        })
        .collect();
    pills.push(
        ToolPill::new(
            tr("stats.export_csv"),
            "stats.export",
            96.0,
            false,
            |s: &mut State| {
                s.export_stats_csv();
            },
        )
        .trailing(),
    );
    pill_toolbar(
        state,
        "stats.toolbar",
        width,
        TOOLBAR_H,
        pills,
        Some((export_note, FS_SMALL, muted(), 18.0)),
    )
}

/// The word on a range pill: "All" from the catalog, the day counts in the language's unit.
fn range_label(range: crate::state::StatsRange) -> String {
    let label = range.short_label();
    label.strip_suffix('d').map_or_else(
        || crate::state::i18n::tr_source(label),
        |n| tr_args("settings_a.stats.range_days", &[("n", Arg::Str(n))]),
    )
}

fn summary_row(width: f32, snapshot: &StatsSnapshot) -> El {
    let card_w = ((width - BLOCK_GAP * 3.0) / 4.0).max(90.0);
    let items: [(String, String, Color); 4] = [
        (
            tr("stats.tokens"),
            format_tokens(snapshot.total_tokens()),
            fg_text(),
        ),
        (
            tr("stats.cost"),
            format!("${}", format_cost(snapshot.cost)),
            fg_text(),
        ),
        (tr("stats.turns"), snapshot.turns.to_string(), fg_text()),
        (
            tr("stats.sessions"),
            snapshot.session_count.to_string(),
            fg_text(),
        ),
    ];
    // Narrow cards give up padding before their numbers ellipsise.
    let pad_x = if card_w < 110.0 { 8.0 } else { 14.0 };
    let mut row_el = row()
        .key("stats.summary")
        .size(Size::Fixed(width), Size::Fixed(SUMMARY_H))
        .gap(BLOCK_GAP);
    for (index, (label, value, tone)) in items.into_iter().enumerate() {
        row_el = row_el.child(
            col()
                .key(format!("stats.summary.{index}"))
                .size(Size::Fixed(card_w), Size::Fixed(SUMMARY_H))
                .fill(t().panel_surface)
                .border(t().border, 1.0)
                .radius(RADIUS_LG)
                .padding(Edges::xy(pad_x, 10.0))
                .gap(4.0)
                .child(fixed_label(
                    &fit_text(&label, FS_TINY, card_w - pad_x * 2.0, false),
                    FS_TINY,
                    muted(),
                    16.0,
                ))
                .child(fixed_label_semibold(
                    &fit_text(&value, 20.0, card_w - pad_x * 2.0, true),
                    20.0,
                    tone,
                    28.0,
                )),
        );
    }
    row_el
}

fn external_usage_card(state: &State, width: f32) -> (El, f32) {
    let inner_w = width - CARD_PAD * 2.0;
    let usage = state.agent_history_usage();
    let prefs = state.agent_history_prefs();
    let sessions = state.agent_history_sessions().len();
    let mut lines: Vec<El> = Vec::new();
    let push = |lines: &mut Vec<El>, text: String, color: Color| {
        lines.push(line(
            fit_text(&text, FS_SMALL, inner_w, false),
            FS_SMALL,
            color,
            18.0,
        ));
    };
    if prefs.enabled.is_empty() {
        let message = tr("stats.agent_no_sources");
        push(&mut lines, message.clone(), muted());
        if let Some((open, _)) = crate::view::settings::fields::open_pane_button(
            state,
            "stats.agent.open_pane",
            &message,
            24.0,
        ) {
            lines.push(open);
        }
    } else {
        push(
            &mut lines,
            tr_args(
                "stats.agent_total",
                &[
                    (
                        "tokens",
                        Arg::Str(format_tokens(usage.totals.total()).as_str()),
                    ),
                    (
                        "cost",
                        Arg::Str(format!("${}", format_cost(usage.cost_usd)).as_str()),
                    ),
                ],
            ),
            fg_text(),
        );
        push(
            &mut lines,
            tr_args(
                "a11y_i18n.plural.stats.agent_active_days",
                &[("n", Arg::Usize(usage.active_days))],
            ),
            muted(),
        );
        push(
            &mut lines,
            tr_args(
                "stats.agent_cache_share",
                &[(
                    "pct",
                    Arg::Str(&format!("{}", (usage.cache_share * 100.0).round() as i64)),
                )],
            ),
            muted(),
        );
        if let Some(best) = &usage.best_day {
            push(
                &mut lines,
                tr_args("stats.agent_best_day", &[("day", Arg::Str(best.as_str()))]),
                muted(),
            );
        }
        for provider in &usage.providers {
            push(
                &mut lines,
                format!(
                    "{}: {}",
                    provider.source.label(),
                    tr_args(
                        "stats.agent_provider_row",
                        &[
                            (
                                "tokens",
                                Arg::Str(format_tokens(provider.tokens.total()).as_str()),
                            ),
                            (
                                "cost",
                                Arg::Str(format!("${}", format_cost(provider.cost_usd)).as_str())
                            ),
                            ("events", Arg::Str(&provider.events.to_string())),
                        ],
                    )
                ),
                fg_text(),
            );
        }
        if !usage.unpriced_models.is_empty() {
            push(
                &mut lines,
                tr_args(
                    "stats.agent_unpriced",
                    &[("models", Arg::Str(&usage.unpriced_models.join(", ")))],
                ),
                muted(),
            );
        }
        push(
            &mut lines,
            tr_args(
                "a11y_i18n.plural.stats.agent_sessions_indexed",
                &[("n", Arg::Usize(sessions))],
            ),
            muted(),
        );
        for limits in state.agent_history_limits() {
            let plan = limits.plan.as_deref().unwrap_or("plan");
            let text = if limits.status == "ok" {
                limits
                    .windows
                    .iter()
                    .map(|window| {
                        tr_args(
                            "shell.popovers.agent_rate",
                            &[
                                ("provider", Arg::Str(limits.provider.as_str())),
                                ("plan", Arg::Str(plan)),
                                (
                                    "percent",
                                    Arg::Str(&format!("{}", window.used_percent.round() as i64)),
                                ),
                            ],
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" · ")
            } else {
                limits.error.clone().unwrap_or_default()
            };
            if !text.is_empty() {
                push(&mut lines, text, muted());
            }
        }
    }
    let count = lines.len().max(1);
    let height = CARD_PAD_Y * 2.0 + CARD_TITLE_H + count as f32 * (18.0 + CARD_GAP);
    let mut rows: Vec<El> = vec![
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(CARD_TITLE_H))
            .align(Align::Center)
            .gap(8.0)
            .child(fixed_label_semibold(
                &tr("stats.agent_external"),
                FS_LABEL,
                fg_text(),
                20.0,
            ))
            .child(spacer())
            .child(fixed_label(
                &tr_args(
                    "a11y_i18n.plural.stats.agent_sessions_indexed",
                    &[("n", Arg::Usize(sessions))],
                ),
                FS_TINY,
                muted(),
                16.0,
            )),
    ];
    rows.extend(lines);
    (
        card("stats.external".to_owned(), width, height, rows),
        height,
    )
}

fn empty_card(width: f32, height: f32) -> El {
    card(
        "stats.empty".to_owned(),
        width,
        height,
        vec![
            fixed_label_semibold(&tr("stats.empty_title"), FS_BODY, fg_text(), 22.0),
            line(tr("stats.empty_detail"), FS_SMALL, muted(), 18.0),
        ],
    )
}

/// Days shown in the charts (newest window when the range has more).
fn chart_days(snapshot: &StatsSnapshot) -> &[DayStat] {
    let days = &snapshot.days;
    if days.len() > 30 {
        &days[days.len() - 30..]
    } else {
        days.as_slice()
    }
}

/// Widest a day's bar is drawn inside its column.
const CHART_BAR_MAX_W: f32 = 44.0;

fn daily_chart_card(width: f32, snapshot: &StatsSnapshot, height: f32) -> El {
    let inner_w = width - CARD_PAD * 2.0;
    let days = chart_days(snapshot);
    let count = days.len().max(1);
    let gap = if count > 14 { 2.0 } else { 6.0 };
    let bar_w = ((inner_w - 8.0 - gap * count.saturating_sub(1) as f32) / count as f32)
        .floor()
        .max(3.0);
    let fill_w = bar_w.min(CHART_BAR_MAX_W);
    let max = snapshot.max_day_tokens().max(1) as f32;
    let input_color = crate::view::brand::USAGE_INPUT;
    let output_color = crate::view::brand::USAGE_OUTPUT;
    let cache_color = crate::view::brand::USAGE_CACHE;
    let mut values = row()
        .key("stats.chart.tokens.values")
        .size(Size::Fixed(inner_w), Size::Fixed(18.0))
        .align(Align::End)
        .gap(gap);
    let mut chart = row()
        .key("stats.chart.tokens")
        .size(Size::Fixed(inner_w), Size::Fixed(CHART_H))
        .align(Align::End)
        .gap(gap);
    let mut labels = row()
        .key("stats.chart.tokens.labels")
        .size(Size::Fixed(inner_w), Size::Fixed(CHART_LABEL_H))
        .align(Align::Center)
        .gap(gap);
    let label_every = count.div_ceil(6).max(1);
    let scale = (CHART_H - 8.0) / max;
    for (index, day) in days.iter().enumerate() {
        let total = day.total_tokens();
        let seg_h = |value: u64| -> f32 {
            if value == 0 {
                0.0
            } else {
                (value as f32 * scale).round().max(2.0)
            }
        };
        let mut stack = col()
            .size(Size::Fixed(bar_w), Size::Fixed(CHART_H))
            .justify(Justify::End)
            .align(Align::Center)
            .radius(RADIUS_XS)
            .clip();
        if total > 0 {
            let cache_h = seg_h(day.cached);
            let output_h = seg_h(day.output);
            let input_h = seg_h(day.input);
            if cache_h > 0.0 {
                stack = stack.child(
                    row()
                        .size(Size::Fixed(fill_w), Size::Fixed(cache_h))
                        .fill(cache_color),
                );
            }
            if output_h > 0.0 {
                stack = stack.child(
                    row()
                        .size(Size::Fixed(fill_w), Size::Fixed(output_h))
                        .fill(output_color),
                );
            }
            if input_h > 0.0 {
                stack = stack.child(
                    row()
                        .size(Size::Fixed(fill_w), Size::Fixed(input_h))
                        .fill(input_color),
                );
            }
        }
        chart = chart.child(stack);
        let value_label = if total > 0 {
            fit_text(&format_tokens(total), FS_TINY, bar_w.max(38.0), false)
        } else {
            String::new()
        };
        values = values.child(
            row()
                .size(Size::Fixed(bar_w), Size::Fixed(18.0))
                .justify(Justify::Center)
                .child(line(value_label, FS_TINY, muted(), 16.0)),
        );
        let label = if index % label_every == 0 || index + 1 == count {
            fit_text(&day.label, FS_TINY, bar_w.max(38.0), false)
        } else {
            String::new()
        };
        labels = labels.child(
            row()
                .size(Size::Fixed(bar_w), Size::Fixed(CHART_LABEL_H))
                .justify(Justify::Center)
                .child(line(label, FS_TINY, dim(), 16.0)),
        );
    }
    let mut legend = row()
        .key("stats.chart.tokens.legend")
        .size(Size::Fixed(inner_w), Size::Fixed(24.0))
        .align(Align::Center)
        .gap(6.0);
    for (label, color) in [
        (tr("stats.legend.input"), input_color),
        (tr("stats.legend.output"), output_color),
        (tr("stats.legend.cache_read"), cache_color),
    ] {
        let label_w = text_width_px(&label, FS_SMALL, false) + 1.0;
        legend = legend.child(
            row()
                .size(Size::Fixed(label_w + 34.0), Size::Fixed(24.0))
                .fill(t().accent)
                .radius(RADIUS_MD)
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .gap(6.0)
                .child(
                    row()
                        .size(Size::Fixed(8.0), Size::Fixed(8.0))
                        .fill(color)
                        .radius(RADIUS_XS),
                )
                .child(fixed_label_medium(&label, FS_SMALL, fg_text(), 17.0)),
        );
    }
    let max_label = tr_args(
        "stats.tokens_peak",
        &[("value", Arg::Str(&format_tokens(snapshot.max_day_tokens())))],
    );
    card(
        "stats.daily.tokens".to_owned(),
        width,
        height,
        vec![
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(CARD_TITLE_H))
                .align(Align::Center)
                .gap(8.0)
                .child(fixed_label_semibold(
                    &tr("stats.tokens_per_day"),
                    FS_LABEL,
                    fg_text(),
                    20.0,
                ))
                .child(spacer())
                .child(fixed_label(&max_label, FS_TINY, muted(), 16.0)),
            values,
            chart,
            labels,
            legend,
        ],
    )
}

fn cost_chart_card(width: f32, snapshot: &StatsSnapshot, height: f32) -> El {
    let inner_w = width - CARD_PAD * 2.0;
    let days = chart_days(snapshot);
    let count = days.len().max(1);
    let gap = if count > 14 { 2.0 } else { 6.0 };
    let bar_w = ((inner_w - gap * count.saturating_sub(1) as f32) / count as f32)
        .floor()
        .max(3.0);
    let max = snapshot.max_day_cost().max(f64::EPSILON) as f32;
    let mut chart = row()
        .key("stats.chart.cost")
        .size(Size::Fixed(inner_w), Size::Fixed(CHART_H))
        .align(Align::End)
        .gap(gap);
    let mut values = row()
        .key("stats.chart.cost.values")
        .size(Size::Fixed(inner_w), Size::Fixed(18.0))
        .align(Align::End)
        .gap(gap);
    for day in days {
        let value = if day.cost > 0.0 {
            fit_text(
                &format!("${}", format_cost(day.cost)),
                FS_TINY,
                bar_w.max(38.0),
                false,
            )
        } else {
            String::new()
        };
        values = values.child(
            row()
                .size(Size::Fixed(bar_w), Size::Fixed(18.0))
                .justify(Justify::Center)
                .child(line(value, FS_TINY, muted(), 16.0)),
        );
        let frac = (day.cost as f32 / max).clamp(0.0, 1.0);
        let h = (frac * (CHART_H - 8.0))
            .round()
            .max(if day.cost > 0.0 { 2.0 } else { 1.0 });
        let color = if day.cost > 0.0 { green() } else { divider() };
        chart = chart.child(
            col()
                .size(Size::Fixed(bar_w), Size::Fixed(CHART_H))
                .justify(Justify::End)
                .align(Align::Center)
                .child(bar(bar_w.min(CHART_BAR_MAX_W), h, color)),
        );
    }
    let peak = tr_args(
        "stats.cost_peak",
        &[("value", Arg::Str(&format_cost(snapshot.max_day_cost())))],
    );
    card(
        "stats.daily.cost".to_owned(),
        width,
        height,
        vec![
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(CARD_TITLE_H))
                .align(Align::Center)
                .gap(8.0)
                .child(fixed_label_semibold(
                    &tr("stats.cost_per_day"),
                    FS_LABEL,
                    fg_text(),
                    20.0,
                ))
                .child(spacer())
                .child(fixed_label(&peak, FS_TINY, muted(), 16.0)),
            values,
            chart,
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(CHART_LABEL_H))
                .align(Align::Center)
                .child(line(
                    tr_args(
                        "stats.range_to",
                        &[
                            (
                                "first",
                                Arg::Str(days.first().map_or("", |d| d.label.as_str())),
                            ),
                            (
                                "last",
                                Arg::Str(days.last().map_or("", |d| d.label.as_str())),
                            ),
                        ],
                    ),
                    FS_TINY,
                    dim(),
                    16.0,
                )),
            line(tr("stats.usd_note"), FS_TINY, dim(), 16.0),
        ],
    )
}

fn models_card(width: f32, snapshot: &StatsSnapshot, height: f32) -> El {
    let inner_w = width - CARD_PAD * 2.0;
    let max = snapshot.max_model_tokens().max(1) as f32;
    let mut rows: Vec<El> = vec![
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(CARD_TITLE_H))
            .align(Align::Center)
            .gap(8.0)
            .child(fixed_label_semibold(
                &tr("stats.by_model"),
                FS_LABEL,
                fg_text(),
                20.0,
            ))
            .child(spacer())
            .child(fixed_label(
                &tr_args(
                    "stats.model_count",
                    &[("n", Arg::Usize(snapshot.models.len()))],
                ),
                FS_TINY,
                muted(),
                16.0,
            )),
    ];
    if snapshot.models.is_empty() {
        rows.push(line(tr("stats.model_none"), FS_SMALL, muted(), 24.0));
    } else {
        for (index, model) in snapshot.models.iter().enumerate() {
            rows.push(model_row(index, inner_w, model, max));
        }
    }
    card("stats.models".to_owned(), width, height, rows)
}

fn model_row(index: usize, width: f32, model: &ModelStat, max: f32) -> El {
    let bar_w = (width * 0.26).clamp(60.0, 220.0).round();
    let fill_w = (bar_w * (model.total_tokens() as f32 / max))
        .round()
        .clamp(2.0, bar_w);
    let name = if model.provider.is_empty() {
        model.label.clone()
    } else {
        format!("{} · {}", model.provider, model.label)
    };
    col()
        .key(format!("stats.model.{index}"))
        .size(Size::Fixed(width), Size::Fixed(MODEL_ROW_H))
        .gap(4.0)
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(20.0))
                .align(Align::Center)
                .gap(8.0)
                .child(fixed_label_medium(
                    &fit_text(
                        &name,
                        FS_BODY,
                        (width - 64.0 - 40.0 - 16.0).max(80.0),
                        false,
                    ),
                    FS_BODY,
                    fg_text(),
                    18.0,
                ))
                .child(spacer())
                .child(
                    row()
                        .size(Size::Fixed(64.0), Size::Fixed(17.0))
                        .justify(Justify::End)
                        .child(fixed_label(
                            &tr_args(
                                "stats.tok",
                                &[("value", Arg::Str(&format_tokens(model.total_tokens())))],
                            ),
                            FS_SMALL,
                            fg_text(),
                            17.0,
                        )),
                )
                .child(
                    row()
                        .size(Size::Fixed(40.0), Size::Fixed(17.0))
                        .justify(Justify::End)
                        .child(fixed_label(
                            &format!("${}", format_cost(model.cost)),
                            FS_SMALL,
                            green(),
                            17.0,
                        )),
                ),
        )
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(16.0))
                .align(Align::Center)
                .gap(8.0)
                .child(bar(bar_w, 8.0, divider()).align(Align::Start).child(bar(
                    fill_w.min(bar_w),
                    8.0,
                    accent(),
                )))
                .child(fixed_label(
                    &fit_text(
                        &tr_args(
                            "stats.model_usage",
                            &[
                                ("input", Arg::Str(format_tokens(model.input).as_str())),
                                ("output", Arg::Str(format_tokens(model.output).as_str())),
                                ("cached", Arg::Str(format_tokens(model.cached).as_str())),
                                ("turns", Arg::Usize(model.turns as usize)),
                            ],
                        ),
                        FS_TINY,
                        (width - bar_w - 8.0).max(40.0),
                        false,
                    ),
                    FS_TINY,
                    muted(),
                    16.0,
                )),
        )
}

fn sessions_card(width: f32, snapshot: &StatsSnapshot, height: f32) -> El {
    let inner_w = width - CARD_PAD * 2.0;
    let mut rows: Vec<El> = vec![
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(CARD_TITLE_H))
            .align(Align::Center)
            .gap(8.0)
            .child(fixed_label_semibold(
                &tr("stats.by_session"),
                FS_LABEL,
                fg_text(),
                20.0,
            ))
            .child(spacer())
            .child(fixed_label(
                &tr_args(
                    "stats.shown_n",
                    &[("n", Arg::Usize(snapshot.sessions.len().min(50)))],
                ),
                FS_TINY,
                muted(),
                16.0,
            )),
    ];
    if snapshot.sessions.is_empty() {
        rows.push(line(tr("stats.sessions_none"), FS_SMALL, muted(), 24.0));
    } else {
        for (index, session) in snapshot.sessions.iter().take(50).enumerate() {
            let title = if session.title.trim().is_empty() {
                tr("stats.untitled")
            } else {
                session.title.clone()
            };
            let tok_text = tr_args(
                "stats.tok",
                &[("value", Arg::Str(format_tokens(session.tokens).as_str()))],
            );
            let cost_text = format!("${}", format_cost(session.cost));
            let usage_text = tr_args(
                "stats.session_usage",
                &[
                    ("input", Arg::Str(format_tokens(session.input).as_str())),
                    ("output", Arg::Str(format_tokens(session.output).as_str())),
                    ("cached", Arg::Str(format_tokens(session.cached).as_str())),
                ],
            );
            let tok_w = 64.0;
            let cost_w = 40.0;
            let usage_w = 169.0;
            let tail_w = tok_w + cost_w + 20.0;
            // The token breakdown yields first when the card is narrow.
            let show_usage = (session.output > 0 || session.input > 0 || session.cached > 0)
                && inner_w - tail_w - usage_w >= 160.0;
            let title_w =
                (inner_w - tail_w - if show_usage { usage_w } else { 0.0 } - 10.0).max(48.0);
            let mut row_el = row()
                .key(format!("stats.session.{index}"))
                .size(Size::Fixed(inner_w), Size::Fixed(SESSION_ROW_H))
                .align(Align::Center)
                .gap(10.0)
                .padding(Edges::xy(0.0, 0.0))
                .child(
                    col()
                        .size(Size::Grow(1.0), Size::Fixed(36.0))
                        .justify(Justify::Center)
                        .gap(2.0)
                        .child(fixed_label_medium(
                            &fit_text(&title, FS_BODY, title_w, false),
                            FS_BODY,
                            fg_text(),
                            18.0,
                        ))
                        .child(
                            row()
                                .size(Size::Grow(1.0), Size::Fixed(16.0))
                                .gap(6.0)
                                .align(Align::Center)
                                .child(fixed_label(
                                    &fit_text(&session.model, FS_TINY, title_w, false),
                                    FS_TINY,
                                    muted(),
                                    15.0,
                                ))
                                .then_if(session.errors > 0, |el| {
                                    el.child(fixed_label(
                                        &tr_args(
                                            "stats.error_count",
                                            &[("n", Arg::Usize(session.errors))],
                                        ),
                                        FS_TINY,
                                        red(),
                                        15.0,
                                    ))
                                }),
                        ),
                );
            if show_usage {
                row_el = row_el.child(
                    row()
                        .size(Size::Fixed(usage_w), Size::Fixed(16.0))
                        .justify(Justify::End)
                        .child(fixed_label(&usage_text, FS_TINY, cyan(), 16.0)),
                );
            }
            row_el = row_el
                .child(
                    row()
                        .size(Size::Fixed(tok_w), Size::Fixed(17.0))
                        .justify(Justify::End)
                        .child(fixed_label(&tok_text, FS_SMALL, fg_text(), 17.0)),
                )
                .child(
                    row()
                        .size(Size::Fixed(cost_w), Size::Fixed(17.0))
                        .justify(Justify::End)
                        .child(fixed_label(&cost_text, FS_SMALL, green(), 17.0)),
                );
            rows.push(row_el);
        }
    }
    card("stats.sessions".to_owned(), width, height, rows)
}

fn format_cost(cost: f64) -> String {
    if cost == 0.0 {
        "0.00".to_owned()
    } else if cost < 0.01 {
        format!("{cost:.4}")
    } else {
        format!("{cost:.2}")
    }
}
