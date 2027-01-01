//! The card with the usage of other agents' history.

use crate::view::theme::CONTROL_COMPACT;
use super::*;
use lumen_core::pricing::format_usd;
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::LINE_H_BODY;

pub(super) fn external_usage_card(state: &State, width: f32) -> (El, f32) {
    let inner_w = width - CARD_PAD * 2.0;
    let usage = state.agent_history_usage();
    let prefs = state.agent_history_prefs();
    let sessions = state.agent_history_sessions().len();
    let mut lines: Vec<El> = Vec::new();
    // Height of rows that are taller than a text line.
    let mut extra = 0.0;
    let push = |lines: &mut Vec<El>, text: String, color: Color| {
        lines.push(line(
            fit_text(&text, FS_SMALL, inner_w, false),
            FS_SMALL,
            color,
            LINE_H_BODY,
        ));
    };
    let busy = !prefs.enabled.is_empty() && state.agent_history_busy();
    if busy {
        push(&mut lines, tr("chat_agents.history_cli.reading"), muted());
    }
    if busy && sessions == 0 {
        // Zero totals during the first scan would read as "no data".
    } else if prefs.enabled.is_empty() {
        let message = tr("stats.agent_no_sources");
        push(&mut lines, message.clone(), muted());
        if let Some((open, _)) = crate::view::settings::fields::open_pane_button(
            state,
            "stats.agent.open_pane",
            &message,
            CONTROL_COMPACT,
        ) {
            lines.push(open);
            extra = CONTROL_COMPACT - LINE_H_BODY;
        }
    } else {
        for (text, color) in usage_lines(usage) {
            push(&mut lines, text, color);
        }
        for text in limit_lines(state) {
            push(&mut lines, text, muted());
        }
    }
    let count = lines.len().max(1);
    let height = CARD_PAD_Y * 2.0 + CARD_TITLE_H + count as f32 * (LINE_H_BODY + CARD_GAP) + extra;
    let mut rows: Vec<El> = vec![
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(CARD_TITLE_H))
            .align(Align::Center)
            .gap(SPACE_MD)
            .child(fixed_label_semibold(
                &tr("stats.agent_external"),
                FS_SMALL,
                fg_text(),
                LINE_H_BODY,
            ))
            .child(spacer())
            // A zero count next to "enable a source" says nothing.
            .children((sessions > 0 || !prefs.enabled.is_empty()).then(|| {
                fixed_label(
                    &tr_args(
                        "a11y_i18n.plural.stats.agent_sessions_indexed",
                        &[("n", Arg::Usize(sessions))],
                    ),
                    FS_CAPTION,
                    muted(),
                    LINE_H_SMALL,
                )
            })),
    ];
    rows.extend(lines);
    (
        card("stats.external".to_owned(), width, height, rows),
        height,
    )
}

/// The totals, the best day, one line per source and the models without a price.
fn usage_lines(usage: &lumen_agent_history::UsageReport) -> Vec<(String, Color)> {
    let mut out = Vec::new();
    out.push((
        tr_args(
            "stats.agent_total",
            &[
                (
                    "tokens",
                    Arg::Str(format_tokens(usage.totals.total()).as_str()),
                ),
                ("cost", Arg::Str(format_usd(usage.cost_usd).as_str())),
            ],
        ),
        fg_text(),
    ));
    out.push((
        tr_args(
            "a11y_i18n.plural.stats.agent_active_days",
            &[("n", Arg::Usize(usage.active_days))],
        ),
        muted(),
    ));
    out.push((
        tr_args(
            "stats.agent_cache_share",
            &[(
                "pct",
                Arg::Str(&format!("{}", (usage.cache_share * 100.0).round() as i64)),
            )],
        ),
        muted(),
    ));
    if let Some(best) = &usage.best_day {
        out.push((
            tr_args("stats.agent_best_day", &[("day", Arg::Str(best.as_str()))]),
            muted(),
        ));
    }
    for provider in &usage.providers {
        out.push((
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
                        ("cost", Arg::Str(format_usd(provider.cost_usd).as_str())),
                        ("events", Arg::Str(&provider.events.to_string())),
                    ],
                )
            ),
            fg_text(),
        ));
    }
    if !usage.unpriced_models.is_empty() {
        out.push((
            tr_args(
                "stats.agent_unpriced",
                &[("models", Arg::Str(&usage.unpriced_models.join(", ")))],
            ),
            muted(),
        ));
    }
    out
}

/// What is left of each plan, or why it could not be read.
fn limit_lines(state: &State) -> Vec<String> {
    state
        .agent_history_limits()
        .iter()
        .map(|limits| {
            let plan = limits.plan.as_deref().unwrap_or("plan");
            if limits.status == "ok" {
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
            }
        })
        .filter(|text| !text.is_empty())
        .collect()
}
