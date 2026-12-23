//! Usage & session history pane: per-source opt-in readers, token/cost rollups, provider rate
//! limits and external sessions with import/resume actions.

use crate::view::theme::{ALPHA_ROW_HOVER, FS_LABEL, FS_MD, FS_TINY};
use crate::view::theme::{ICON_2XL, RADIUS_3XL, RADIUS_CARD};
use lumen_agent_history::{ProviderLimits, SessionMeta, Source};

use crate::state::i18n::Arg;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, named_button};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_control_row, settings_group_marker_desc,
    settings_info_row, settings_switch_row,
};
use crate::view::widgets::switch_control_with;

const LISTED_SESSIONS: usize = 12;

fn source_description(source: Source) -> &'static str {
    match source {
        Source::Claude => "Reads ~/.claude/projects transcripts and ~/.claude usage limits.",
        Source::Codex => "Reads ~/.codex/sessions, archived sessions and the threads database.",
        Source::OpenCode => "Reads ~/.local/share/opencode SQLite databases (read-only).",
        Source::Gemini => "Reads ~/.gemini/tmp chat files.",
        Source::Copilot => "Reads ~/.copilot/session-state event logs.",
        Source::Cursor => "Reads ~/.cursor/projects agent transcripts.",
    }
}

fn source_row(state: &State, cols: SettingsCols, kp: &str, source: Source, enabled: bool) -> El {
    let title = source.label();
    let description = tr(source_description(source));
    let control = switch_control_with(
        state,
        &format!("{kp}settings.usage.source.{}", source.as_str()),
        title,
        enabled,
        move |s: &mut State, on: bool| s.set_agent_history_source(source, on),
    );
    let _ = kp;
    settings_control_row(cols, title, &description, control, 36.0, 20.0)
}

fn format_tokens(count: u64) -> String {
    match count {
        0..=999 => count.to_string(),
        1_000..=999_999 => format!("{:.1}K", count as f64 / 1_000.0),
        1_000_000..=999_999_999 => format!("{:.1}M", count as f64 / 1_000_000.0),
        _ => format!("{:.2}B", count as f64 / 1_000_000_000.0),
    }
}

fn format_usd(cost: f64) -> String {
    if cost > 0.0 && cost < 0.01 {
        format!("${cost:.4}")
    } else {
        format!("${cost:.2}")
    }
}

fn limit_row(limits: &ProviderLimits) -> El {
    let title = match limits.provider.as_str() {
        "claude" => "Claude",
        "codex" => "Codex",
        other => other,
    };
    let description = if limits.status == "ok" {
        let plan = limits.plan.as_deref().unwrap_or("plan");
        let windows: Vec<String> = limits
            .windows
            .iter()
            .map(|window| {
                format!(
                    "{} {}% used",
                    window.name,
                    window.used_percent.round() as i64
                )
            })
            .collect();
        if windows.is_empty() {
            format!("{title} · {plan}")
        } else {
            format!("{title} · {plan} · {}", windows.join(" · "))
        }
    } else {
        limits
            .error
            .clone()
            .unwrap_or_else(|| format!("{title}: unavailable"))
    };
    settings_info_row("Provider rate limit", description)
}

fn session_row(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    index: usize,
    meta: &SessionMeta,
) -> El {
    let cwd = meta
        .cwd
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let model = if meta.model.is_empty() {
        crate::view::i18n::tr("korean.msg.unknown_model")
    } else {
        meta.model.clone()
    };
    let description = format!(
        "{} · {} · {} · {} messages{}",
        meta.source.label(),
        model,
        format_tokens(meta.tokens),
        meta.message_count,
        if cwd.is_empty() {
            String::new()
        } else {
            format!(" · {cwd}")
        }
    );
    let title = if meta.title.trim().is_empty() {
        meta.id.clone()
    } else {
        meta.title.clone()
    };
    let resume = named_button(
        state,
        kp,
        &format!("usage.session.{index}.resume"),
        "Resume",
        tr_args("korean.settings.resume", &[("title", Arg::Str(&title))]),
        move |s| {
            let _ = s.resume_agent_history_session(index);
        },
    );
    let import = named_button(
        state,
        kp,
        &format!("usage.session.{index}.import"),
        "Import",
        tr_args(
            "korean.settings.import_into_a_new_chat",
            &[("title", Arg::Str(&title))],
        ),
        move |s| {
            let _ = s.import_agent_session(index);
        },
    );
    let copy = named_button(
        state,
        kp,
        &format!("usage.session.{index}.copy"),
        "Copy",
        tr_args(
            "korean.settings.copy_resume_command_for",
            &[("title", Arg::Str(&title))],
        ),
        move |s| {
            let _ = s.copy_agent_session_resume(index);
        },
    );
    settings_action_row(cols, &title, &description, vec![resume, import, copy])
}

