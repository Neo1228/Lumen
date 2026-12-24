//! Right-sidebar Checks panel: CI checks for a pull/merge request selector.

use crate::icons::{self, AppIcon};
use crate::state::CheckLog;
use crate::state::i18n::Arg;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::ICON_MD;
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, edges, fg_text, green, muted, red, sidebar_surface,
};
use crate::view::widgets::{icon_button, loading_row, spacer};

const CHECK_ROW_H: f32 = 46.0;

pub(in crate::view) fn inspector_checks_header(state: &State, width: f32) -> El {
    let checks = state.forge_checks();
    let controls_inset = if cfg!(not(target_os = "macos")) {
        crate::view::theme::WINDOW_CONTROLS_W
    } else {
        0.0
    };
    let title_w = (width - controls_inset - 78.0).max(60.0);
    row()
        .size(Size::Grow(1.0), Size::Fixed(35.0))
        .fill(sidebar_surface())
        .padding(edges(10.0, 0.0, 10.0 + controls_inset, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(28.0))
                .align(Align::Center)
                .gap(6.0)
                .child(El::icon(icons::svg(AppIcon::ListChecks), ICON_MD, muted()))
                .child(
                    El::text(
                        fit_text(
                            &tr_args(
                                "forge.checks.title",
                                &[("selector", Arg::Str(&checks.selector))],
                            ),
                            FS_SMALL,
                            title_w - 24.0,
                            true,
                        ),
                        FS_SMALL,
                        fg_text(),
                    )
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(16.0)),
                ),
        )
        .child(spacer())
        .child(
            icon_button(
                state,
                AppIcon::Refresh,
                "checks.refresh",
                &tr("forge.checks.refresh"),
                12.0,
                muted(),
            )
            .on_press(|s: &mut State| s.refresh_forge_checks()),
        )
        .child(
            icon_button(
                state,
                AppIcon::Close,
                "checks.close",
                &tr("forge.checks.close"),
                12.0,
                muted(),
            )
            .on_press(|s: &mut State| s.close_forge_checks()),
        )
}

/// Case-insensitive ASCII substring test without allocating a lowercased copy.
fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    let needle = needle.as_bytes();
    !needle.is_empty()
        && haystack
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle))
}

pub(in crate::view) fn inspector_checks_body(state: &State, width: f32, height: f32) -> El {
    let checks = state.forge_checks();
    let inner_w = (width - 20.0).max(80.0);
    let mut body = col()
        .key("checks.body")
        .role("list")
        .label(tr("forge.checks.checks"))
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(Edges::xy(10.0, 8.0))
        .gap(0.0)
        .clip();
    if let Some(log) = &checks.log {
        return body.child(log_view(state, log, inner_w, height - 16.0));
    }
    if checks.loading {
        body = body.child(loading_row(&tr("forge.checks.loading"), inner_w, 32.0));
        return body;
    }
    if let Some(error) = &checks.error {
        let mut err_col = col()
            .key("checks.error")
            .size(Size::Fixed(inner_w), Size::Fixed(64.0))
            .gap(4.0);
        err_col = err_col
            .child(
                El::text(tr("forge.checks.unavailable"), FS_SMALL, red())
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(16.0)),
            )
            .child(
                El::text(fit_text(error, FS_TINY, inner_w, false), FS_TINY, muted())
                    .fit_content()
                    .height(Size::Fixed(15.0)),
            );
        return body.child(err_col);
    }
    if checks.items.is_empty() {
        body = body.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(40.0))
                .align(Align::Center)
                .child(
                    El::text(tr("forge.checks.none"), FS_SMALL, muted())
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                ),
        );
        return body;
    }
    for (index, check) in checks.items.iter().enumerate() {
        let row_h = CHECK_ROW_H;
        let tone = check_tone(check);
        let status_color = tone.color();
        let row_el = row()
            .key(format!("checks.item.{index}"))
            .role("listitem")
            .label(tr_args(
                "forge.checks.item_aria",
                &[
                    ("name", Arg::Str(&check.name)),
                    (
                        "status",
                        Arg::Str(&crate::state::i18n::tr_source(&check.status)),
                    ),
                    (
                        "conclusion",
                        Arg::Str(&crate::state::i18n::tr_source(&check.conclusion)),
                    ),
                ],
            ))
            .size(Size::Fixed(inner_w), Size::Fixed(row_h))
            .gap(8.0)
            .align(Align::Center)
            .child(El::icon(icons::svg(tone.icon()), ICON_MD, status_color))
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(38.0))
                    .justify(Justify::Center)
                    .gap(2.0)
                    .child(
                        El::text(
                            crate::view::inspector::fit_path::fit_middle(
                                &check.name,
                                FS_BODY,
                                inner_w - 90.0 - 22.0,
                                true,
                            ),
                            FS_BODY,
                            fg_text(),
                        )
                        .medium()
                        .size(Size::Fixed((inner_w - 112.0).max(0.0)), Size::Fixed(18.0)),
                    )
                    .child(
                        El::text(
                            fit_text(&tone.label(), FS_TINY, inner_w - 90.0 - 22.0, false),
                            FS_TINY,
                            status_color,
                        )
                        .size(Size::Fixed((inner_w - 112.0).max(0.0)), Size::Fixed(16.0)),
                    ),
            );
        let row_el = if tone == CheckTone::Failed {
            row_el.child(
                icon_button(
                    state,
                    AppIcon::Sparkles,
                    &format!("checks.fix.{index}"),
                    &tr("review_loop.check.fix"),
                    13.0,
                    muted(),
                )
                .on_press(move |s: &mut State| s.ask_agent_about_check(index)),
            )
        } else {
            row_el
        };
        let row_el = if check.url.is_empty() {
            row_el
        } else {
            let row_el = if checks.can_log {
                row_el.on_press(move |s: &mut State| s.open_check_log(index))
            } else {
                row_el
            };
            row_el.child(
                El::text(fit_text("↗", FS_TINY, 14.0, false), FS_TINY, muted())
                    .fit_content()
                    .height(Size::Fixed(16.0)),
            )
        };
        body = body.child(row_el);
    }
    body
}

