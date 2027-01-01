//! Usage & session history pane: per-source opt-in readers, token/cost rollups, provider rate
//! limits and external sessions with import/resume actions.

use lumen_agent_history::{ProviderLimits, SessionMeta, Source};

use crate::state::{RoutedWork, SPEND_LIMIT_CHOICES, UsageParts, UsageSummary};
use crate::view::chat::metrics::{
    five_numbers, five_numbers_line, format_usd, miss_cost, miss_reason,
};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, named_button};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_control_row, settings_group_marker_desc,
    settings_info_row, settings_select_row, settings_switch_row,
};
use crate::view::text::format_tokens;
use crate::view::widgets::switch_control_with;
use lumen_i18n::Arg;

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
    settings_control_row(cols, title, &description, control, 36.0, 20.0)
}

/// One routed-work setting as a select: off (the chat's model), the composer's model, or the
/// model picked earlier when that differs.
fn routing_row(state: &State, cols: SettingsCols, kp: &str, work: RoutedWork, title: &str) -> El {
    let picked = state.routed_model(work).to_owned();
    let composer = state.selected_model().map(|model| model.id.clone());
    let off = tr("chat_agents.routing.off");
    let use_label = composer
        .as_ref()
        .map(|id| tr_args("chat_agents.routing.use", &[("model", Arg::Str(id))]));
    let (id, set): (&'static str, fn(&mut State, u8)) = match work {
        RoutedWork::Explore => ("route_explore", |s, choice| {
            route(s, RoutedWork::Explore, choice);
        }),
        RoutedWork::Side => ("route_side", |s, choice| {
            route(s, RoutedWork::Side, choice);
        }),
    };
    let mut options: Vec<(&str, &str, bool, u8)> =
        vec![(off.as_str(), "off", picked.is_empty(), 0)];
    let is_composer = composer.as_deref() == Some(picked.as_str());
    if let Some(label) = use_label.as_deref() {
        options.push((label, "composer", is_composer, 1));
    }
    if !picked.is_empty() && !is_composer {
        options.push((picked.as_str(), "picked", true, 2));
    }
    settings_select_row(state, cols, title, "", &options, id, kp, set)
}

/// Apply a routing choice: 0 turns routing off, 1 takes the composer's model, 2 keeps it.
fn route(state: &mut State, work: RoutedWork, choice: u8) {
    if choice < 2 {
        state.set_routed_model(work, choice == 1);
    }
}

