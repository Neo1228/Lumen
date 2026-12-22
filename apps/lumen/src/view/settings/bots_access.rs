//! Subpages of one bot: who can ask it through a connector, and the members of a group room.
//! Both edit allow-lists and rooms the bot host already enforces.

use crate::state::bots::{AccessRequest, Bot, ConnectorKind};
use crate::state::i18n::Arg;
use crate::state::{BotPage, SettingsField};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::bots_controls::gated_button;
use crate::view::settings::fields::{action_button, danger_button, named_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, settings_action_row, settings_group_marker_desc, settings_info_row,
};

fn back_row(state: &State, cols: SettingsCols, kp: &str) -> El {
    settings_action_row(
        cols,
        "settings_a.bots_ui.back_title",
        "",
        vec![action_button(state, kp, "bots.page.back", "Back", |s| {
            s.bots_go(BotPage::Overview)
        })],
    )
}

pub(super) fn access_row(
    state: &State,
    request: &AccessRequest,
    cols: SettingsCols,
    kp: &str,
) -> El {
    let who = if request.user_name.is_empty() {
        request.user.clone()
    } else {
        format!("{} ({})", request.user_name, request.user)
    };
    let title = tr_args(
        "bots.access.asked",
        &[
            ("who", Arg::Str(&who)),
            ("service", Arg::Str(request.connector.title())),
        ],
    );
    let detail = tr_args(
        "a11y_i18n.plural.bots.access.detail",
        &[
            ("chat", Arg::Str(&request.chat)),
            ("n", Arg::Usize(request.count as usize)),
        ],
    );
    let deny_request = request.clone();
    let allow_request = request.clone();
    settings_action_row(
        cols,
        &title,
        &detail,
        vec![
            named_button(
                state,
                kp,
                &format!("bots.deny.{}.{}", request.connector.slug(), request.user),
                "Deny",
                format!("{} {who}", tr("Deny")),
                move |s| s.bots_deny_request(&deny_request),
            ),
            named_button(
                state,
                kp,
                &format!("bots.allow.{}.{}", request.connector.slug(), request.user),
                "Allow",
                format!("{} {who}", tr("Allow")),
                move |s| s.bots_allow_request(&allow_request),
            ),
        ],
    )
}

/// The "Who can ask" page of one connector.
pub(super) fn who_can_ask_rows(
    state: &State,
    bot: &Bot,
    kind: ConnectorKind,
    cols: SettingsCols,
    kp: &str,
    field_w: f32,
) -> Vec<El> {
    let Some(config) = bot.connector(kind) else {
        return vec![
            settings_group_marker_desc(
                "settings_a.bots_ui.who_title",
                "settings_a.bots_ui.who_desc",
            ),
            back_row(state, cols, kp),
            settings_info_row(kind.title(), tr("settings_a.bots_ui.connector_missing")),
        ];
    };
    let ui = state.settings_ui();
    let mut rows = vec![
        settings_group_marker_desc(
            "settings_a.bots_ui.who_title",
            "settings_a.bots_ui.who_desc",
        ),
        back_row(state, cols, kp),
        settings_info_row(
            kind.title(),
            tr_args(
                "settings_a.bots_ui.reach_counts",
                &[
                    ("people", Arg::Usize(config.allowed_users.len())),
                    ("chats", Arg::Usize(config.allowed_chats.len())),
                ],
            ),
        ),
    ];
    if config.allowed_users.is_empty() && config.allowed_chats.is_empty() {
        rows.push(settings_info_row(
            "settings_a.bots_ui.warn_none_title",
            tr("settings_a.bots_ui.warn_none"),
        ));
    } else if !config.allowed_chats.is_empty() {
        let mode = tr(&super::bots::mode_title(bot.agent.mode));
        rows.push(settings_info_row(
            "settings_a.bots_ui.warn_chat_title",
            tr_args("settings_a.bots_ui.warn_chat", &[("mode", Arg::Str(&mode))]),
        ));
    }
    for request in state
        .bots_access_requests(&bot.id)
        .into_iter()
        .filter(|request| request.connector == kind)
    {
        rows.push(access_row(state, &request, cols, kp));
    }
    let mention_only = config.mention_only;
    rows.push(settings_action_row(
        cols,
        "settings_a.bots_ui.group_title",
        if mention_only {
            "settings_a.bots_ui.group_on"
        } else {
            "settings_a.bots_ui.group_off"
        },
        vec![action_button(
            state,
            kp,
            "bots.who.mention",
            if mention_only {
                "settings_a.bots_ui.group_set_all"
            } else {
                "settings_a.bots_ui.group_set_mentions"
            },
            move |s| s.bots_set_connector_mention_only(kind, !mention_only),
        )],
    ));
    // People.
    rows.push(settings_group_marker_desc(
        "settings_a.bots_ui.people_title",
        "settings_a.bots_ui.people_desc",
    ));
    for (index, user) in config.allowed_users.iter().enumerate() {
        let target = user.clone();
        rows.push(settings_action_row(
            cols,
            user,
            "settings_a.bots_ui.person_desc",
            vec![named_button(
                state,
                kp,
                &format!("bots.who.person.remove.{index}"),
                "Remove",
                format!("{} {user}", tr("Remove")),
                move |s| s.bots_revoke_person(kind, &target),
            )],
        ));
    }
    if config.allowed_users.is_empty() {
        rows.push(settings_info_row(
            "settings_a.bots_ui.no_people",
            tr("settings_a.bots_ui.no_people_desc"),
        ));
    }
    rows.push(settings_action_row(
        cols,
        "settings_a.bots_ui.add_person",
        "settings_a.bots_ui.add_person_desc",
        vec![
            text_field(state, kp, SettingsField::BotUsers, "42, 77", field_w),
            gated_button(
                state,
                kp,
                "bots.who.person.add",
                "Add",
                None,
                !ui.text(SettingsField::BotUsers).trim().is_empty(),
                move |s| s.bots_allow_people(kind),
            ),
        ],
    ));
    // Chats.
    rows.push(settings_group_marker_desc(
        "settings_a.bots_ui.chats_title",
        "settings_a.bots_ui.chats_desc",
    ));
    for (index, chat) in config.allowed_chats.iter().enumerate() {
        let target = chat.clone();
        rows.push(settings_action_row(
            cols,
            chat,
            "settings_a.bots_ui.chat_desc",
            vec![named_button(
                state,
                kp,
                &format!("bots.who.chat.remove.{index}"),
                "Remove",
                format!("{} {chat}", tr("Remove")),
                move |s| s.bots_revoke_chat(kind, &target),
            )],
        ));
    }
    if config.allowed_chats.is_empty() {
        rows.push(settings_info_row(
            "settings_a.bots_ui.no_chats",
            tr("settings_a.bots_ui.no_chats_desc"),
        ));
    }
    if kind != ConnectorKind::IMessage {
        rows.push(settings_action_row(
            cols,
            "settings_a.bots_ui.add_chat",
            "settings_a.bots_ui.add_chat_desc",
            vec![
                text_field(state, kp, SettingsField::BotChats, "-100200300", field_w),
                gated_button(
                    state,
                    kp,
                    "bots.who.chat.add",
                    "Add",
                    None,
                    !ui.text(SettingsField::BotChats).trim().is_empty(),
                    move |s| s.bots_allow_chats(kind),
                ),
            ],
        ));
    }
    rows
}

