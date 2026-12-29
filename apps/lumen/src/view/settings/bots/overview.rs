//! One bot's page and its agent, tool, pull request and activity rows.

use super::*;

pub(super) fn bot_page(state: &State, bot: &Bot, cols: SettingsCols, kp: &str) -> Vec<El> {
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

pub(super) const fn lumen_bots_soul_file() -> &'static str {
    "SOUL.md"
}

pub(super) fn agent_rows(
    state: &State,
    bot: &Bot,
    cols: SettingsCols,
    kp: &str,
    field_w: f32,
) -> Vec<El> {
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

pub(super) fn tool_rows(state: &State, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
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

pub(super) fn pr_watch_rows(
    state: &State,
    bot: &Bot,
    cols: SettingsCols,
    kp: &str,
    field_w: f32,
) -> Vec<El> {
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

pub(super) fn activity_rows(state: &State, bot: &Bot) -> Vec<El> {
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