/// The Lumen account card and what signing in includes.
pub(super) fn account_rows(state: &State, kp: &str) -> Vec<El> {
    let signed_in = state.pane_prefs().share_signed_in;
    let mut rows: Vec<El> = Vec::new();
    rows.push(settings_group_marker_desc(
        "settings_a.usage.account_title",
        "settings_a.usage.account_desc",
    ));
    let account_controls = if signed_in {
        vec![action_button(
            state,
            kp,
            "usage.signout",
            "settings_a.account_signin.sign_out",
            |s| {
                s.set_share_signed_in(false);
            },
        )]
    } else {
        vec![action_button(
            state,
            kp,
            "usage.signin",
            "settings_a.account_signin.sign_in",
            |s| {
                s.set_share_signed_in(true);
            },
        )]
    };
    rows.push(anchored(
        state,
        kp,
        "usage-account",
        row()
            .size(Size::Grow(1.0), Size::Fixed(76.0))
            .align(Align::Center)
            .padding(Edges::xy(16.0, 0.0))
            .gap(12.0)
            .child(
                row()
                    .size(Size::Fixed(48.0), Size::Fixed(48.0))
                    .radius(RADIUS_3XL)
                    .fill(crate::theme_tokens::fg_u8(ALPHA_ROW_HOVER))
                    .border(t().border, 1.0)
                    .center()
                    .child(El::icon(
                        crate::icons::svg(crate::icons::AppIcon::UserRound),
                        ICON_2XL,
                        crate::view::theme::muted(),
                    )),
            )
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(40.0))
                    .justify(Justify::Center)
                    .gap(2.0)
                    .child(
                        El::text(
                            tr(if signed_in {
                                "settings_a.account_signin.signed_in"
                            } else {
                                "settings_a.usage.account_title"
                            }),
                            FS_MD,
                            crate::view::theme::fg_text(),
                        )
                        .medium()
                        .ellipsis()
                        .size(Size::Grow(1.0), Size::Fixed(20.0)),
                    )
                    .child(
                        El::text(
                            tr(if signed_in {
                                "settings_a.account_signin.signed_desc"
                            } else {
                                "settings_a.usage.account_desc"
                            }),
                            FS_LABEL,
                            crate::view::theme::muted(),
                        )
                        .ellipsis()
                        .size(Size::Grow(1.0), Size::Fixed(17.0)),
                    ),
            )
            .children(account_controls),
    ));
    rows.push(settings_group_marker_desc("settings_a.usage.included", ""));
    for feature in [
        "settings_a.usage.feature_artifacts",
        "settings_a.usage.feature_skills",
        "settings_a.usage.feature_relay",
    ] {
        rows.push(settings_info_row(feature, String::new()));
    }
    rows
}

