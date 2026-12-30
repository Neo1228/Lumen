//! The usage popover.

use super::*;
use crate::theme_tokens::{SPACE_2XS, SPACE_MD, SPACE_XL};

// ---- usage ------------------------------------------------------------------------------------

pub(super) const USAGE_W: f32 = 440.0;

/// Rounded duration for reset windows: `1h 30m` / `45m` / `<1m`, stable across seconds so
/// snapshots of the same scene stay deterministic.
pub(super) fn coarse_span(seconds: u64) -> String {
    if seconds < 30 {
        return tr("shell.popovers.span_under_minute");
    }
    let minutes = (seconds + 30) / 60;
    if minutes < 60 {
        format!("{minutes}m")
    } else {
        let (hours, rest) = (minutes / 60, minutes % 60);
        if rest == 0 {
            format!("{hours}h")
        } else {
            tr_args(
                "shell.popovers.span_hours_minutes",
                &[
                    ("hours", Arg::Str(&hours.to_string())),
                    ("rest", Arg::Str(&rest.to_string())),
                ],
            )
        }
    }
}

/// Section caption row height in the usage popover.
pub(super) const USAGE_GROUP_H: f32 = 24.0;

/// One line of the usage popover: a section caption or a label/value row.
pub(super) enum UsageLine {
    Section(String),
    Row(String, String, &'static str),
    /// A 0..=100 quota bar under the rate-limit row.
    Bar(u8),
    /// Plan limits are not read yet: the button that turns reading them on.
    OfferLimits,
}

/// The usage popover, anchored above the status bar's usage segment: this session's tokens,
/// cached tokens and spend, then the app totals and the active provider and model.
pub(super) fn usage_panel(state: &State, width: f32, height: f32) -> El {
    let summary = state.context_summary();
    let total_tokens = state.total_tokens();
    let total_cost = state.total_cost();
    let has_session = summary.session_tokens > 0 || summary.session_cost > 0.0;
    let has_app = total_tokens > 0 || total_cost > 0.0;
    let mut lines: Vec<UsageLine> = Vec::new();
    if !has_session && !has_app {
        lines.push(UsageLine::Row(
            tr("shell.popovers.usage_empty"),
            String::new(),
            "usage.empty",
        ));
    } else {
        if has_session {
            lines.push(UsageLine::Section(tr("shell.popovers.usage_session")));
            lines.push(UsageLine::Row(
                tr("shell.popovers.model"),
                state.model_label(),
                "usage.session.model",
            ));
            lines.push(UsageLine::Row(
                tr("shell.popovers.tokens"),
                format_tokens(summary.session_tokens),
                "usage.session.tokens",
            ));
            let chat = state.chat_usage();
            if chat.parts.total() > 0 {
                let keys = [
                    "usage.session.input",
                    "usage.session.cached",
                    "usage.session.written",
                    "usage.session.output",
                    "usage.session.aux",
                ];
                for ((name, value), key) in five_numbers(chat.parts).into_iter().zip(keys) {
                    if value != "0" {
                        lines.push(UsageLine::Row(name, value, key));
                    }
                }
                if chat.unsplit_tokens > 0 {
                    lines.push(UsageLine::Row(
                        tr("shake.cost.unsplit"),
                        format_tokens(chat.unsplit_tokens),
                        "usage.session.unsplit",
                    ));
                }
            } else if summary.session_cached_tokens > 0 {
                lines.push(UsageLine::Row(
                    tr("shell.popovers.cached_tokens"),
                    format_tokens(summary.session_cached_tokens),
                    "usage.session.cached",
                ));
            }
            lines.push(UsageLine::Row(
                tr("shell.popovers.cost"),
                format!("${:.2}", summary.session_cost),
                "usage.session.cost",
            ));
            if !chat.breaks.is_empty() {
                lines.push(UsageLine::Section(tr("shake.cost.misses")));
                for miss in &chat.breaks {
                    let reason = tr_args(
                        "shake.cost.miss",
                        &[
                            ("reason", Arg::Str(&miss_reason(&miss.cause))),
                            ("count", Arg::Str(&miss.count.to_string())),
                        ],
                    );
                    lines.push(UsageLine::Row(
                        reason,
                        miss_cost(miss).unwrap_or_default(),
                        "usage.session.miss",
                    ));
                }
            }
        }
        if has_app {
            lines.push(UsageLine::Section(tr("shell.popovers.usage_app")));
            lines.push(UsageLine::Row(
                tr("shell.popovers.provider"),
                state.provider_label(),
                "usage.app.provider",
            ));
            lines.push(UsageLine::Row(
                tr("shell.popovers.tokens"),
                format_tokens(total_tokens),
                "usage.app.tokens",
            ));
            lines.push(UsageLine::Row(
                tr("shell.popovers.cost"),
                format!("${total_cost:.2}"),
                "usage.app.cost",
            ));
        }
    }
    // Provider rate-limit / quota readings from the last response headers or limit notice.
    lines.push(UsageLine::Section(tr("shell.status.usage_quota")));
    let mut quota_bar: Option<u8> = None;
    if let Some(headers) = state.provider_headers() {
        if let (Some(remaining), Some(limit)) =
            (headers.rate_limit_remaining, headers.rate_limit_limit)
        {
            let text = tr_args(
                "shell.status.usage_remaining",
                &[
                    ("remaining", Arg::Str(&remaining.to_string())),
                    ("limit", Arg::Str(&limit.to_string())),
                ],
            );
            lines.push(UsageLine::Row(
                tr("shell.popovers.provider"),
                state.provider_label(),
                "usage.quota.provider",
            ));
            lines.push(UsageLine::Row(
                tr("shell.status.usage_quota"),
                text,
                "usage.quota.remaining",
            ));
            if limit > 0 {
                let used = limit.saturating_sub(remaining.min(limit));
                let pct = ((used * 100 + limit / 2) / limit).min(100) as u8;
                quota_bar = Some(pct);
            }
        } else if let Some(remaining) = headers.rate_limit_remaining {
            lines.push(UsageLine::Row(
                tr("shell.status.usage_quota"),
                tr_args(
                    "shell.status.usage_remaining_only",
                    &[("remaining", Arg::Str(&remaining.to_string()))],
                ),
                "usage.quota.remaining",
            ));
        }
        if let Some(reset) = headers.rate_limit_reset {
            let now = lumen_core::timeutil::now_secs();
            if reset > now {
                lines.push(UsageLine::Row(
                    tr("shell.status.usage_reset_label"),
                    coarse_span(reset - now),
                    "usage.quota.reset",
                ));
            }
        }
        if let Some(retry) = headers.retry_after_secs {
            lines.push(UsageLine::Row(
                tr("shell.status.usage_retry_label"),
                format!("{}s", retry.min(86_400)),
                "usage.quota.retry",
            ));
        }
    } else if let Some(limit) = state.usage_limit() {
        let kind = match limit.kind {
            crate::state::UsageLimitKind::Rate => tr("shell.status.usage_quota"),
            crate::state::UsageLimitKind::Usage => tr("shell.popovers.usage"),
        };
        lines.push(UsageLine::Row(
            kind,
            limit.status.clone(),
            "usage.quota.notice",
        ));
        if let Some(pct) = limit.used_percent {
            quota_bar = Some(pct.min(100));
        }
    } else if let Some(note) = state.accounts_limit_note() {
        lines.push(UsageLine::Row(
            note.kind.to_owned(),
            format!("{} · {}", note.text, note.session),
            "usage.quota.note",
        ));
    } else {
        lines.push(UsageLine::Row(
            tr("shell.status.usage_no_limit"),
            String::new(),
            "usage.quota.none",
        ));
    }
    if let Some(pct) = quota_bar {
        lines.push(UsageLine::Row(
            tr("shell.status.usage_used_unit"),
            tr_args("shell.percent", &[("pct", Arg::Str(&pct.to_string()))]),
            "usage.quota.pct",
        ));
        lines.push(UsageLine::Bar(pct));
    }
    if !state.agent_history_prefs().rate_limit_polling {
        lines.push(UsageLine::OfferLimits);
    }
    let external_limits = state.agent_history_limits();
    if !external_limits.is_empty() {
        lines.push(UsageLine::Section(tr("shell.popovers.external_usage")));
        let now = lumen_core::timeutil::now_secs();
        for limits in external_limits {
            let plan = limits.plan.as_deref().unwrap_or("plan");
            if limits.status == "ok" {
                for window in &limits.windows {
                    lines.push(UsageLine::Row(
                        tr("shell.popovers.provider"),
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
                        ),
                        "usage.external.rate",
                    ));
                    let pct = window.used_percent.clamp(0.0, 100.0).round() as u8;
                    lines.push(UsageLine::Bar(pct));
                    if let Some(reset) = window.resets_at.filter(|reset| *reset > now) {
                        lines.push(UsageLine::Row(
                            tr("shell.status.usage_reset_label"),
                            tr_args(
                                "shell.popovers.agent_reset",
                                &[("span", Arg::Str(&coarse_span(reset - now)))],
                            ),
                            "usage.external.reset",
                        ));
                    }
                }
            } else if let Some(error) = &limits.error {
                lines.push(UsageLine::Row(
                    limits.provider.clone(),
                    error.clone(),
                    "usage.external.error",
                ));
            }
        }
    }
    let panel_w = USAGE_W.min(width - 16.0);
    let inner = panel_w - 2.0 * (PAD + 1.0);
    // The offer's explanation is read whole, on as many lines as the language needs.
    let note = wrap_to_width(
        &tr("sidebar_home.usage_limits.offer_desc"),
        FS_TINY,
        inner - 16.0,
        false,
    );
    let note_h = 16.0 * note.len().max(1) as f32;
    // Padding, the gap and the 24px button under the note.
    let offer_h = note_h + 36.0;
    let body_h: f32 = lines
        .iter()
        .map(|line| match line {
            UsageLine::Section(_) => USAGE_GROUP_H,
            UsageLine::Row(..) => ROW_H,
            UsageLine::Bar(_) => 14.0,
            UsageLine::OfferLimits => offer_h,
        })
        .sum();
    let panel_h = 2.0 * (PAD + 1.0) + 30.0 + body_h + 2.0;
    let mut menu = menu_surface("usage.panel")
        .role("dialog")
        .label(tr("shell.popovers.usage"))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(30.0))
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(fixed_label_semibold(
                    &tr("shell.popovers.usage"),
                    FS_SMALL,
                    muted(),
                    16.0,
                ))
                .child(spacer())
                .child(fixed_label(
                    &format!("${total_cost:.2}"), // i18n-ignore
                    FS_TINY,
                    dim(),
                    16.0,
                ))
                .child(crate::view::widgets::controls::icon_button(
                    state,
                    IconButtonSpec::new(
                        "usage.close",
                        &tr("shell.popovers.close_menu"),
                        icons::svg(AppIcon::Close),
                    )
                    .icon_size(ICON_SM)
                    .ink(muted())
                    .radius(RADIUS_SM),
                    |s: &mut State| s.close_nav_overlay(),
                )),
        );
    for line in &lines {
        match line {
            UsageLine::Section(title) => {
                menu = menu.child(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(USAGE_GROUP_H))
                        .padding(Edges::xy(SPACE_MD, 0.0))
                        .align(Align::Center)
                        .child(fixed_label_medium(title, FS_TINY, dim(), 15.0)),
                );
            }
            UsageLine::OfferLimits => {
                let label = tr("sidebar_home.usage_limits.show");
                let mut note_col = col().size(Size::Grow(1.0), Size::Fixed(note_h)).gap(0.0);
                for line in &note {
                    note_col = note_col.child(fixed_label(line, FS_TINY, muted(), 16.0));
                }
                menu = menu.child(
                    col()
                        .key("usage.offer_limits")
                        .size(Size::Grow(1.0), Size::Fixed(offer_h))
                        .padding(Edges::xy(SPACE_MD, SPACE_2XS))
                        .gap(SPACE_MD)
                        .child(note_col)
                        .child(
                            Button::new(
                                ButtonSpec::new("usage.show_limits", &label)
                                    .variant(ButtonVariant::Outline)
                                    .size(ButtonSize::Md32)
                                    .height(24.0)
                                    .width((inner - 16.0).max(80.0))
                                    .font(FS_TINY)
                                    .radius(RADIUS_SM),
                            )
                            .on_press(|s: &mut State| s.set_agent_history_rate_polling(true))
                            .build(state),
                        ),
                );
            }
            UsageLine::Bar(pct) => {
                let bar_w = inner - 16.0;
                let fill_w = (bar_w * f32::from(*pct) / 100.0).round().max(2.0);
                menu = menu.child(
                    row()
                        .key("usage.quota.bar")
                        .size(Size::Grow(1.0), Size::Fixed(14.0))
                        .padding(Edges::xy(SPACE_MD, 0.0))
                        .align(Align::Center)
                        .child(
                            row()
                                .size(Size::Fixed(bar_w), Size::Fixed(6.0))
                                .radius(RADIUS_CHIP)
                                .fill(fg_u8(ALPHA_TINT))
                                .child(
                                    row()
                                        .size(Size::Fixed(fill_w), Size::Fixed(6.0))
                                        .radius(RADIUS_CHIP)
                                        .fill(t().primary),
                                ),
                        ),
                );
            }
            UsageLine::Row(label, value, id) => {
                let line_key = format!("usage.row.{id}");
                let value_w = if value.is_empty() {
                    0.0
                } else {
                    text_width_px(value, FS_CAPTION, true) + 1.0
                };
                let label_w = (inner - 16.0 - value_w - 12.0).max(40.0);
                let label = if value.is_empty() {
                    fit_text(label, FS_BODY, inner - 16.0, false)
                } else {
                    fit_text(label, FS_CAPTION, label_w, false)
                };
                menu = menu.child(
                    row()
                        .key(line_key)
                        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                        .radius(RADIUS_MD)
                        .padding(Edges::xy(SPACE_MD, 0.0))
                        .gap(SPACE_XL)
                        .align(Align::Center)
                        .child(fixed_label(
                            &label,
                            if value.is_empty() {
                                FS_BODY
                            } else {
                                FS_CAPTION
                            },
                            muted(),
                            if value.is_empty() { 18.0 } else { 16.0 },
                        ))
                        .child(spacer())
                        .then_if(!value.is_empty(), |row_el| {
                            row_el.child(fixed_label(value, FS_CAPTION, fg_text(), 16.0))
                        }),
                );
            }
        }
    }
    let Fitted {
        panel: menu,
        panel_h,
        ..
    } = fit_panel(state, "usage", menu, panel_w, panel_h, height, (1, 0));
    let left = 42.0_f32.min((width - panel_w - 8.0).max(8.0)).round();
    let top = (height - STATUS_H - panel_h - 8.0).max(8.0).round();
    dialog_menu_frame(
        "usage.scrim",
        menu,
        (left, top, panel_w, panel_h),
        (width, height),
    )
}
