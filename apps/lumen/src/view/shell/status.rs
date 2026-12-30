//! Status bar under the main card: icon-first segments with tooltips and popovers, following the
//! reference `StatusBarSurface` (folder/cwd, usage, keep-awake, blame, pet, resources, ports, SSH,
//! accounts and the attention pill).

use crate::icons::{self, AppIcon};
use crate::state::NavOverlay;
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_SM, SPACE_XS};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::nav_icons;
use crate::view::text::{fit_text, format_tokens, text_width_px, text_width_px_weight};
use crate::view::theme::ICON_2XL;
use crate::view::theme::ICON_SM;
use crate::view::theme::{
    ALPHA_HOVER, FS_3XS, FS_TINY, LINE_H_MICRO, LINE_H_SMALL, RADIUS_SM, STATUS_H, dim, edges,
    fg_text, muted,
};
use crate::view::theme::{ALPHA_SOFT, ALPHA_TINT, RADIUS_CHIP, RADIUS_LG};
use crate::view::widgets::{fixed_label, fixed_label_medium, is_hovered, spacer};
use lumen_i18n::Arg;

/// `px-3.5` of the reference status bar.
const BAR_PAD: f32 = 14.0;
/// Gap inside the right strip (`gap-3` minus the buttons' own horizontal padding).
const SEG_GAP: f32 = 4.0;
/// Icon-only segment button: 24x24 pointer target centered in the 24px bar.
const ICON_BTN: f32 = ICON_2XL;
const SEG_ICON: f32 = ICON_SM;
const CHIP_H: f32 = 24.0;
const CHIP_PAD: f32 = 4.0;
const CHIP_GAP: f32 = 4.0;

/// Compact usage reading for the status-bar segment: a percentage from the latest provider
/// rate-limit headers (or a limit notice), else the app's token total.
pub(in crate::view) fn usage_status_text(state: &State) -> Option<String> {
    let show_remaining = state.pane_prefs().status_usage_remaining;
    let percent = |used_pct: i64| {
        let pct = if show_remaining {
            100_i64.saturating_sub(used_pct).clamp(0, 100)
        } else {
            used_pct.clamp(0, 100)
        };
        tr_args("shell.percent", &[("pct", Arg::Str(&pct.to_string()))])
    };
    if let Some(headers) = state.provider_headers() {
        if let (Some(remaining), Some(limit)) =
            (headers.rate_limit_remaining, headers.rate_limit_limit)
            && limit > 0
        {
            let used = limit.saturating_sub(remaining.min(limit));
            let pct = (used * 100 + limit / 2) / limit;
            return Some(percent((pct.min(100)) as i64));
        }
        if let Some(remaining) = headers.rate_limit_remaining {
            return Some(tr_args(
                "shell.status.remaining_left",
                &[("remaining", Arg::Str(&remaining.to_string()))],
            ));
        }
    }
    if let Some(limit) = state.usage_limit()
        && let Some(pct) = limit.used_percent
    {
        return Some(percent(i64::from(pct)));
    }
    if let Some(chip) = state.agent_history_chip()
        && let Some(used) = chip.used_percent
    {
        return Some(percent(used.round() as i64));
    }
    session_usage_text(state)
}

/// The session's own reading, tokens and cost: the status bar's fallback when no provider limit
/// is known. "0 · $0.00" says nothing, so it waits for the first use.
pub(in crate::view) fn session_usage_text(state: &State) -> Option<String> {
    (state.total_tokens() > 0 || state.total_cost() > 0.0).then(|| {
        tr_args(
            "shell_ux.header.session",
            &[(
                "usage",
                Arg::Str(&format!(
                    "{} · ${:.2}",
                    format_tokens(state.total_tokens()),
                    state.total_cost()
                )),
            )],
        )
    })
}

/// Whether the status bar is showing [`session_usage_text`], so the header need not repeat it.
pub(in crate::view) fn status_shows_session(state: &State) -> bool {
    let prefs = state.pane_prefs();
    prefs.status_bar_visible
        && prefs.status_show_usage
        && provider_usage(state).is_empty()
        && usage_status_text(state) == session_usage_text(state)
}

