//! Schedules and look-around scans.

use super::*;

pub(super) fn schedule_rows(
    state: &State,
    bot: &Bot,
    cols: SettingsCols,
    kp: &str,
    field_w: f32,
) -> Vec<El> {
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
                destructive_action(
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

pub(super) fn look_rows(
    state: &State,
    bot: &Bot,
    cols: SettingsCols,
    kp: &str,
    field_w: f32,
) -> Vec<El> {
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
