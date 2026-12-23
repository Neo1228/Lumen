//! The first screen of one bot's page: how it stands right now and what needs the owner, with
//! the actions that matter most one press away.

use crate::state::BotPage;
use crate::state::bots::{Bot, ConnectorKind, ConnectorStatus};
use crate::state::i18n::Arg;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::bots_controls::gated_button;
use crate::view::settings::bots_items::status_label;
use crate::view::settings::fields::action_button;
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, settings_action_row, settings_group_marker_desc, settings_info_row,
};

pub(super) fn overview_rows(state: &State, bot: &Bot, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = vec![settings_group_marker_desc(
        "settings_a.bots_ui.overview_title",
        "settings_a.bots_ui.overview_desc",
    )];
    // Navigation, not a setting: a plain button row above the facts about this bot.
    rows.insert(
        0,
        row()
            .size(Size::Fixed(cols.content_w), Size::Fixed(36.0))
            .align(Align::Center)
            .child(action_button(state, kp, "bots.back", "Back to bots", |s| {
                s.bots_open(None)
            }))
            .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
            .child(action_button(state, kp, "bots.share", "Share…", |s| {
                s.bots_open_share();
            })),
    );
    rows.push(settings_info_row(
        "Status",
        super::bots::list_detail(state, bot),
    ));
    // Connectors: how many are up, and the first one that is not.
    let connected = bot
        .connectors
        .iter()
        .filter(|config| {
            state
                .bots_connector_status(&bot.id, config.kind)
                .is_connected()
        })
        .count();
    if bot.connectors.is_empty() {
        rows.push(settings_info_row(
            "Connectors",
            tr("settings_a.bots_ui.no_connectors"),
        ));
    } else {
        rows.push(settings_info_row(
            "Connectors",
            tr_args(
                "settings_a.bots_ui.connectors_up",
                &[
                    ("up", Arg::Usize(connected)),
                    ("total", Arg::Usize(bot.connectors.len())),
                ],
            ),
        ));
    }
    for config in &bot.connectors {
        if let ConnectorStatus::Failed(why) | ConnectorStatus::Retrying(why) =
            state.bots_connector_status(&bot.id, config.kind)
        {
            rows.push(settings_info_row(
                &format!("{} · {}", config.kind.title(), tr("Error")),
                why,
            ));
        }
    }
    // Items per column.
    let counts = state.bots_item_counts();
    let line = counts
        .iter()
        .filter(|(_, n)| *n > 0)
        .map(|(status, n)| format!("{} {n}", status_label(*status)))
        .collect::<Vec<_>>()
        .join(" · ");
    rows.push(settings_info_row(
        "Items",
        if line.is_empty() {
            tr("No items yet")
        } else {
            line
        },
    ));
    let on = bot.schedules.iter().filter(|s| s.enabled).count();
    rows.push(settings_info_row(
        "Schedules",
        tr_args(
            "settings_a.bots_ui.schedules_on",
            &[
                ("on", Arg::Usize(on)),
                ("total", Arg::Usize(bot.schedules.len())),
            ],
        ),
    ));
    let requests = state.bots_access_requests(&bot.id);
    if let Some(first) = requests.first() {
        let kind = first.connector;
        rows.push(settings_action_row(
            cols,
            "settings_a.bots_ui.waiting_title",
            &tr_args(
                "settings_a.bots_ui.waiting_desc",
                &[("n", Arg::Usize(requests.len()))],
            ),
            vec![action_button(
                state,
                kp,
                "bots.overview.review",
                "settings_a.bots_ui.review",
                move |s| s.bots_go(BotPage::WhoCanAsk(kind)),
            )],
        ));
    }
    if let Some(event) = state.bots_events(&bot.id).into_iter().next() {
        rows.push(settings_info_row(
            "settings_a.bots_ui.last_activity",
            event.text,
        ));
    }
    // Quick actions.
    let first: Option<ConnectorKind> = bot.connectors.first().map(|config| config.kind);
    let chat_id = bot.id.clone();
    let paused = bot.paused;
    rows.push(settings_action_row(
        cols,
        "settings_a.bots_ui.quick_title",
        "settings_a.bots_ui.quick_desc",
        vec![
            action_button(
                state,
                kp,
                "bots.overview.chat",
                if bot.home_session.is_empty() {
                    "Open chat"
                } else {
                    "Continue chat"
                },
                move |s| s.bots_open_home_chat(&chat_id),
            ),
            gated_button(
                state,
                kp,
                "bots.overview.who",
                "settings_a.bots_ui.who_button",
                None,
                first.is_some(),
                move |s| {
                    if let Some(kind) = first {
                        s.bots_go(BotPage::WhoCanAsk(kind));
                    }
                },
            ),
            action_button(
                state,
                kp,
                "bots.overview.pause",
                if paused {
                    "settings_a.bots_ui.resume"
                } else {
                    "settings_a.bots_ui.pause"
                },
                move |s| s.bots_set_paused(!paused),
            ),
        ],
    ));
    rows
}
