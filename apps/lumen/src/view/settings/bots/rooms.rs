//! Group room rows.

use super::*;

pub(super) fn room_rows(
    state: &State,
    bot: &Bot,
    cols: SettingsCols,
    kp: &str,
    field_w: f32,
) -> Vec<El> {
    let rooms = state.bots_rooms_for(&bot.id);
    let mut rows = vec![settings_group_marker_desc(
        "Group rooms",
        "Chats where this bot answers with other bots. In a room it answers only messages that mention it or reply to it.",
    )];
    for room in rooms {
        let id = room.id.clone();
        let detail = tr_args(
            "bots.room.detail",
            &[
                ("service", Arg::Str(room.connector.title())),
                ("chat", Arg::Str(&room.chat)),
            ],
        );
        rows.push(settings_action_row(
            cols,
            &room.name,
            &detail,
            vec![
                named_button(
                    state,
                    kp,
                    &format!("bots.room.members.{}", room.id),
                    "settings_a.bots_ui.members_button",
                    format!("{} {}", tr("settings_a.bots_ui.members_button"), room.name),
                    {
                        let id = room.id.clone();
                        move |s| s.bots_go(BotPage::Members(id.clone()))
                    },
                ),
                destructive_action(
                    state,
                    kp,
                    &format!("bots.room.remove.{}", room.id),
                    "settings_a.bots_ui.leave_room",
                    state
                        .settings_ui()
                        .confirm_armed(&crate::state::Confirm::BotRoomRemove(room.id.clone())),
                    move |s| s.bots_leave_room(&id),
                )
                .label(format!(
                    "{} {}",
                    tr("settings_a.bots_ui.leave_room"),
                    room.name
                )),
            ],
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Room name",
        "Shown on this page.",
        vec![text_field(
            state,
            kp,
            SettingsField::BotRoomName,
            "Ops",
            field_w,
        )],
    ));
    rows.push(settings_action_row(
        cols,
        "Chat id",
        "The group or channel id. Chat rooms answer only mentions.",
        vec![text_field(
            state,
            kp,
            SettingsField::BotRoomChat,
            "-100200300",
            field_w,
        )],
    ));
    let ui = state.settings_ui();
    let room_ready = !ui.text(SettingsField::BotRoomName).trim().is_empty()
        && !ui.text(SettingsField::BotRoomChat).trim().is_empty();
    rows.push(settings_action_row(
        cols,
        "Add this bot to a room",
        "Pick the service the room is on.",
        ConnectorKind::ALL
            .into_iter()
            .filter(|kind| kind.form().rooms)
            .map(|kind| {
                bots_controls::gated_button(
                    state,
                    kp,
                    &format!("bots.room.add.{}", kind.slug()),
                    kind.title(),
                    Some(format!("{} {}", kind.title(), tr("Add room"))),
                    room_ready,
                    move |s| s.bots_add_room(kind),
                )
            })
            .collect(),
    ));
    rows
}
