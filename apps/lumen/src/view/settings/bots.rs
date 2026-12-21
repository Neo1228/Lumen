//! Bots pane: the global switches and bot list, and one bot's page (identity, agent, soul,
//! memory, connectors, schedules and activity).

use crate::state::bots::{
    AccessRequest, Bot, BotMode, BotScope, ConnectorKind, ConnectorStatus, EventKind, Item,
    ItemStatus, WebhookProvider,
};
use crate::state::i18n::Arg;
use crate::state::{Board, SettingsField};
use crate::theme_tokens::{fg_u8, mix};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{
    action_button, action_button_width, danger_button, named_button, text_field,
};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, controls_width, settings_action_row, settings_group_marker,
    settings_group_marker_desc, settings_info_row, settings_select_row, settings_switch_row,
    settings_toggle_row,
};
use crate::view::text::fit_text;
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_LG, RADIUS_MD, dim, edges, fg_text, muted,
};
use crate::view::widgets::{is_hovered, spacer};

pub(super) fn bots_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    match state.bots_selected() {
        Some(bot) if state.bots_enabled() => bot_page(state, bot, cols, kp),
        _ => list_page(state, cols, kp),
    }
}

fn list_page(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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
                "Show local and remote bots and let local bots receive messages and run automations. Turning this off hides bots but keeps files, memory and chats.",
                prefs.enabled,
                &format!("{kp}settings.bots.enabled"),
                State::bots_set_enabled,
            ),
        ),
        settings_switch_row(
            state,
            cols,
            "Ask before switching a bot’s agent",
            "settings_a.bots.confirm_agent_desc",
            prefs.confirm_agent_switch,
            &format!("{kp}settings.bots.confirm_agent"),
            State::bots_set_confirm_agent_switch,
        ),
        settings_switch_row(
            state,
            cols,
            "Queue follow-ups while a bot works",
            "settings_a.bots.queue_desc",
            prefs.queue_followups,
            &format!("{kp}settings.bots.queue"),
            State::bots_set_queue_followups,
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
                "Delete after the bot’s work lands or after 7 idle days. Keep workspaces with uncommitted changes and retain unmerged branches.",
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
fn mode_title(mode: BotMode) -> String {
    let label = mode.label();
    let mut chars = label.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn list_detail(state: &State, bot: &Bot) -> String {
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

fn connector_status_text(status: &ConnectorStatus, configured: bool) -> String {
    match status {
        ConnectorStatus::Connected(who) => {
            tr_args("bots.status.connected", &[("name", Arg::Str(who))])
        }
        ConnectorStatus::Connecting => tr("Connecting…"),
        ConnectorStatus::Retrying(why) => {
            tr_args("bots.status.retrying", &[("reason", Arg::Str(why))])
        }
        ConnectorStatus::Failed(why) => why.clone(),
        ConnectorStatus::Stopped if configured => tr("Not running"),
        ConnectorStatus::Stopped => tr("Not set up"),
    }
}

fn bot_page(state: &State, bot: &Bot, cols: SettingsCols, kp: &str) -> Vec<El> {
    let field_w = if cols.stacked {
        (cols.content_w
            - 8.0
            - action_button_width("Set avatar")
            - action_button_width("Remove avatar")
            - 12.0)
            .max(120.0)
    } else {
        280.0
    };
    let mut rows = Vec::new();
    // Identity.
    rows.push(settings_group_marker_desc(
        "Bot",
        "Name, home folder and whether it listens.",
    ));
    rows.push(settings_action_row(
        cols,
        "Back to bots",
        "All bots and the global switches.",
        vec![
            action_button(state, kp, "bots.back", "Back", |s| s.bots_open(None)),
            action_button(state, kp, "bots.share", "Share…", |s| {
                s.bots_open_share();
            }),
        ],
    ));
    rows.push(settings_action_row(
        cols,
        "Name",
        "Press Enter to save. A taken name gets a number.",
        vec![text_field(
            state,
            kp,
            SettingsField::BotName,
            "Bot name",
            field_w,
        )],
    ));
    let mut avatar_controls = vec![
        text_field(
            state,
            kp,
            SettingsField::BotAvatarPath,
            "Path to a PNG, JPEG, GIF or WebP image",
            field_w,
        ),
        action_button(state, kp, "bots.photo.set", "Set avatar", |s| {
            s.bots_apply_avatar_field();
        }),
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
        "Avatar",
        "Upload an image up to 2 MB (PNG, JPEG, GIF or WebP). Empty uses the letter tile.",
        avatar_controls,
    ));
    // Bundled blob characters: 50 pictures in an 8-column grid, deterministic per bot id.
    let current_blob = crate::view::widgets::blob::blob_for_avatar(&bot.id, &bot.avatar);
    let cell = 26.0_f32;
    let gap = 4.0_f32;
    let per_row = 8usize;
    let grid_w = per_row as f32 * cell + (per_row - 1) as f32 * gap;
    let grid_lines = 50usize.div_ceil(per_row);
    let grid_h = grid_lines as f32 * cell + (grid_lines.saturating_sub(1)) as f32 * gap;
    let mut grid = col()
        .key(format!("{kp}bots.picture.grid"))
        .role("radiogroup")
        .label("Bot picture")
        .size(Size::Fixed(grid_w), Size::Fixed(grid_h))
        .gap(gap);
    for chunk in (1..=50).collect::<Vec<_>>().chunks(per_row) {
        let mut line = row().size(Size::Fixed(grid_w), Size::Fixed(cell)).gap(gap);
        for &number in chunk {
            let selected = current_blob == number;
            let key = format!("{kp}bots.blob.{number}");
            let hovered = is_hovered(state, &key);
            let mut button = row()
                .button(key, format!("Blob {number}"))
                .role("radio")
                .checked(selected)
                .size(Size::Fixed(cell), Size::Fixed(cell))
                .radius(7.0)
                .border(
                    if selected {
                        t().ring
                    } else {
                        Color::TRANSPARENT
                    },
                    if selected { 2.0 } else { 0.0 },
                )
                .center()
                .fill(if selected || hovered {
                    fg_u8(14)
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |s: &mut State| {
                    s.bots_set_blob_avatar(number);
                })
                .child(crate::view::widgets::blob::blob_avatar_with(
                    &bot.id,
                    &format!("blob:{number:02}"),
                    &format!("Blob {number}"),
                    20.0,
                ));
            if hovered {
                button = button.fill(fg_u8(14));
            }
            line = line.child(button);
        }
        grid = grid.child(line);
    }
    rows.push(settings_action_row(
        cols,
        "Bot picture",
        "Pick a blob character; each bot starts with one chosen from its id.",
        vec![grid],
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "Paused",
        "A paused bot ignores messages and skips its schedules.",
        bot.paused,
        &format!("{kp}settings.bots.paused"),
        State::bots_set_paused,
    ));
    rows.push(settings_group_marker("Notifications"));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings_a.bots.mute_notifications",
        "settings_a.bots.mute_notifications_desc",
        !bot.notifications,
        &format!("{kp}settings.bots.notifications"),
        State::bots_set_notifications_muted,
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings_a.bots.notify_needs_permission",
        "settings_a.bots.notify_needs_permission_desc",
        bot.notify_needs_permission,
        &format!("{kp}settings.bots.notify.needs_permission"),
        State::bots_set_notify_needs_permission,
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings_a.bots.notify_task_complete",
        "settings_a.bots.notify_task_complete_desc",
        bot.notify_task_complete,
        &format!("{kp}settings.bots.notify.task_complete"),
        State::bots_set_notify_task_complete,
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings_a.bots.notify_could_not_finish",
        "settings_a.bots.notify_could_not_finish_desc",
        bot.notify_could_not_finish,
        &format!("{kp}settings.bots.notify.could_not_finish"),
        State::bots_set_notify_could_not_finish,
    ));
    rows.push(settings_info_row("Home folder", state.bots_home_label(bot)));
    let chat_id = bot.id.clone();
    let has_chat = !bot.home_session.is_empty();
    rows.push(settings_action_row(
        cols,
        "Home chat",
        "Open or continue this bot’s chat as a Lumen chat session.",
        vec![named_button(
            state,
            kp,
            "bots.home_chat",
            if has_chat {
                "Continue chat"
            } else {
                "Open chat"
            },
            format!(
                "{} {}",
                tr(if has_chat {
                    "Continue chat"
                } else {
                    "Open chat"
                }),
                bot.name
            ),
            move |s| s.bots_open_home_chat(&chat_id),
        )],
    ));
    // Agent.
    rows.extend(agent_rows(state, bot, cols, kp, field_w));
    // Soul.
    rows.push(settings_group_marker_desc(
        "Soul",
        "Who the bot is, in its own file. Edit it like any other file.",
    ));
    if let Some((lines, words, description, starter)) = state.bots_soul_summary() {
        let detail = if starter {
            tr("Still the starter text. The bot rewrites it in its first chat.")
        } else {
            format!("{description} ({lines} · {words})")
        };
        rows.push(settings_action_row(
            cols,
            "SOUL.md",
            &detail,
            vec![action_button(
                state,
                kp,
                "bots.soul.open",
                "Open soul file",
                |s| {
                    s.bots_open_file(lumen_bots_soul_file());
                },
            )],
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Standing instructions",
        "Added after the soul on every run. Press Enter to save.",
        vec![text_field(
            state,
            kp,
            SettingsField::BotInstructions,
            "Always answer in Korean",
            field_w,
        )],
    ));
    // Memory.
    rows.extend(memory_rows(state, cols, kp, field_w));
    // Items.
    rows.extend(items_rows(state, bot, cols, kp, field_w));
    // Look around.
    rows.extend(look_rows(state, bot, cols, kp, field_w));
    // Connectors.
    rows.extend(connector_rows(state, bot, cols, kp, field_w));
    // Group rooms.
    rows.extend(room_rows(state, bot, cols, kp, field_w));
    // Tools and MCP servers.
    rows.extend(tool_rows(state, cols, kp, field_w));
    // Pull request watch.
    rows.extend(pr_watch_rows(state, bot, cols, kp, field_w));
    // Webhooks.
    rows.extend(webhook_rows(state, bot, cols, kp, field_w));
    // Schedules.
    rows.extend(schedule_rows(state, bot, cols, kp, field_w));
    // Activity.
    rows.extend(activity_rows(state, bot));
    // Danger.
    rows.push(settings_group_marker_desc(
        "Delete bot",
        "Removes the bot, its home folder, memory and saved tokens.",
    ));
    let armed = state
        .settings_ui()
        .confirm_armed(&crate::state::Confirm::BotRemove(bot.id.clone()));
    rows.push(settings_action_row(
        cols,
        "Delete this bot",
        "This cannot be undone.",
        vec![danger_button(
            state,
            kp,
            "bots.delete",
            "Delete bot…",
            armed,
            |s| s.bots_delete_selected(),
        )],
    ));
    rows
}

const fn lumen_bots_soul_file() -> &'static str {
    "SOUL.md"
}

fn agent_rows(state: &State, bot: &Bot, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    let choices = state.bots_agent_choices();
    let default_label = tr("Follow the app default");
    let labels: Vec<String> = std::iter::once(default_label)
        .chain(choices.iter().map(|c| c.label.clone()))
        .collect();
    let keys: Vec<String> = (0..labels.len())
        .map(|i| format!("settings.bots.agent.{i}"))
        .collect();
    let current = choices
        .iter()
        .position(|c| c.provider == bot.agent.provider && c.model == bot.agent.model)
        .map_or(0, |i| i + 1);
    let options: Vec<(&str, &str, bool, usize)> = labels
        .iter()
        .zip(&keys)
        .enumerate()
        .map(|(i, (label, key))| (label.as_str(), key.as_str(), i == current, i))
        .collect();
    let mode_labels: Vec<String> = BotMode::ALL.iter().map(|m| tr(&mode_title(*m))).collect();
    let mode_keys: Vec<String> = BotMode::ALL
        .iter()
        .map(|m| format!("settings.bots.mode.{}", m.label()))
        .collect();
    let mode_options: Vec<(&str, &str, bool, BotMode)> = BotMode::ALL
        .iter()
        .enumerate()
        .map(|(i, m)| {
            (
                mode_labels[i].as_str(),
                mode_keys[i].as_str(),
                bot.agent.mode == *m,
                *m,
            )
        })
        .collect();
    let (scope_kind, scope_text) = match &bot.scope {
        BotScope::Home => (0u8, ""),
        BotScope::Project { .. } => (1, ""),
        BotScope::Worktree { .. } => (2, ""),
    };
    let _ = scope_text;
    let scope_labels = [
        tr("Its home folder"),
        tr("A project folder"),
        tr("A git worktree"),
    ];
    let scope_keys = [
        "settings.bots.scope.0",
        "settings.bots.scope.1",
        "settings.bots.scope.2",
    ];
    let scope_options: Vec<(&str, &str, bool, u8)> = (0u8..3)
        .map(|i| {
            (
                scope_labels[usize::from(i)].as_str(),
                scope_keys[usize::from(i)],
                scope_kind == i,
                i,
            )
        })
        .collect();
    let mut rows = vec![
        settings_group_marker_desc(
            "Agent",
            "Which agent answers, how much it may do and where it works.",
        ),
        settings_select_row(
            state,
            cols,
            "Agent",
            "The model that answers this bot.",
            &options,
            "bots_agent",
            kp,
            State::bots_pick_agent,
        ),
        settings_toggle_row(
            state,
            cols,
            "Permissions",
            "Plan only reads. Build edits files. Full runs everything without asking.",
            &mode_options,
            kp,
            State::bots_set_mode,
        ),
        settings_select_row(
            state,
            cols,
            "Works in",
            "The folder the agent runs in.",
            &scope_options,
            "bots_scope",
            kp,
            State::bots_set_scope,
        ),
    ];
    if scope_kind != 0 {
        rows.push(settings_action_row(
            cols,
            if scope_kind == 1 {
                "Project folder"
            } else {
                "Repository"
            },
            "Absolute path. Press Enter to save.",
            vec![text_field(
                state,
                kp,
                SettingsField::BotScopePath,
                "/path/to/project",
                field_w,
            )],
        ));
    }
    rows
}

fn memory_rows(state: &State, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    let facts = state.bots_memory_facts();
    let mut rows = vec![settings_group_marker_desc(
        "Memory",
        "What the bot knows. Added to every run.",
    )];
    if facts.is_empty() {
        rows.push(settings_info_row(
            "Nothing remembered yet",
            tr("Add a fact below, or let the bot add its own."),
        ));
    }
    for fact in facts {
        let anchor = fact.anchor.clone();
        rows.push(settings_action_row(
            cols,
            &fact.text,
            "",
            vec![named_button(
                state,
                kp,
                &format!("bots.forget.{}", fact.anchor),
                "Forget",
                format!("{} {}", tr("Forget"), fact.text),
                move |s| s.bots_memory_forget(&anchor),
            )],
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Add a fact",
        "One short fact. Press Enter to save.",
        vec![text_field(
            state,
            kp,
            SettingsField::BotMemoryAdd,
            "Prefers short answers",
            field_w,
        )],
    ));
    for (index, entry) in state.bots_memory_history().into_iter().take(3).enumerate() {
        let title = tr_args(
            "bots.memory.history_row",
            &[
                ("op", Arg::Str(&entry.op)),
                ("source", Arg::Str(&entry.source)),
            ],
        );
        let detail = if entry.after.is_empty() {
            entry.before.clone()
        } else {
            entry.after.clone()
        };
        rows.push(settings_action_row(
            cols,
            &title,
            &detail,
            vec![named_button(
                state,
                kp,
                &format!("bots.undo.{index}"),
                "Undo",
                format!("{} {}", tr("Undo"), detail),
                move |s| s.bots_memory_undo(&entry),
            )],
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Open memory file",
        "MEMORY.md in the bot’s folder.",
        vec![
            action_button(state, kp, "bots.memory.tidy", "Remove duplicates", |s| {
                s.bots_memory_tidy()
            }),
            action_button(
                state,
                kp,
                "bots.memory.tidy_model",
                "Tidy with model",
                |s| s.bots_memory_tidy_model(),
            ),
            action_button(state, kp, "bots.memory.open", "Open memory file", |s| {
                s.bots_open_file("MEMORY.md")
            }),
        ],
    ));
    rows
}

fn connector_rows(state: &State, bot: &Bot, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    let mut rows = vec![settings_group_marker_desc(
        "Connectors",
        "Chat services the bot listens on. Tokens are stored apart from the bot’s files.",
    )];
    for kind in ConnectorKind::ALL {
        let config = bot.connector(kind);
        let status = state.bots_connector_status(&bot.id, kind);
        let text = connector_status_text(&status, config.is_some());
        let open = state.bots_connector_open() == Some(kind);
        rows.push(settings_action_row(
            cols,
            kind.title(),
            &text,
            vec![action_button(
                state,
                kp,
                &format!("bots.connector.{}", kind.slug()),
                if open {
                    "Close"
                } else if config.is_some() {
                    "Edit"
                } else {
                    "Set up"
                },
                move |s| s.bots_toggle_connector_form(kind),
            )],
        ));
        if open {
            rows.extend(connector_form(state, bot, kind, cols, kp, field_w));
        }
    }
    for request in state.bots_access_requests(&bot.id) {
        rows.push(access_row(state, &request, cols, kp));
    }
    rows
}

fn connector_form(
    state: &State,
    bot: &Bot,
    kind: ConnectorKind,
    cols: SettingsCols,
    kp: &str,
    field_w: f32,
) -> Vec<El> {
    let mut rows = Vec::new();
    let token_fields = [
        SettingsField::BotTokenA,
        SettingsField::BotTokenB,
        SettingsField::BotTokenC,
    ];
    let lark = matches!(kind, ConnectorKind::Lark | ConnectorKind::Feishu);
    for (index, (field, (name, label))) in token_fields
        .into_iter()
        .zip(kind.secret_fields())
        .enumerate()
    {
        let saved = state.bots_has_secret(&bot.id, kind, name);
        let hint = if saved {
            "Saved. Type to replace it."
        } else if lark && index == 0 {
            "From Credentials & Basic Info in the developer console. Turn on the bot and the event \"Receive messages\" with the long connection."
        } else {
            "Paste it here. It is stored apart from the bot’s files."
        };
        rows.push(settings_action_row(
            cols,
            label,
            hint,
            vec![text_field(
                state,
                kp,
                field,
                if saved {
                    "••••••••"
                } else {
                    "Token"
                },
                field_w,
            )],
        ));
    }
    if kind == ConnectorKind::Slack {
        rows.push(settings_action_row(
            cols,
            "Create Slack app",
            "Paste a configuration token (xoxe-) above, then create the app from the bot’s manifest. Open the install link, then paste the bot token and app token.",
            vec![action_button(
                state,
                kp,
                "bots.slack.create_app",
                "Create Slack app",
                |state: &mut State| {
                    state.bots_create_slack_app();
                },
            )],
        ));
    }
    let imessage = kind == ConnectorKind::IMessage;
    if !imessage {
        rows.push(settings_action_row(
            cols,
            "Allowed chats",
            "Chat or channel ids, separated by commas. Everyone in them may ask.",
            vec![text_field(
                state,
                kp,
                SettingsField::BotChats,
                "123456789, -100200300",
                field_w,
            )],
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Allowed people",
        if imessage {
            "Your own iMessage address: a phone number with country code, or an email. Only your conversation with yourself is read."
        } else {
            "User ids, separated by commas. Nobody else gets an answer."
        },
        vec![text_field(
            state,
            kp,
            SettingsField::BotUsers,
            if imessage {
                "me@mail.test, +15550100000"
            } else {
                "42, 77"
            },
            field_w,
        )],
    ));
    if kind == ConnectorKind::Telegram
        && let Some(code) = state.bots_telegram_claim_code()
    {
        rows.push(settings_info_row(
            "Telegram pairing code",
            format!("{code} · send it to the bot in a Telegram private chat to claim it"),
        ));
    }
    let mut controls = vec![action_button(
        state,
        kp,
        "bots.connector.save",
        "Save and connect",
        move |s| {
            s.bots_save_connector(kind);
        },
    )];
    if bot.connector(kind).is_some() {
        controls.push(action_button(
            state,
            kp,
            "bots.connector.remove",
            "Remove",
            move |s| {
                s.bots_remove_connector(kind);
            },
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Apply",
        if imessage {
            "Saving restarts this connector. Lumen needs Full Disk Access to read Messages and Automation permission to send."
        } else {
            "Saving restarts this connector."
        },
        controls,
    ));
    rows
}

fn access_row(state: &State, request: &AccessRequest, cols: SettingsCols, kp: &str) -> El {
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

fn schedule_rows(state: &State, bot: &Bot, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    let mut rows = vec![settings_group_marker_desc(
        "Schedules",
        "Prompts the bot runs by itself. The answer goes to its first allowed chat.",
    )];
    for item in &bot.schedules {
        let (run_id, toggle_id, remove_id) = (item.id.clone(), item.id.clone(), item.id.clone());
        let on = item.enabled;
        rows.push(settings_action_row(
            cols,
            &item.label,
            &format!(
                "{} · {}",
                item.schedule,
                if on { tr("On") } else { tr("Off") }
            ),
            vec![
                named_button(
                    state,
                    kp,
                    &format!("bots.sched.run.{}", item.id),
                    "Run now",
                    format!("{} {}", tr("Run now"), item.label),
                    move |s| s.bots_run_schedule_now(&run_id),
                ),
                named_button(
                    state,
                    kp,
                    &format!("bots.sched.toggle.{}", item.id),
                    if on { "Turn off" } else { "Turn on" },
                    format!(
                        "{} {}",
                        tr(if on { "Turn off" } else { "Turn on" }),
                        item.label
                    ),
                    move |s| s.bots_set_schedule_enabled(&toggle_id, !on),
                ),
                named_button(
                    state,
                    kp,
                    &format!("bots.sched.remove.{}", item.id),
                    "Remove",
                    format!("{} {}", tr("Remove"), item.label),
                    move |s| s.bots_remove_schedule(&remove_id),
                ),
            ],
        ));
    }
    rows.push(settings_action_row(
        cols,
        "When",
        "Five-field cron, such as 0 9 * * 1-5 for weekdays at 9.",
        vec![text_field(
            state,
            kp,
            SettingsField::BotCron,
            "0 9 * * 1-5",
            field_w,
        )],
    ));
    rows.push(settings_action_row(
        cols,
        "Prompt",
        "What the bot should do. Press Enter to add it, turned off.",
        vec![text_field(
            state,
            kp,
            SettingsField::BotPrompt,
            "Summarise yesterday’s pull requests",
            field_w,
        )],
    ));
    rows
}

fn status_label(status: ItemStatus) -> String {
    tr(&format!("bots.item_status.{}", status.slug()))
}

const ITEM_LANE_PAD: f32 = 8.0;
const ITEM_HEADER_H: f32 = 22.0;
const ITEM_CARD_H: f32 = 54.0;
const ITEM_GAP: f32 = 6.0;
const ITEM_EMPTY_H: f32 = 28.0;

fn items_rows(state: &State, bot: &Bot, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    let _ = bot;
    let items = state.bots_items();
    let mut rows = vec![settings_group_marker_desc(
        "Items",
        "Work the bot tracks. Drag an item to another column, or press its status button to move it to the next one.",
    )];
    if items.is_empty() {
        rows.push(settings_info_row(
            "No items yet",
            tr("Add one below or let the bot add its own."),
        ));
    } else {
        rows.extend(items_board(state, &items, cols, kp));
    }
    rows.push(settings_action_row(
        cols,
        "Add an item",
        "Press Enter to add it as Open.",
        vec![text_field(
            state,
            kp,
            SettingsField::BotItemAdd,
            "Review PR #412",
            field_w,
        )],
    ));
    rows
}

/// One lane per status, stacked; every item is a card that can be dragged to another lane.
fn items_board(state: &State, items: &[Item], cols: SettingsCols, kp: &str) -> Vec<El> {
    state.kanban_reset(Board::Items);
    let drag = state
        .kanban_drag()
        .filter(|drag| drag.board == Board::Items);
    let lane_w = cols.content_w.max(240.0);
    let card_w = lane_w - 2.0 * ITEM_LANE_PAD;
    let mut lanes = Vec::new();
    for status in ItemStatus::ALL {
        let slug = status.slug();
        let in_lane: Vec<&Item> = items.iter().filter(|item| item.status == status).collect();
        let lane_key = format!("{kp}bots.items.lane.{slug}");
        state.kanban_lane(&lane_key, Board::Items, slug);
        let drop_here = drag
            .as_ref()
            .is_some_and(|drag| drag.over.as_deref() == Some(slug));
        let label = status_label(status);
        let lane_aria = tr_args(
            "a11y_i18n.plural.dashboard.lane_aria",
            &[("lane", Arg::Str(&label)), ("n", Arg::Usize(in_lane.len()))],
        );
        let mut lane = col()
            .key(lane_key)
            .role("list")
            .label(lane_aria)
            .fill(if drop_here {
                mix(t().accent, t().panel_surface, 24.0)
            } else {
                t().panel_surface
            })
            .border(
                if drop_here {
                    t().ring
                } else {
                    t().panel_border
                },
                1.0,
            )
            .radius(RADIUS_LG)
            .padding(Edges::all(ITEM_LANE_PAD))
            .gap(ITEM_GAP)
            .child(
                row()
                    .size(Size::Fixed(card_w), Size::Fixed(ITEM_HEADER_H))
                    .align(Align::Center)
                    .gap(8.0)
                    .child(
                        El::text(label.clone(), FS_SMALL, fg_text())
                            .semibold()
                            .fit_content()
                            .height(Size::Fixed(17.0)),
                    )
                    .child(spacer())
                    .child(
                        El::text(in_lane.len().to_string(), FS_TINY, muted())
                            .fit_content()
                            .height(Size::Fixed(16.0)),
                    ),
            );
        let mut lane_h = 2.0 * ITEM_LANE_PAD + ITEM_HEADER_H;
        if in_lane.is_empty() {
            lane = lane.child(
                row()
                    .size(Size::Fixed(card_w), Size::Fixed(ITEM_EMPTY_H))
                    .center()
                    .child(
                        El::text(tr("dashboard.lane_empty"), FS_SMALL, dim())
                            .fit_content()
                            .height(Size::Fixed(17.0)),
                    ),
            );
            lane_h += ITEM_GAP + ITEM_EMPTY_H;
        }
        for item in in_lane {
            lane = lane.child(item_card(state, item, status, card_w, kp, drag.as_ref()));
            lane_h += ITEM_GAP + ITEM_CARD_H;
        }
        lanes.push(lane.size(Size::Fixed(lane_w), Size::Fixed(lane_h)));
    }
    lanes
}

fn item_card(
    state: &State,
    item: &Item,
    status: ItemStatus,
    width: f32,
    kp: &str,
    drag: Option<&crate::state::CardDragView>,
) -> El {
    let card_key = format!("{kp}bots.items.card.{}", item.id);
    state.kanban_card(&card_key, Board::Items, status.slug(), &item.id);
    let carried = drag.is_some_and(|drag| drag.card == item.id);
    let selected = state.bots_selected_item().as_deref() == Some(item.id.as_str());
    let cycle_id = item.id.clone();
    let remove_id = item.id.clone();
    let next = status_label(status.next());
    let buttons = vec![
        named_button(
            state,
            kp,
            &format!("bots.item.cycle.{}", item.id),
            &next,
            format!("{} {} -> {}", tr("Move"), item.title, next),
            move |s| {
                s.bots_cycle_item(&cycle_id);
            },
        ),
        named_button(
            state,
            kp,
            &format!("bots.item.remove.{}", item.id),
            "Remove",
            format!("{} {}", tr("Remove"), item.title),
            move |s| s.bots_remove_item(&remove_id),
        ),
    ];
    let buttons_w = controls_width(&buttons);
    let text_w = (width - 16.0 - buttons_w - 8.0).max(60.0);
    let detail = if item.detail.is_empty() {
        String::new()
    } else {
        fit_text(&item.detail, FS_TINY, text_w, false)
    };
    row()
        .key(card_key)
        .role("listitem")
        .label(item.title.clone())
        .size(Size::Fixed(width), Size::Fixed(ITEM_CARD_H))
        .fill(if carried || selected {
            fg_u8(8)
        } else {
            t().background
        })
        .border(
            if selected {
                t().accent
            } else {
                t().panel_border
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .padding(edges(8.0, 6.0, 8.0, 6.0))
        .gap(8.0)
        .align(Align::Center)
        .child(
            col()
                .size(Size::Fixed(text_w), Size::Fixed(ITEM_CARD_H - 14.0))
                .gap(2.0)
                .justify(Justify::Center)
                .child(
                    El::text(
                        fit_text(&item.title, FS_BODY, text_w, true),
                        FS_BODY,
                        fg_text(),
                    )
                    .semibold()
                    .fit_content()
                    .height(Size::Fixed(18.0)),
                )
                .child(
                    El::text(detail, FS_TINY, muted())
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                ),
        )
        .child(
            row()
                .size(Size::Fixed(buttons_w), Size::Fixed(24.0))
                .gap(6.0)
                .align(Align::Center)
                .children(buttons),
        )
}

fn look_rows(state: &State, bot: &Bot, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    let mut rows = vec![
        settings_group_marker_desc(
            "Look around",
            "A scheduled scan of the workspace. The report is saved in the home folder and logged in the home chat.",
        ),
        settings_switch_row(
            state,
            cols,
            "Look around on a schedule",
            "Reads the workspace and notes what changed or needs attention.",
            bot.look_around.enabled,
            &format!("{kp}settings.bots.look_enabled"),
            State::bots_set_look_around,
        ),
    ];
    if bot.look_around.enabled {
        rows.push(settings_action_row(
            cols,
            "When",
            "Five-field cron, such as 0 9 * * 1-5.",
            vec![text_field(
                state,
                kp,
                SettingsField::BotLookSchedule,
                "0 9 * * 1-5",
                field_w,
            )],
        ));
        rows.push(settings_action_row(
            cols,
            "Look for",
            "What the scan should focus on. Press Enter to save.",
            vec![text_field(
                state,
                kp,
                SettingsField::BotLookPrompt,
                "Stale branches and open reviews",
                field_w,
            )],
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Look now",
        "Run a look-around scan right away.",
        vec![action_button(state, kp, "bots.look.now", "Look now", |s| {
            s.bots_run_look_now()
        })],
    ));
    for name in state.bots_look_reports(bot) {
        let open = name.clone();
        let bot_clone = bot.clone();
        let report_label = tr("Report");
        rows.push(settings_action_row(
            cols,
            &name,
            &report_label,
            vec![named_button(
                state,
                kp,
                &format!("bots.look.report.{name}"),
                "Open",
                format!("{} {}", tr("Open"), name),
                move |s| s.bots_open_report(&bot_clone, &open),
            )],
        ));
    }
    rows
}

fn room_rows(state: &State, bot: &Bot, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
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
            vec![named_button(
                state,
                kp,
                &format!("bots.room.remove.{}", room.id),
                "Remove",
                format!("{} {}", tr("Remove"), room.name),
                move |s| s.bots_remove_room(&id),
            )],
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
    rows.push(settings_action_row(
        cols,
        "Add this bot to a room",
        "Pick the service the room is on.",
        vec![
            named_button(
                state,
                kp,
                "bots.room.add.telegram",
                "Telegram",
                format!("{} Telegram", tr("Add room")),
                |s| s.bots_add_room(ConnectorKind::Telegram),
            ),
            named_button(
                state,
                kp,
                "bots.room.add.slack",
                "Slack",
                format!("{} Slack", tr("Add room")),
                |s| s.bots_add_room(ConnectorKind::Slack),
            ),
            named_button(
                state,
                kp,
                "bots.room.add.discord",
                "Discord",
                format!("{} Discord", tr("Add room")),
                |s| s.bots_add_room(ConnectorKind::Discord),
            ),
        ],
    ));
    rows
}

fn tool_rows(state: &State, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    let configured = state.bots_mcp_configured();
    let mut rows = vec![settings_group_marker_desc(
        "Tools and MCP servers",
        "Limit which tools and MCP servers the bot may use.",
    )];
    if !configured.is_empty() {
        rows.push(settings_info_row(
            "Configured MCP servers",
            configured.join(", "),
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Tools",
        "Comma-separated tool names. Empty allows whatever the agent allows. Press Enter to save.",
        vec![text_field(
            state,
            kp,
            SettingsField::BotTools,
            "read_file, run_tests",
            field_w,
        )],
    ));
    rows.push(settings_action_row(
        cols,
        "MCP servers",
        "Comma-separated names from the bot’s mcp.json. Empty uses every configured server.",
        vec![text_field(
            state,
            kp,
            SettingsField::BotMcpServers,
            "docs, repo",
            field_w,
        )],
    ));
    rows
}

fn pr_watch_rows(state: &State, bot: &Bot, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    vec![
        settings_group_marker_desc(
            "Pull request watch",
            "Polls repositories and runs the bot when a pull request opens, changes, merges or closes.",
        ),
        settings_switch_row(
            state,
            cols,
            "Watch pull requests",
            "Checks the repositories every few minutes.",
            bot.pr_watch.enabled,
            &format!("{kp}settings.bots.pr_watch"),
            State::bots_set_pr_watch,
        ),
        settings_action_row(
            cols,
            "Repositories",
            "owner/name, separated by commas. Press Enter to save.",
            vec![text_field(
                state,
                kp,
                SettingsField::BotPrRepos,
                "lumen-org/lumen",
                field_w,
            )],
        ),
        settings_action_row(
            cols,
            "Token",
            "Saved apart from the bot’s files. Leave empty for public repositories.",
            vec![text_field(
                state,
                kp,
                SettingsField::BotPrToken,
                "••••••••",
                field_w,
            )],
        ),
    ]
}

fn webhook_rows(state: &State, bot: &Bot, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    let mut rows = vec![settings_group_marker_desc(
        "Webhooks",
        "Signed deliveries from GitHub or Linear start the bot. Point the provider at the companion server’s webhook address.",
    )];
    for hook in &bot.webhooks {
        let id = hook.id.clone();
        let path = state.bots_webhook_path(bot, hook);
        rows.push(settings_action_row(
            cols,
            &format!("{} webhook", hook.provider.title()),
            &path,
            vec![named_button(
                state,
                kp,
                &format!("bots.webhook.remove.{}", hook.id),
                "Remove",
                format!("{} {} webhook", tr("Remove"), hook.provider.title()),
                move |s| s.bots_remove_webhook(&id),
            )],
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Signing secret",
        "At least 8 characters. Stored apart from the bot’s files.",
        vec![text_field(
            state,
            kp,
            SettingsField::BotWebhookSecret,
            "••••••••",
            field_w,
        )],
    ));
    rows.push(settings_action_row(
        cols,
        "Add a webhook",
        "Uses the signing secret above.",
        vec![
            named_button(
                state,
                kp,
                "bots.webhook.add.github",
                "GitHub",
                format!("{} GitHub webhook", tr("Add")),
                |s| s.bots_add_webhook(WebhookProvider::GitHub),
            ),
            named_button(
                state,
                kp,
                "bots.webhook.add.linear",
                "Linear",
                format!("{} Linear webhook", tr("Add")),
                |s| s.bots_add_webhook(WebhookProvider::Linear),
            ),
        ],
    ));
    rows
}

fn activity_rows(state: &State, bot: &Bot) -> Vec<El> {
    let mut rows = vec![settings_group_marker_desc(
        "Activity",
        "The last things this bot did.",
    )];
    let events = state.bots_events(&bot.id);
    if events.is_empty() {
        rows.push(settings_info_row(
            "Nothing yet",
            tr("Messages, replies and runs show up here."),
        ));
    }
    for event in events {
        let kind = match event.kind {
            EventKind::Started => "Started",
            EventKind::Stopped => "Stopped",
            EventKind::Connected => "Connected",
            EventKind::Received => "Message",
            EventKind::Replied => "Replied",
            EventKind::Declined => "Declined",
            EventKind::Limited => "Rate limited",
            EventKind::Command => "Command",
            EventKind::Error => "Error",
            EventKind::ScheduleRun => "Scheduled run",
            EventKind::LookAround => "Look-around run",
            EventKind::PrWatch => "Pull request",
            EventKind::Webhook => "Webhook",
            EventKind::Cleanup => "Cleanup",
            EventKind::Item => "Item",
            EventKind::Tidy => "Memory tidy",
        };
        rows.push(settings_info_row(kind, event.text));
    }
    rows
}