/// The members page of one group room.
pub(super) fn members_rows(state: &State, room_id: &str, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = vec![
        settings_group_marker_desc(
            "settings_a.bots_ui.members_title",
            "settings_a.bots_ui.members_desc",
        ),
        back_row(state, cols, kp),
    ];
    let Some(room) = state.bots_room(room_id) else {
        rows.push(settings_info_row(
            "settings_a.bots_ui.room_gone",
            tr("settings_a.bots_ui.room_gone_desc"),
        ));
        return rows;
    };
    rows.push(settings_info_row(
        &room.name,
        tr_args(
            "bots.room.detail",
            &[
                ("service", Arg::Str(room.connector.title())),
                ("chat", Arg::Str(&room.chat)),
            ],
        ),
    ));
    let id = room.id.clone();
    let mention_only = room.mention_only;
    rows.push(settings_action_row(
        cols,
        "settings_a.bots_ui.group_title",
        if mention_only {
            "settings_a.bots_ui.group_on"
        } else {
            "settings_a.bots_ui.group_off"
        },
        vec![action_button(
            state,
            kp,
            "bots.members.mention",
            if mention_only {
                "settings_a.bots_ui.group_set_all"
            } else {
                "settings_a.bots_ui.group_set_mentions"
            },
            move |s| s.bots_room_set_mention_only(&id, !mention_only),
        )],
    ));
    let bots = state.bots_list();
    let sole = room.bots.len() <= 1;
    for member in room
        .bots
        .iter()
        .filter_map(|id| bots.iter().find(|b| b.id == *id))
    {
        let (room_id, bot_id) = (room.id.clone(), member.id.clone());
        let agent = if member.agent.model.is_empty() {
            tr("Default agent")
        } else {
            member.agent.model.clone()
        };
        rows.push(settings_action_row(
            cols,
            &member.name,
            &agent,
            vec![gated_button(
                state,
                kp,
                &format!("bots.members.remove.{}", member.id),
                "Remove",
                Some(format!("{} {}", tr("Remove"), member.name)),
                !sole,
                move |s| s.bots_room_remove_member(&room_id, &bot_id),
            )],
        ));
    }
    rows.push(settings_group_marker_desc(
        "settings_a.bots_ui.add_member_title",
        "settings_a.bots_ui.add_member_desc",
    ));
    let outside: Vec<&Bot> = bots
        .iter()
        .filter(|bot| !room.bots.contains(&bot.id))
        .collect();
    for candidate in &outside {
        let (room_id, bot_id) = (room.id.clone(), candidate.id.clone());
        rows.push(settings_action_row(
            cols,
            &candidate.name,
            "settings_a.bots_ui.not_in_room",
            vec![named_button(
                state,
                kp,
                &format!("bots.members.add.{}", candidate.id),
                "Add",
                format!("{} {}", tr("Add"), candidate.name),
                move |s| s.bots_room_add_member(&room_id, &bot_id),
            )],
        ));
    }
    if outside.is_empty() {
        rows.push(settings_info_row(
            "settings_a.bots_ui.everyone_in",
            tr("settings_a.bots_ui.everyone_in_desc"),
        ));
    }
    let armed = state
        .settings_ui()
        .confirm_armed(&crate::state::Confirm::BotRoomRemove(room.id.clone()));
    let delete_id = room.id.clone();
    rows.push(settings_action_row(
        cols,
        "settings_a.bots_ui.delete_room",
        "settings_a.bots_ui.delete_room_desc",
        vec![danger_button(
            state,
            kp,
            "bots.members.delete",
            "settings_a.bots_ui.delete_room_button",
            armed,
            move |s| s.bots_remove_room(&delete_id),
        )],
    ));
    rows
}
