//! Right-sidebar Checks panel: CI checks for a pull/merge request selector.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, edges, fg_text, green, muted, red, sidebar_surface,
};
use crate::view::widgets::{icon_button, spacer};

const CHECK_ROW_H: f32 = 46.0;

pub(in crate::view) fn inspector_checks_header(state: &State, width: f32) -> El {
    let checks = state.forge_checks();
    let controls_inset = if cfg!(not(target_os = "macos")) {
        132.0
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
                .child(El::icon(icons::svg(AppIcon::ListChecks), 14.0, muted()))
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
    if checks.loading {
        body = body.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(32.0))
                .align(Align::Center)
                .child(
                    El::text(tr("forge.checks.loading"), FS_SMALL, muted())
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                ),
        );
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
                    ("status", Arg::Str(&check.status)),
                    ("conclusion", Arg::Str(&check.conclusion)),
                ],
            ))
            .size(Size::Fixed(inner_w), Size::Fixed(row_h))
            .gap(8.0)
            .align(Align::Center)
            .child(El::icon(icons::svg(tone.icon()), 14.0, status_color))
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
                        .fit_content()
                        .height(Size::Fixed(18.0)),
                    )
                    .child(
                        El::text(
                            fit_text(&tone.label(), FS_TINY, inner_w - 90.0 - 22.0, false),
                            FS_TINY,
                            status_color,
                        )
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                    ),
            );
        let row_el = if check.url.is_empty() {
            row_el
        } else {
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