/// Tooltip line for the usage segment (provider, headers and totals).
pub(in crate::view) fn usage_status_tooltip(state: &State) -> String {
    let mut parts = vec![tr("shell.popovers.usage")];
    if state.pane_prefs().status_show_usage
        && let Some(text) = usage_status_text(state)
    {
        parts.push(text);
    }
    if let Some(detail) = state.provider_headers_detail() {
        parts.push(detail);
    }
    if let Some(chip) = state.agent_history_chip()
        && let Some(used) = chip.used_percent
    {
        let plan = chip.plan.as_deref().unwrap_or("plan");
        parts.push(tr_args(
            "shell.popovers.agent_rate",
            &[
                ("provider", Arg::Str(chip.provider.as_str())),
                ("plan", Arg::Str(plan)),
                ("percent", Arg::Str(&format!("{}", used.round() as i64))),
            ],
        ));
    }
    if state.total_tokens() > 0 && !status_shows_session(state) {
        parts.push(tr_args(
            "shell.status.tokens_total",
            &[(
                "value",
                Arg::Str(&format!(
                    "{} · ${:.2}",
                    format_tokens(state.total_tokens()),
                    state.total_cost()
                )),
            )],
        ));
    }
    parts.join(" · ")
}

fn segment_w(text: &str, icon: bool, gap: f32) -> f32 {
    let icon_w = if icon { SEG_ICON + gap } else { 0.0 };
    (2.0 * CHIP_PAD + icon_w + text_width_px(text, FS_TINY, false) + 1.0).ceil()
}