/// Usage analytics, session history sources, provider limits and recent sessions.
pub(super) fn usage_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.agent_history_prefs();
    let usage = state.agent_history_usage();
    let sessions = state.agent_history_sessions();
    let limits = state.agent_history_limits();
    let notice = state.agent_history_notice().to_owned();
    let mut rows: Vec<El> = Vec::new();
    let analytics = state.pane_prefs().usage_analytics;
    rows.push(settings_group_marker_desc(
        "settings_a.usage.stats_title",
        "settings_a.usage.stats_desc",
    ));
    rows.push(anchored(
        state,
        kp,
        "usage-analytics",
        settings_switch_row(
            state,
            cols,
            "settings_a.usage.analytics",
            "settings_a.usage.analytics_desc",
            state.pane_prefs().usage_analytics,
            &format!("{kp}settings.usage.analytics"),
            State::set_usage_analytics,
        ),
    ));
    let pills = row()
        .key(format!("{kp}usage.provider-pills"))
        .size(Size::Grow(1.0), Size::Fixed(28.0))
        .align(Align::Center)
        .gap(6.0);
    let mut pills = pills;
    for label in ["Claude", "Codex", "OpenCode", tr("More").as_str()] {
        pills = pills.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(24.0))
                .center()
                .radius(RADIUS_CARD)
                .fill(t().accent)
                .border(t().border, 1.0)
                .child(crate::view::widgets::fixed_label(
                    label,
                    FS_TINY,
                    crate::view::theme::fg_text(),
                    16.0,
                )),
        );
    }
    rows.push(pills);
    if sessions.is_empty() && usage.totals.total() == 0 {
        rows.push(anchored(
            state,
            kp,
            "usage-first-agent",
            settings_info_row("settings_a.usage.first_agent", String::new()),
        ));
    } else if analytics {
        rows.push(settings_info_row(
            "settings_a.usage.analytics",
            tr_args(
                "settings_a.usage.sessions_n",
                &[("n", Arg::Usize(sessions.len()))],
            ),
        ));
    }

    rows.push(settings_group_marker_desc(
        "Agent session sources",
        "Read-only local history from coding agents. Off by default; nothing is uploaded.",
    ));
    for source in Source::ALL {
        rows.push(anchored(
            state,
            kp,
            &format!("usage-source-{}", source.as_str()),
            source_row(state, cols, kp, source, prefs.allows(source)),
        ));
    }

    rows.push(settings_group_marker_desc(
        "Provider rate limits",
        "Reads the CLIs' own sign-in files and polls each provider's usage endpoint.",
    ));
    rows.push(anchored(
        state,
        kp,
        "usage-polling",
        settings_switch_row(
            state,
            cols,
            "Poll provider rate limits",
            "Uses existing Claude Code and Codex logins read-only. Tokens stay on this computer and are never logged.",
            prefs.rate_limit_polling,
            &format!("{kp}settings.usage.rate_polling"),
            State::set_agent_history_rate_polling,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "usage-refresh",
        settings_action_row(
            cols,
            "Refresh usage",
            "Rescan enabled sources and refresh provider rate limits now.",
            vec![action_button(state, kp, "usage.refresh", "Refresh", |s| {
                s.agent_history_refresh();
                s.refresh_agent_limits();
            })],
        ),
    ));
    for limit in limits {
        rows.push(limit_row(limit));
    }

    rows.push(settings_group_marker_desc(
        "Token usage and cost",
        "Totals from enabled external agents, priced per model where a price is known.",
    ));
    let cache_percent = (usage.cache_share * 100.0).round() as i64;
    if !analytics {
        rows.push(settings_info_row(
            "settings_a.usage.analytics",
            tr("settings_a.usage.analytics_off"),
        ));
    } else {
        rows.push(settings_info_row(
            "Total usage",
            format!(
                "{} {} · {} {} · {} {} · {}% {}",
                format_tokens(usage.totals.total()),
                tr("tokens"),
                format_usd(usage.cost_usd),
                tr("estimated"),
                usage.active_days,
                tr("active days"),
                cache_percent,
                tr("cached")
            ),
        ));
    }
    if analytics && !usage.unpriced_models.is_empty() {
        rows.push(settings_info_row(
            "Unpriced models",
            format!(
                "{}: {}",
                tr("Cost excludes"),
                usage.unpriced_models.join(", ")
            ),
        ));
    }
    for provider in usage.providers.iter().filter(|_| analytics) {
        rows.push(settings_info_row(
            "Provider usage",
            format!(
                "{} · {} {} · {} · {} {}",
                provider.source.label(),
                format_tokens(provider.tokens.total()),
                tr("tokens"),
                format_usd(provider.cost_usd),
                provider.events,
                tr("events")
            ),
        ));
    }

    rows.push(settings_group_marker_desc(
        "Session history",
        "Recent sessions from enabled agents. Resume runs the CLI in a terminal tab; Import copies the transcript into a new chat.",
    ));
    if !notice.is_empty() {
        rows.push(settings_info_row("Last action", notice));
    }
    if sessions.is_empty() {
        rows.push(settings_info_row(
            "No sessions yet",
            "Enable a source above to list its sessions here.".to_owned(),
        ));
    }
    for (index, meta) in sessions.iter().take(LISTED_SESSIONS).enumerate() {
        rows.push(anchored(
            state,
            kp,
            &format!("usage-session-{index}"),
            session_row(state, cols, kp, index, meta),
        ));
    }
    if sessions.len() > LISTED_SESSIONS {
        rows.push(settings_info_row(
            "More sessions",
            tr_args(
                "korean.settings.more_sessions_are_indexed_for_search",
                &[("n", Arg::Usize(sessions.len() - LISTED_SESSIONS))],
            ),
        ));
    }
    rows
}