const LOG_HEAD_H: f32 = 28.0;
const LOG_LINE_H: f32 = 15.0;

/// The log tail of one check, with its back and paging buttons.
fn log_view(state: &State, log: &CheckLog, width: f32, height: f32) -> El {
    let fit = (((height - LOG_HEAD_H) / LOG_LINE_H).floor().max(1.0)) as usize;
    let page = fit.saturating_sub(1).max(1) as isize;
    let button =
        |icon, key: &str, label: &str| icon_button(state, icon, key, &tr(label), 12.0, muted());
    let head = row()
        .size(Size::Fixed(width), Size::Fixed(LOG_HEAD_H))
        .gap(4.0)
        .align(Align::Center)
        .child(
            button(
                AppIcon::ChevronLeft,
                "checks.log.back",
                "git.forge.checks.log_back",
            )
            .on_press(|s: &mut State| s.close_check_log()),
        )
        .child(
            El::text(
                fit_text(&log.name, FS_SMALL, width - 90.0, true),
                FS_SMALL,
                fg_text(),
            )
            .medium()
            .fit_content()
            .height(Size::Fixed(16.0)),
        )
        .child(spacer())
        .child(
            button(AppIcon::Sparkles, "checks.log.fix", "review_loop.check.fix")
                .on_press(|s: &mut State| s.ask_agent_about_check_log()),
        )
        .child(
            button(
                AppIcon::ChevronUp,
                "checks.log.older",
                "git.forge.checks.log_older",
            )
            .on_press(move |s: &mut State| s.scroll_check_log(page)),
        )
        .child(
            button(
                AppIcon::ChevronDown,
                "checks.log.newer",
                "git.forge.checks.log_newer",
            )
            .on_press(move |s: &mut State| s.scroll_check_log(-page)),
        );
    let view = col()
        .key("checks.log")
        .size(Size::Fixed(width), Size::Fixed(height))
        .clip()
        .child(head);
    if log.loading {
        return view.child(loading_row(
            &tr("git.forge.checks.log_loading"),
            width,
            32.0,
        ));
    }
    let note = |text: String, color| {
        El::text(fit_text(&text, FS_TINY, width, false), FS_TINY, color)
            .fit_content()
            .height(Size::Fixed(LOG_LINE_H))
    };
    if let Some(error) = &log.error {
        return view
            .child(note(tr("git.forge.checks.log_failed"), red()))
            .child(note(error.clone(), muted()));
    }
    if log.lines.is_empty() {
        return view.child(note(tr("git.forge.checks.log_empty"), muted()));
    }
    // Keep a full page on screen when scrolled to the first line.
    let back = log.back.min(log.lines.len().saturating_sub(fit));
    let end = log.lines.len() - back;
    log.lines[end.saturating_sub(fit)..end]
        .iter()
        .fold(view, |view, line| {
            view.child(
                El::mono(fit_text(line, FS_TINY, width, false), FS_TINY, fg_text())
                    .fit_content()
                    .height(Size::Fixed(LOG_LINE_H)),
            )
        })
}

/// How one CI check stands, from the status and conclusion words of any forge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::view) enum CheckTone {
    Passed,
    Failed,
    Cancelled,
    Running,
    Queued,
    Skipped,
}

pub(in crate::view) fn check_tone(check: &lumen_integrations::forge::CheckItem) -> CheckTone {
    let has = |needle: &str| {
        contains_ascii_ci(&check.conclusion, needle) || contains_ascii_ci(&check.status, needle)
    };
    if contains_ascii_ci(&check.conclusion, "success") || has("passed") {
        CheckTone::Passed
    } else if ["fail", "error", "timed_out"]
        .iter()
        .any(|needle| contains_ascii_ci(&check.conclusion, needle))
    {
        CheckTone::Failed
    } else if contains_ascii_ci(&check.conclusion, "cancel") {
        CheckTone::Cancelled
    } else if ["progress", "running"].iter().any(|needle| has(needle)) {
        CheckTone::Running
    } else if ["queued", "pending", "waiting", "requested"]
        .iter()
        .any(|needle| has(needle))
    {
        CheckTone::Queued
    } else {
        CheckTone::Skipped
    }
}

impl CheckTone {
    pub(in crate::view) fn label(self) -> String {
        tr(match self {
            Self::Passed => "forge.check.passed",
            Self::Failed => "forge.check.failed",
            Self::Cancelled => "forge.check.cancelled",
            Self::Running => "forge.check.running",
            Self::Queued => "forge.check.queued",
            Self::Skipped => "forge.check.skipped",
        })
    }

    pub(in crate::view) fn color(self) -> Color {
        match self {
            Self::Passed => green(),
            Self::Failed => red(),
            Self::Running => crate::view::theme::yellow(),
            Self::Cancelled | Self::Queued | Self::Skipped => muted(),
        }
    }

    pub(in crate::view) fn icon(self) -> AppIcon {
        match self {
            Self::Passed => AppIcon::Check,
            Self::Failed => AppIcon::Close,
            Self::Running => AppIcon::Refresh,
            Self::Queued => AppIcon::CircleDot,
            Self::Cancelled | Self::Skipped => AppIcon::Minus,
        }
    }
}
