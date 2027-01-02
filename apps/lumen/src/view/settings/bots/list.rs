//! The bot list and picking an avatar.

use super::*;
use crate::view::theme::{ALPHA_SOFT, CONTROL_COMPACT, RADIUS_MD};

pub(super) fn list_page(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.bots_prefs();
    let mut rows = vec![
        settings_group_marker(""),
        anchored(
            state,
            kp,
            "bots-enabled",
            settings_switch_row(
                state,
                cols,
                "Enable bots",
                "Lists your bots, local and remote. Local ones can answer messages and run automations. When off, bots are only hidden: files, memory and chats stay.",
                prefs.enabled,
                &format!("{kp}settings.bots.enabled"),
                State::bots_set_enabled,
            ),
        ),
        settings_group_marker("Automatic cleanup"),
        anchored(
            state,
            kp,
            "bots-cleanup",
            settings_switch_row(
                state,
                cols,
                "Delete finished bot workspaces",
                "Removes a workspace once the bot's work is merged or it sat unused for 7 days. Uncommitted changes and unmerged branches are always kept.",
                prefs.cleanup_finished,
                &format!("{kp}settings.bots.cleanup"),
                State::bots_set_cleanup_finished,
            ),
        ),
        settings_group_marker_desc("This computer", "Bots run here while Lumen is open."),
        anchored(
            state,
            kp,
            "bots-new",
            settings_action_row(
                cols,
                "New bot",
                "Start from a template or a blank bot.",
                vec![
                    action_button(state, kp, "bots.templates", "Templates…", |s| {
                        s.bots_open_templates()
                    }),
                    action_button(state, kp, "bots.import", "Import…", |s| {
                        s.bots_open_import();
                    }),
                    action_button(state, kp, "bots.blank", "Blank bot", |s| {
                        s.bots_open_new();
                    }),
                ],
            ),
        ),
    ];
    for bot in state.bots_list() {
        let id = bot.id.clone();
        let detail = list_detail(state, bot);
        rows.push(settings_action_row(
            cols,
            &bot.name,
            &detail,
            vec![named_button(
                state,
                kp,
                &format!("bots.open.{}", bot.id),
                "Open",
                format!("{} {}", tr("Open"), bot.name),
                move |s| s.bots_open(Some(&id)),
            )],
        ));
    }
    rows
}