/// Icon-only segment button: 24x24 pointer target around the reference's small hover chip.
fn icon_button(
    state: &State,
    key: &str,
    svg: &'static str,
    label: String,
    active: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    let lit = hovered || active;
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(Size::Fixed(ICON_BTN), Size::Fixed(ICON_BTN))
        .center()
        .on_press(press)
        .child(
            row()
                .size(Size::Fixed(20.0), Size::Fixed(16.0))
                .radius(RADIUS_SM)
                .fill(if hovered {
                    fg_u8(ALPHA_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .center()
                .child(El::icon(
                    svg,
                    SEG_ICON,
                    if lit { fg_text() } else { muted() },
                )),
        )
}

/// Icon + text segment: 24px high chip with 12px leading glyph and 11px text.
#[allow(clippy::too_many_arguments)]
fn segment_toggle(
    state: &State,
    key: &str,
    svg: Option<&'static str>,
    text: &str,
    label: String,
    active: bool,
    medium: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    let lit = hovered || active;
    let gap = if medium { 6.0 } else { CHIP_GAP };
    let w = segment_w(text, svg.is_some(), gap).max(if svg.is_some() && text.is_empty() {
        ICON_BTN
    } else {
        0.0
    });
    let mut el = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(Size::Fixed(w), Size::Fixed(CHIP_H))
        .radius(RADIUS_SM)
        .padding(edges(CHIP_PAD, 0.0, CHIP_PAD, 0.0))
        .gap(gap)
        .align(Align::Center)
        .fill(if lit {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .on_press(press);
    if let Some(svg) = svg {
        el = el.child(El::icon(
            svg,
            SEG_ICON,
            if lit { fg_text() } else { muted() },
        ));
    }
    if !text.is_empty() {
        let label_el = if medium {
            fixed_label_medium(
                text,
                FS_TINY,
                if lit { fg_text() } else { muted() },
                LINE_H_SMALL,
            )
        } else {
            fixed_label(
                text,
                FS_TINY,
                if lit { fg_text() } else { muted() },
                LINE_H_SMALL,
            )
        };
        el = el.child(label_el);
    }
    el
}

/// The right-hand text: agent count while busy, otherwise provider and status.
fn right_text(state: &State, width: f32) -> String {
    let agents = state.active_agents();
    if state.is_active() {
        if agents > 0 {
            tr_args(
                "shell.status.agents_busy",
                &[
                    ("n", Arg::Usize(agents)),
                    ("status", Arg::Str(state.status())),
                ],
            )
        } else {
            state.status().to_owned()
        }
    } else if width < crate::view::shell::metrics::STATUS_COMPACT_BELOW_PX {
        state.status().to_owned()
    } else {
        format!("{} · {}", state.provider_label(), state.status())
    }
}

fn attention_pill(state: &State) -> Option<El> {
    let count = state.attention_count();
    if count == 0 {
        return None;
    }
    let key = "status.attention";
    let hovered = is_hovered(state, key);
    let label = if count == 1 {
        tr_args("shell.status.attention", &[("n", Arg::Usize(1))])
    } else {
        tr_args("shell.status.attention", &[("n", Arg::Usize(count))])
    };
    let count_text = count.to_string();
    let count_w = text_width_px(&count_text, FS_3XS, false) + 1.0;
    let dot = row()
        .key("status.attention.icon")
        .size(Size::Fixed(12.0), Size::Fixed(12.0))
        .child(El::icon(icons::svg(AppIcon::CircleAlert), ICON_SM, muted()))
        .child(
            row()
                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                .radius(RADIUS_CHIP)
                .fill(t().warning_text)
                .border(t().worktree_sidebar, 1.0)
                .absolute(6.0, 0.0),
        );
    Some(
        row()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .size(
                Size::Fixed(2.0 * 6.0 + 12.0 + 4.0 + count_w),
                Size::Fixed(CHIP_H),
            )
            .radius(RADIUS_LG)
            .padding(Edges::xy(SPACE_SM, 0.0))
            .gap(SPACE_XS)
            .align(Align::Center)
            .fill(if hovered {
                fg_u8(ALPHA_TINT)
            } else {
                fg_u8(ALPHA_SOFT)
            })
            .on_press(|s: &mut State| s.toggle_attention_panel())
            .child(dot)
            .child(
                El::text(count_text, FS_3XS, fg_text())
                    .size(Size::Fixed(count_w), Size::Fixed(LINE_H_MICRO)),
            ),
    )
}

/// Provider name and the share of its tightest window, used or remaining as the preference says.
fn provider_usage(state: &State) -> Vec<(String, String)> {
    let remaining = state.pane_prefs().status_usage_remaining;
    state
        .agent_history_limits()
        .iter()
        .filter(|limits| limits.status == "ok")
        .filter_map(|limits| {
            let used = limits.chip().used_percent?.clamp(0.0, 100.0);
            let pct = if remaining { 100.0 - used } else { used };
            let text = tr_args(
                "shell.percent",
                &[("pct", Arg::Str(&format!("{}", pct.round() as i64)))],
            );
            Some((limits.provider.clone(), text))
        })
        .collect()
}

fn provider_icon(provider: &str) -> &'static str {
    crate::view::brand_marks::brand_glyph(provider).map_or(nav_icons::GAUGE, |(svg, _)| svg)
}

/// "Used", one chip per provider and a refresh button. A narrow window drops the word.
fn usage_strip(state: &State, providers: &[(String, String)], width: f32) -> El {
    let mut strip = row()
        .key("status.usage.providers")
        .size(Size::Auto, Size::Fixed(CHIP_H))
        // 4px inside each chip and 4px between them: 12px between providers.
        .gap(SEG_GAP)
        .align(Align::Center);
    if width >= 520.0 {
        let word = tr(if state.pane_prefs().status_usage_remaining {
            "shell.status.usage_left"
        } else {
            "shell.status.usage_used"
        });
        let w = (text_width_px(&word, FS_TINY, false) + 1.0).ceil();
        strip = strip
            .child(El::text(word, FS_TINY, dim()).size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL)));
    }
    for (provider, text) in providers {
        let label = tr_args(
            "shell.status.usage",
            &[(
                "text",
                Arg::Str(&[provider.as_str(), text.as_str()].join(" ")),
            )],
        );
        strip = strip.child(segment_toggle(
            state,
            &format!("status.usage.{provider}"),
            Some(provider_icon(provider)),
            text,
            label,
            false,
            false,
            |s: &mut State| s.toggle_usage_panel(),
        ));
    }
    strip.child(icon_button(
        state,
        "status.usage.refresh",
        icons::svg(AppIcon::Refresh),
        tr("shell.status.usage_refresh"),
        state.agent_limits_refreshing(),
        State::refresh_agent_limits,
    ))
}

/// Status bar items contributed by plugins: icon by tone, the item's text, the plugin's tooltip as the
/// accessible name; pressing one runs its command.
fn plugin_chips(state: &State, mut bar: El, right: bool) -> El {
    for item in state
        .plugin_status_items()
        .into_iter()
        .filter(|item| item.right == right)
    {
        let key = format!("status.plugin.{}.{}", item.plugin, item.id);
        let icon = match item.tone.as_str() {
            "success" => AppIcon::CircleCheck,
            "warning" => AppIcon::TriangleAlert,
            "danger" => AppIcon::CircleAlert,
            _ => AppIcon::Plug,
        };
        let label = tr_args(
            "plugins.page.status_tooltip",
            &[
                ("plugin", Arg::Str(&item.plugin)),
                ("tooltip", Arg::Str(&item.tooltip)),
            ],
        );
        let (plugin, command) = (item.plugin.clone(), item.command.clone());
        bar = bar.child(segment_toggle(
            state,
            &key,
            Some(icons::svg(icon)),
            &item.text,
            label,
            false,
            false,
            move |s: &mut State| {
                if let Some(command) = &command {
                    s.run_plugin_command(&plugin, command, crate::state::plugin_ui::Value::Null);
                }
            },
        ));
    }
    bar
}

pub(in crate::view) fn status_row(state: &State, width: f32) -> El {
    let hovered_files = is_hovered(state, "status.files");
    let cwd = state.cwd_display();
    let cwd_label = tr_args("shell.status.cwd", &[("cwd", Arg::Str(cwd.as_str()))]);
    let mut bar = row()
        .size(Size::Fixed(width), Size::Fixed(STATUS_H))
        .fill(t().worktree_sidebar)
        .padding(edges(BAR_PAD, 0.0, BAR_PAD, 0.0))
        .gap(SEG_GAP)
        .align(Align::Center);
    // Left: cwd folder button, then the usage segment (reference `StatusBarUsageArea`).
    bar = bar.child(
        row()
            .key("status.files")
            .role("button")
            .label(cwd_label)
            .focusable(true)
            .size(Size::Fixed(ICON_BTN), Size::Fixed(ICON_BTN))
            .center()
            .on_press(|s: &mut State| s.show_files())
            .child(
                row()
                    .size(Size::Fixed(20.0), Size::Fixed(16.0))
                    .radius(RADIUS_SM)
                    .fill(if hovered_files {
                        fg_u8(ALPHA_HOVER)
                    } else {
                        Color::TRANSPARENT
                    })
                    .center()
                    .child(El::icon(
                        icons::svg(AppIcon::FolderOpen),
                        SEG_ICON,
                        if hovered_files { fg_text() } else { muted() },
                    )),
            ),
    );
    let providers = provider_usage(state);
    if state.pane_prefs().status_show_usage && !providers.is_empty() {
        bar = bar.child(usage_strip(state, &providers, width));
    } else if state.pane_prefs().status_show_usage
        && let Some(text) = usage_status_text(state)
    {
        let on = state.nav_overlay() == NavOverlay::Usage;
        let label = tr_args("shell.status.usage", &[("text", Arg::Str(&text))]);
        bar = bar.child(segment_toggle(
            state,
            "status.usage",
            Some(nav_icons::GAUGE),
            &text,
            label,
            on,
            false,
            |s: &mut State| s.toggle_usage_panel(),
        ));
    }
    bar = plugin_chips(state, bar, false);
    bar = bar.child(spacer());
    bar = plugin_chips(state, bar, true);
    // Right strip: caffeinate, blame, pet, resources, ports, SSH, accounts, attention.
    let awake_mode = state.status_keepawake_mode();
    let awake = state.status_keepawake_active();
    let mode_label = match awake_mode {
        crate::keepawake::KeepAwakeMode::Always => tr("shell.status.keepawake_always"),
        crate::keepawake::KeepAwakeMode::Busy => tr("shell.status.keepawake_busy"),
        crate::keepawake::KeepAwakeMode::Off => tr("shell.status.keepawake_off"),
    };
    // The floating terminal toggle (right-click: reset position/size, hide).
    if state.floating_terminal_enabled() && state.pane_prefs().floating_terminal_status_button {
        bar = bar.child(icon_button(
            state,
            "status.floating",
            icons::svg(AppIcon::PanelTopLeft),
            tr("terminal.floating_toggle_aria"),
            state.floating_terminal_open(),
            |s: &mut State| s.toggle_floating_terminal(),
        ));
    }
    bar = bar.child(icon_button(
        state,
        "status.caffeinate",
        nav_icons::COFFEE,
        tr_args(
            "shell.status.caffeinate",
            &[("mode", Arg::Str(&mode_label))],
        ),
        awake,
        |s: &mut State| s.toggle_caffeinate_panel(),
    ));
    let blame_raw = state.blame_chip();
    if width >= 620.0
        && let Some(full) = blame_raw.as_deref()
    {
        // Most of the bar is empty: the message takes what a wide window can spare.
        let room = (width * 0.35).clamp(256.0, 640.0);
        let shown = fit_text(full, FS_TINY, room, false);
        let hovered = is_hovered(state, "status.blame");
        bar = bar.child(
            row()
                .key("status.blame")
                .role("button")
                .label(tr_args(
                    "shell.status.open_commit",
                    &[("commit", Arg::Str(full))],
                ))
                .focusable(true)
                .size(
                    Size::Fixed(
                        (2.0 * CHIP_PAD
                            + SEG_ICON
                            + CHIP_GAP
                            + text_width_px_weight(
                                &shown,
                                FS_TINY,
                                lumen_framework::FontWeight::Medium,
                            )
                            + 1.0)
                            .ceil(),
                    ),
                    Size::Fixed(CHIP_H),
                )
                .radius(RADIUS_SM)
                .padding(edges(CHIP_PAD, 0.0, CHIP_PAD, 0.0))
                .gap(CHIP_GAP)
                .align(Align::Center)
                .fill(if hovered {
                    fg_u8(ALPHA_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .on_press(|s: &mut State| s.open_blame_commit())
                .child(El::icon(
                    icons::svg(AppIcon::GitCommit),
                    SEG_ICON,
                    if hovered { fg_text() } else { muted() },
                ))
                .child(fixed_label_medium(
                    &shown,
                    FS_TINY,
                    if hovered { fg_text() } else { muted() },
                    LINE_H_SMALL,
                )),
        );
    }
    let pet_text = state.pet_segment_label();
    if width >= 520.0
        && let Some(text) = &pet_text
    {
        let visible = state.pet_visible();
        let label = if visible {
            tr("shell.status.hide_pet")
        } else {
            tr("shell.status.show_pet")
        };
        // Icon only: the state and count live in the accessible label and tooltip.
        let hovered = is_hovered(state, "status.pet");
        bar = bar.child(
            row()
                .key("status.pet")
                .role("button")
                .label(tr_args(
                    "shell.status.pet_label",
                    &[("label", Arg::Str(&label)), ("text", Arg::Str(text))],
                ))
                .focusable(true)
                .size(Size::Fixed(ICON_BTN), Size::Fixed(ICON_BTN))
                .center()
                .on_press(|s: &mut State| s.toggle_pet_visible())
                .child(
                    row()
                        .size(Size::Fixed(20.0), Size::Fixed(16.0))
                        .radius(RADIUS_SM)
                        .fill(if hovered {
                            fg_u8(ALPHA_HOVER)
                        } else {
                            Color::TRANSPARENT
                        })
                        .center()
                        .child(El::icon(
                            icons::svg(AppIcon::Bot),
                            SEG_ICON,
                            if visible || hovered { fg_text() } else { dim() },
                        )),
                ),
        );
    }
    if state.pane_prefs().status_show_resources {
        bar = bar.child(icon_button(
            state,
            "status.resources",
            nav_icons::CPU,
            tr("shell.status.resources_title"),
            state.nav_overlay() == NavOverlay::Resources,
            |s: &mut State| s.toggle_resources_panel(),
        ));
    }
    let port_count = state.port_count();
    let port_text = port_count.to_string();
    let ports_on = state.nav_overlay() == NavOverlay::Ports;
    bar = bar.child(segment_toggle(
        state,
        "status.ports",
        Some(icons::svg(AppIcon::Plug)),
        &port_text,
        tr_args("shell.status.ports", &[("n", Arg::Usize(port_count))]),
        ports_on,
        true,
        |s: &mut State| s.toggle_ports_panel(),
    ));
    let ssh_hosts = state.remote_hosts().len();
    if ssh_hosts > 0 {
        bar = bar.child(segment_toggle(
            state,
            "status.ssh",
            Some(icons::svg(AppIcon::Server)),
            &ssh_hosts.to_string(),
            tr("shell.status.ssh_title"),
            state.nav_overlay() == NavOverlay::Ssh,
            true,
            |s: &mut State| s.toggle_ssh_panel(),
        ));
    }
    // The rail's profile avatar opens the same panel; without the rail this is the way in.
    if state.layout_widths().rail <= 0.0 {
        let account_name = state.account_active_name();
        bar = bar.child(icon_button(
            state,
            "status.accounts",
            nav_icons::USER_ROUND,
            tr_args(
                "shell.status.accounts",
                &[("name", Arg::Str(&account_name))],
            ),
            state.nav_overlay() == NavOverlay::Accounts,
            |s: &mut State| s.toggle_accounts_panel(),
        ));
    }
    if let Some(pill) = attention_pill(state) {
        bar = bar.child(pill);
    }
    // The status text is a polite live region announced when it changes; the bar itself follows
    // the reference's icon-first strip, so the region is a 1px announced node.
    let right = right_text(state, width);
    let live = row()
        .key("status.text")
        .role("status")
        .label(right)
        .size(Size::Fixed(1.0), Size::Fixed(1.0));
    col()
        .size(Size::Fixed(width), Size::Fixed(STATUS_H))
        .fill(t().worktree_sidebar)
        .gap(0.0)
        .child(bar.child(live))
}
