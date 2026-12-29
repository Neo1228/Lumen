//! Bots pane: the global switches and bot list, and one bot's page (identity, agent, soul,
//! memory, connectors, schedules and activity).

use crate::icons::{self, AppIcon};
use crate::state::bots::{
    Bot, BotMode, BotScope, ConnectorKind, ConnectorStatus, EventKind, WebhookProvider,
};
use crate::state::i18n::Arg;
use crate::state::{BotPage, SettingsField};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{
    action_button, action_button_width, danger_button, named_button, text_field,
};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_info_row, settings_select_row, settings_switch_row, settings_toggle_row,
};
use crate::view::settings::{bots_access, bots_controls, bots_home, bots_items};
use crate::view::theme::ALPHA_SOFT;
use crate::view::theme::RADIUS_MD;
use crate::view::theme::{ICON_LG, fg_text, muted};
use crate::view::widgets::is_hovered;

pub(super) fn bots_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    match state.bots_selected() {
        Some(bot) if state.bots_enabled() => match state.bots_page() {
            BotPage::Overview => bot_page(state, bot, cols, kp),
            BotPage::WhoCanAsk(kind) => {
                bots_access::who_can_ask_rows(state, bot, *kind, cols, kp, sub_field_w(cols))
            }
            BotPage::Members(room) => bots_access::members_rows(state, room, cols, kp),
        },
        _ => list_page(state, cols, kp),
    }
}