/// `plan` -> `Plan`.
pub(in super::super) fn mode_title(mode: BotMode) -> String {
    let label = mode.label();
    let mut chars = label.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

pub(in super::super) fn list_detail(state: &State, bot: &Bot) -> String {
    let running = state
        .bots_sidebar_rows()
        .iter()
        .any(|row| row.id == bot.id && row.running);
    let state_word = if bot.paused {
        tr("Paused")
    } else if running {
        tr("Listening")
    } else {
        tr("Idle")
    };
    let agent = if bot.agent.model.is_empty() {
        tr("Default agent")
    } else {
        bot.agent.model.clone()
    };
    format!(
        "{state_word} · {agent} · {}",
        tr(&mode_title(bot.agent.mode))
    )
}

pub(super) fn connector_status_text(
    status: &ConnectorStatus,
    configured: bool,
    elsewhere: bool,
) -> String {
    match status {
        ConnectorStatus::Connected(who) => {
            tr_args("bots.status.connected", &[("name", Arg::Str(who))])
        }
        ConnectorStatus::Connecting => tr("Connecting…"),
        ConnectorStatus::Retrying(why) => {
            tr_args("bots.status.retrying", &[("reason", Arg::Str(why))])
        }
        ConnectorStatus::Failed(why) => why.clone(),
        ConnectorStatus::Stopped if configured && elsewhere => {
            tr("ui_polish.bots.running_elsewhere")
        }
        ConnectorStatus::Stopped if configured => tr("Not running"),
        ConnectorStatus::Stopped => tr("Not set up"),
    }
}

/// The current picture and a button that opens the choices: most visits never change it.
pub(super) fn avatar_row(state: &State, bot: &Bot, cols: SettingsCols, kp: &str) -> El {
    let preview =
        crate::view::widgets::blob::blob_avatar_with(&bot.id, &bot.avatar, &bot.name, 28.0);
    let open = state.settings_disclosed("bot-avatar");
    let change = action_button(
        state,
        kp,
        "bots.photo.change",
        "ui_polish.bots.change",
        |s| {
            s.settings_toggle_disclosure("bot-avatar");
        },
    )
    .access(lumen_framework::AccessInfo::default().with_expanded(open));
    settings_action_row(
        cols,
        "Avatar",
        "Upload an image up to 2 MB (PNG, JPEG, GIF or WebP). Empty uses the letter tile.",
        vec![preview, change],
    )
}

/// Choose a picture: an image file, or one of the bundled characters.
pub(super) fn avatar_picker_rows(
    state: &State,
    bot: &Bot,
    cols: SettingsCols,
    kp: &str,
    field_w: f32,
) -> Vec<El> {
    let mut rows = Vec::new();
    let mut avatar_controls = vec![
        text_field(
            state,
            kp,
            SettingsField::BotAvatarPath,
            "Image file path",
            field_w,
        ),
        action_button(
            state,
            kp,
            "bots.photo.browse",
            "a11y_i18n.settings.browse",
            |s| {
                s.pick_settings_file(SettingsField::BotAvatarPath);
            },
        ),
        bots_controls::gated_button(
            state,
            kp,
            "bots.photo.set",
            "Set avatar",
            None,
            !state
                .settings_ui()
                .text(SettingsField::BotAvatarPath)
                .trim()
                .is_empty(),
            |s| {
                s.bots_apply_avatar_field();
            },
        ),
    ];
    if !bot.avatar.is_empty() {
        avatar_controls.push(action_button(
            state,
            kp,
            "bots.photo.remove",
            "Remove avatar",
            |s| {
                s.bots_clear_avatar();
            },
        ));
    }
    rows.push(settings_action_row(
        cols,
        "ui_polish.bots.picture_file",
        "",
        avatar_controls,
    ));
    // Bundled blob characters: 50 pictures in an 8-column grid, deterministic per bot id.
    let current_blob = crate::view::widgets::blob::blob_for_avatar(&bot.id, &bot.avatar);
    let cell = CONTROL_COMPACT;
    let gap = 4.0_f32;
    let per_row = 8usize;
    let grid_w = per_row as f32 * cell + (per_row - 1) as f32 * gap;
    let grid_lines = 50usize.div_ceil(per_row);
    let grid_h = grid_lines as f32 * cell + (grid_lines.saturating_sub(1)) as f32 * gap;
    let mut grid = col()
        .key(format!("{kp}bots.picture.grid"))
        .role("radiogroup")
        .label(tr("Bot picture"))
        .size(Size::Fixed(grid_w), Size::Fixed(grid_h))
        .gap(gap);
    for chunk in (1..=50).collect::<Vec<_>>().chunks(per_row) {
        let mut line = row().size(Size::Fixed(grid_w), Size::Fixed(cell)).gap(gap);
        for &number in chunk {
            let selected = current_blob == number;
            let key = format!("{kp}bots.blob.{number}");
            let hovered = is_hovered(state, &key);
            let mut button = crate::view::widgets::press::Pressable::new(
                key,
                tr_args("korean.bots.blob", &[("number", Arg::Usize(number))]),
            )
            .rest(if selected || hovered {
                fg_u8(ALPHA_SOFT)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .role("radio")
                    .control()
                    .checked(selected)
                    .size(Size::Fixed(cell), Size::Fixed(cell))
                    .radius(RADIUS_MD)
                    .border(
                        if selected {
                            t().ring
                        } else {
                            Color::TRANSPARENT
                        },
                        if selected { 2.0 } else { 0.0 },
                    )
                    .center()
                    .child(crate::view::widgets::blob::blob_avatar_with(
                        &bot.id,
                        &format!("blob:{number:02}"),
                        &tr_args("korean.bots.blob", &[("number", Arg::Usize(number))]),
                        20.0,
                    )),
                move |s: &mut State| {
                    s.bots_set_blob_avatar(number);
                },
            );
            if hovered {
                button = button.fill(fg_u8(ALPHA_SOFT));
            }
            line = line.child(button);
        }
        grid = grid.child(line);
    }
    rows.push(settings_action_row(
        cols,
        &crate::view::i18n::tr("korean.bots.bot_picture"),
        &crate::view::i18n::tr("korean.bots.pick_a_blob_character_each_bot_starts_with_one_c"),
        vec![grid],
    ));
    rows
}