fn limit_row(limits: &ProviderLimits) -> El {
    let title = crate::view::brand_marks::display_name(&limits.provider)
        .unwrap_or(limits.provider.as_str());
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

/// The five numbers and cache misses of this chat or all of them; nothing when none recorded.
fn chat_rows(rows: &mut Vec<El>, title: &str, usage: &UsageSummary) {
    if usage.parts.total() == 0 {
        return;
    }
    let mut lines = vec![format!(
        "{} · {}",
        five_numbers_line(usage.parts),
        format_usd(usage.cost_usd)
    )];
    if usage.unsplit_tokens > 0 {
        lines.push(format!(
            "{} {}",
            tr("shake.cost.unsplit"),
            format_tokens(usage.unsplit_tokens)
        ));
    }
    for miss in &usage.breaks {
        let reason = tr_args(
            "shake.cost.miss",
            &[
                ("reason", Arg::Str(&miss_reason(&miss.cause))),
                ("count", Arg::Str(&miss.count.to_string())),
            ],
        );
        lines.push(match miss_cost(miss) {
            Some(cost) => format!("{reason} · {cost}"),
            None => reason,
        });
    }
    rows.push(settings_info_row(title, lines.join("\n")));
}

/// A spending limit as a select over the offered amounts.
fn limit_select(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    (title, desc): (&str, &str),
    (id, current): (&'static str, u32),
    set: fn(&mut State, u32),
) -> El {
    let labels: Vec<String> = SPEND_LIMIT_CHOICES
        .iter()
        .map(|cents| match cents {
            0 => tr("sidebar_home.spend.off"),
            cents => format!("${}", cents / 100),
        })
        .collect();
    let keys: Vec<String> = SPEND_LIMIT_CHOICES
        .iter()
        .map(|cents| format!("settings.usage.{id}.{cents}"))
        .collect();
    let options: Vec<(&str, &str, bool, u32)> = SPEND_LIMIT_CHOICES
        .iter()
        .enumerate()
        .map(|(index, cents)| {
            (
                labels[index].as_str(),
                keys[index].as_str(),
                current == *cents,
                *cents,
            )
        })
        .collect();
    settings_select_row(state, cols, title, desc, &options, id, kp, set)
}

/// Usage analytics, session history sources, provider limits and recent sessions.
pub(in crate::view) fn usage_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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

    rows.push(settings_group_marker_desc("ui_polish.usage.spending", ""));
    chat_rows(&mut rows, "shake.cost.this_chat", &state.chat_usage());
    chat_rows(&mut rows, "shake.cost.all_chats", &state.all_chats_usage());
    let prefs_now = state.pane_prefs();
    rows.push(anchored(
        state,
        kp,
        "usage-spend",
        limit_select(
            state,
            cols,
            kp,
            ("sidebar_home.spend.title", "sidebar_home.spend.desc"),
            ("spend_limit", prefs_now.session_spend_limit_cents),
            State::set_session_spend_limit,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "usage-spend-day",
        limit_select(
            state,
            cols,
            kp,
            ("shake.spend.day_title", "shake.spend.day_desc"),
            ("spend_limit_day", prefs_now.daily_spend_limit_cents),
            State::set_daily_spend_limit,
        ),
    ));
    let (checked, stale) = state.price_table_date();
    let note = if stale {
        "shake.prices.old"
    } else {
        "shake.prices.checked"
    };
    rows.push(settings_info_row(
        "shell.popovers.cost",
        tr_args(note, &[("date", Arg::Str(checked))]),
    ));
    rows.push(settings_group_marker_desc("ui_polish.usage.records", ""));
    rows.push(anchored(
        state,
        kp,
        "usage-evidence",
        settings_switch_row(
            state,
            cols,
            "chat_agents.evidence.setting",
            "chat_agents.evidence.setting_desc",
            state.pane_prefs().evidence_ledger,
            &format!("{kp}settings.usage.evidence"),
            State::set_evidence_ledger,
        ),
    ));
    rows.push(settings_group_marker_desc(
        "chat_agents.routing.title",
        "chat_agents.routing.desc",
    ));
    rows.push(anchored(
        state,
        kp,
        "usage-route-explore",
        routing_row(
            state,
            cols,
            kp,
            RoutedWork::Explore,
            "chat_agents.routing.explore",
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "usage-route-side",
        routing_row(
            state,
            cols,
            kp,
            RoutedWork::Side,
            "chat_agents.routing.side",
        ),
    ));
    push_token_usage_rows(&mut rows, usage, analytics);
    push_session_history_rows(&mut rows, state, cols, kp, (sessions, &notice));
    rows
}

/// Totals, cost and the split by provider.
fn push_token_usage_rows(
    rows: &mut Vec<El>,
    usage: &lumen_agent_history::UsageReport,
    analytics: bool,
) {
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
            tr_args(
                "settings.usage.total_line",
                &[
                    ("tokens", Arg::Str(&format_tokens(usage.totals.total()))),
                    ("cost", Arg::Str(&format_usd(usage.cost_usd))),
                    ("days", Arg::Usize(usage.active_days)),
                    ("percent", Arg::Str(&cache_percent.to_string())),
                ],
            ),
        ));
    }
    if analytics && !usage.unpriced_models.is_empty() {
        rows.push(settings_info_row(
            "Unpriced models",
            tr_args(
                "settings.usage.cost_excludes",
                &[("models", Arg::Str(&usage.unpriced_models.join(", ")))],
            ),
        ));
    }
    if analytics && usage.totals.total() > 0 {
        let parts = UsageParts {
            input: usage.totals.input,
            cache_read: usage.totals.cache_read,
            cache_write: usage.totals.cache_write,
            output: usage.totals.output,
            aux_calls: 0,
            cost_usd: usage.cost_usd,
        };
        // External agents do not record which calls were auxiliary.
        let line = five_numbers(parts)[..4]
            .iter()
            .map(|(name, value)| format!("{name} {value}"))
            .collect::<Vec<_>>()
            .join(" · ");
        rows.push(settings_info_row("Total usage", line));
    }
    for provider in usage.providers.iter().filter(|_| analytics) {
        rows.push(settings_info_row(
            "Provider usage",
            tr_args(
                "settings.usage.provider_line",
                &[
                    ("name", Arg::Str(provider.source.label())),
                    ("tokens", Arg::Str(&format_tokens(provider.tokens.total()))),
                    ("cost", Arg::Str(&format_usd(provider.cost_usd))),
                    ("events", Arg::Usize(provider.events)),
                ],
            ),
        ));
    }
}

/// The listed sessions of the enabled sources.
fn push_session_history_rows(
    rows: &mut Vec<El>,
    state: &State,
    cols: SettingsCols,
    kp: &str,
    (sessions, notice): (&[SessionMeta], &str),
) {
    rows.push(settings_group_marker_desc(
        "Session history",
        "Recent sessions from enabled agents. Resume runs the CLI in a terminal tab; Import copies the transcript into a new session.",
    ));
    if !notice.is_empty() {
        rows.push(settings_info_row("Last action", notice.to_owned()));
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
}