/// Width of the text fields on a subpage.
fn sub_field_w(cols: SettingsCols) -> f32 {
    if cols.stacked {
        (cols.content_w - 8.0 - action_button_width("Add") - 12.0).max(120.0)
    } else {
        220.0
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
        settings_group_marker("Automatic cleanup"),
        anchored(
            state,
            kp,
            "bots-cleanup",
            settings_switch_row(
                state,
                cols,
                "Delete finished bot workspaces",
                "Delete after the bot's work lands or after 7 idle days. Keep workspaces with uncommitted changes and retain unmerged branches.",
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
pub(super) fn mode_title(mode: BotMode) -> String {
    let label = mode.label();
    let mut chars = label.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

pub(super) fn list_detail(state: &State, bot: &Bot) -> String {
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

fn connector_status_text(status: &ConnectorStatus, configured: bool, elsewhere: bool) -> String {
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
fn avatar_row(state: &State, bot: &Bot, cols: SettingsCols, kp: &str) -> El {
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
fn avatar_picker_rows(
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
    let cell = 26.0_f32;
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
    let mut rows = bots_home::overview_rows(state, bot, cols, kp);
    // Identity.
    rows.push(settings_group_marker_desc(
        "Bot",
        "Name, home folder and whether it listens.",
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
    rows.push(avatar_row(state, bot, cols, kp));
    if state.settings_disclosed("bot-avatar") {
        rows.extend(avatar_picker_rows(state, bot, cols, kp, field_w));
    }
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
        &crate::view::i18n::tr("korean.bots.open_or_continue_this_bot_s_chat_as_a_lumen_chat"),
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
    rows.extend(bots_items::items_rows(state, cols, kp, field_w));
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
    if bot.takes_remote_input_with_writes() {
        rows.push(settings_info_row(
            "platform_cli.bots.remote_warning_title",
            tr("platform_cli.bots.remote_warning"),
        ));
    }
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
                if state
                    .settings_ui()
                    .confirm_armed(&crate::state::Confirm::MemoryForget(anchor.clone()))
                {
                    "session.undo.confirm_again"
                } else {
                    "Forget"
                },
                format!("{} {}", tr("Forget"), fact.text),
                move |s| {
                    if s.settings_confirm(crate::state::Confirm::MemoryForget(anchor.clone())) {
                        s.bots_memory_forget(&anchor);
                    }
                },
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
        &crate::view::i18n::tr("korean.bots.memory_md_in_the_bot_s_folder"),
        vec![
            action_button(state, kp, "bots.memory.tidy", "Remove duplicates", |s| {
                s.bots_memory_tidy()
            }),
            action_button(
                state,
                kp,
                "bots.memory.tidy_model",
                &crate::view::i18n::tr("korean.bots.tidy_with_model"),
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
        &crate::view::i18n::tr("korean.bots.chat_services_the_bot_listens_on_tokens_are_stor"),
    )];
    for kind in ConnectorKind::ALL {
        let config = bot.connector(kind);
        let status = state.bots_connector_status(&bot.id, kind);
        let text = connector_status_text(&status, config.is_some(), state.bots_hosted_elsewhere());
        let open = state.bots_connector_open() == Some(kind);
        let mut controls = Vec::new();
        if config.is_some() {
            controls.push(named_button(
                state,
                kp,
                &format!("bots.connector.who.{}", kind.slug()),
                "settings_a.bots_ui.who_button",
                format!("{} {}", tr("settings_a.bots_ui.who_button"), kind.title()),
                move |s| s.bots_go(BotPage::WhoCanAsk(kind)),
            ));
        }
        controls.push(action_button(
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
        ));
        let mut beside = cols;
        beside.content_w -= ICON_LG + 10.0;
        let line = settings_action_row(beside, kind.title(), &text, controls);
        let mark = crate::view::brand_marks::mark_el(kind.slug(), ICON_LG, fg_text())
            .unwrap_or_else(|| El::icon(icons::svg(AppIcon::MessageSquare), ICON_LG, muted()));
        let height = line.style.height;
        rows.push(
            row()
                .size(Size::Grow(1.0), height)
                .align(Align::Center)
                .gap(10.0)
                .child(mark)
                .child(line),
        );
        if open {
            rows.extend(connector_form(state, bot, kind, cols, kp, field_w));
        }
    }
    for request in state.bots_access_requests(&bot.id) {
        rows.push(bots_access::access_row(state, &request, cols, kp));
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
            &crate::view::i18n::tr("korean.bots.paste_it_here_it_is_stored_apart_from_the_bot_s")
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
            &crate::view::i18n::tr("korean.bots.paste_a_configuration_token_xoxe_above_then_crea"),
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
            tr_args(
                "korean.bots.send_it_to_the_bot_in_a_telegram_private_chat_to",
                &[("code", Arg::Str(&code))],
            ),
        ));
    }
    let ready = kind
        .secret_fields()
        .iter()
        .enumerate()
        .any(|(index, (name, _))| {
            state.bots_has_secret(&bot.id, kind, name)
                || !state
                    .settings_ui()
                    .text(
                        [
                            SettingsField::BotTokenA,
                            SettingsField::BotTokenB,
                            SettingsField::BotTokenC,
                        ][index.min(2)],
                    )
                    .trim()
                    .is_empty()
        })
        || kind.secret_fields().is_empty();
    let mut controls = vec![bots_controls::gated_button(
        state,
        kp,
        "bots.connector.save",
        "Save and connect",
        None,
        ready,
        move |s| {
            s.bots_save_connector(kind);
        },
    )];
    if bot.connector(kind).is_some() {
        let armed = state
            .settings_ui()
            .confirm_armed(&crate::state::Confirm::BotConnectorRemove(format!(
                "{}/{}",
                bot.id,
                kind.slug()
            )));
        controls.push(danger_button(
            state,
            kp,
            "bots.connector.remove",
            "Remove",
            armed,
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
                bots_controls::gated_button(
                    state,
                    kp,
                    &format!("bots.sched.run.{}", item.id),
                    "Run now",
                    Some(format!("{} {}", tr("Run now"), item.label)),
                    !bot.paused,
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
                danger_button(
                    state,
                    kp,
                    &format!("bots.sched.remove.{}", item.id),
                    "Remove",
                    state
                        .settings_ui()
                        .confirm_armed(&crate::state::Confirm::BotScheduleRemove(item.id.clone())),
                    move |s| s.bots_remove_schedule(&remove_id),
                )
                .label(format!("{} {}", tr("Remove"), item.label)),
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
            &crate::view::i18n::tr("korean.bots.summarise_yesterday_s_pull_requests"),
            field_w,
        )],
    ));
    rows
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
                danger_button(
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
        vec![
            bots_controls::gated_button(
                state,
                kp,
                "bots.room.add.telegram",
                "Telegram",
                Some(format!("{} Telegram", tr("Add room"))),
                room_ready,
                |s| s.bots_add_room(ConnectorKind::Telegram),
            ),
            bots_controls::gated_button(
                state,
                kp,
                "bots.room.add.slack",
                "Slack",
                Some(format!("{} Slack", tr("Add room"))),
                room_ready,
                |s| s.bots_add_room(ConnectorKind::Slack),
            ),
            bots_controls::gated_button(
                state,
                kp,
                "bots.room.add.discord",
                "Discord",
                Some(format!("{} Discord", tr("Add room"))),
                room_ready,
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
        &crate::view::i18n::tr("korean.bots.comma_separated_names_from_the_bot_s_mcp_json_em"),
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
            &crate::view::i18n::tr("korean.bots.saved_apart_from_the_bot_s_files_leave_empty_for"),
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
        &crate::view::i18n::tr("korean.bots.signed_deliveries_from_github_or_linear_start_th"),
    )];
    for hook in &bot.webhooks {
        let id = hook.id.clone();
        let url = state.bots_webhook_url(bot, hook);
        let copied = url.clone();
        rows.push(settings_action_row(
            cols,
            &if hook.provider == WebhookProvider::Generic {
                crate::view::i18n::tr("phone.webhook_other").to_string()
            } else {
                format!("{} webhook", hook.provider.title())
            },
            &url,
            vec![
                action_button(
                    state,
                    kp,
                    &format!("bots.webhook.copy.{}", hook.id),
                    "settings.copy",
                    move |s| s.bots_copy_webhook_url(&copied),
                ),
                danger_button(
                    state,
                    kp,
                    &format!("bots.webhook.remove.{}", hook.id),
                    "Remove",
                    state
                        .settings_ui()
                        .confirm_armed(&crate::state::Confirm::BotWebhookRemove(hook.id.clone())),
                    move |s| s.bots_remove_webhook(&id),
                )
                .label(format!(
                    "{} {} webhook",
                    tr("Remove"),
                    hook.provider.title()
                )),
            ],
        ));
    }
    if !bot.webhooks.is_empty() {
        // A webhook sender is on the internet; this computer's address is not.
        rows.push(settings_info_row(
            "phone.webhook_reach_title",
            tr_args(
                "phone.webhook_not_public",
                &[(
                    "port",
                    Arg::Str(&state.settings_ui().mobile().port().to_string()),
                )],
            ),
        ));
    }
    let secret_ready = state
        .settings_ui()
        .text(SettingsField::BotWebhookSecret)
        .trim()
        .len()
        >= 8;
    rows.push(settings_action_row(
        cols,
        "Signing secret",
        &crate::view::i18n::tr("korean.bots.at_least_8_characters_stored_apart_from_the_bot"),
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
            bots_controls::gated_button(
                state,
                kp,
                "bots.webhook.add.github",
                "GitHub",
                Some(tr_args(
                    "korean.settings.github_webhook",
                    &[("action", Arg::Str(&tr("Add")))],
                )),
                secret_ready,
                |s| s.bots_add_webhook(WebhookProvider::GitHub),
            ),
            bots_controls::gated_button(
                state,
                kp,
                "bots.webhook.add.linear",
                "Linear",
                Some(tr_args(
                    "korean.settings.linear_webhook",
                    &[("action", Arg::Str(&tr("Add")))],
                )),
                secret_ready,
                |s| s.bots_add_webhook(WebhookProvider::Linear),
            ),
            bots_controls::gated_button(
                state,
                kp,
                "bots.webhook.add.generic",
                "phone.webhook_other",
                Some(crate::view::i18n::tr("phone.webhook_add_other").to_string()),
                secret_ready,
                |s| s.bots_add_webhook(WebhookProvider::Generic),
            ),
        ],
    ));
    if bot
        .webhooks
        .iter()
        .any(|hook| hook.provider == WebhookProvider::Generic)
    {
        rows.push(settings_info_row(
            "phone.webhook_other",
            crate::view::i18n::tr("phone.webhook_other_how").to_string(),
        ));
    }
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
