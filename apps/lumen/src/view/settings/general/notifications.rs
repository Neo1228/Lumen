//! The Notifications pane.

use super::*;
use crate::view::theme::{SPACE_2XL, SPACE_MD, SPACE_SM};
use crate::view::theme::{FS_EMPHASIS, LINE_H_BODY};
use crate::view::theme::{ROW_DETAIL_H};

/// One edge of the quiet-hours window: earlier, time value, later (30 minute steps).
pub(super) fn quiet_time_row(state: &State, cols: SettingsCols, kp: &str, start: bool) -> El {
    let prefs = state.settings_ui().prefs();
    let minutes = if start {
        prefs.quiet_start
    } else {
        prefs.quiet_end
    };
    let value = El::text(
        crate::state::format_minutes_of_day(minutes),
        FS_BODY,
        fg_text(),
    )
    .medium()
    .size(Size::Fixed(48.0), Size::Fixed(LINE_H_BODY))
    .center();
    let step = |id: &str, name: &str, icon: AppIcon, press: fn(&mut State)| {
        zoom_button(
            state,
            &format!("{kp}settings.{id}"),
            tr(name),
            icons::svg(icon),
            None,
            true,
            press,
        )
    };
    let controls = if start {
        vec![
            step(
                "quiet-start.earlier",
                "settings.quiet_hours_start_30_minutes_earlier",
                AppIcon::Minus,
                |s| s.adjust_quiet_start(-30),
            ),
            value,
            step(
                "quiet-start.later",
                "settings.quiet_hours_start_30_minutes_later",
                AppIcon::Plus,
                |s| s.adjust_quiet_start(30),
            ),
        ]
    } else {
        vec![
            step(
                "quiet-end.earlier",
                "settings.quiet_hours_end_30_minutes_earlier",
                AppIcon::Minus,
                |s| s.adjust_quiet_end(-30),
            ),
            value,
            step(
                "quiet-end.later",
                "settings.quiet_hours_end_30_minutes_later",
                AppIcon::Plus,
                |s| s.adjust_quiet_end(30),
            ),
        ]
    };
    settings_action_row(
        cols,
        if start {
            "settings.quiet_hours_start"
        } else {
            "settings.quiet_hours_end"
        },
        if start {
            "settings.local_time_the_do_not_disturb_schedule_starts"
        } else {
            "settings.local_time_the_do_not_disturb_schedule_ends"
        },
        controls,
    )
}

/// Element keys of the sound choices of `kind`.
pub(super) fn sound_keys(kind: &str) -> Vec<String> {
    NotifySound::ALL
        .iter()
        .map(|sound| format!("settings.sound.{kind}.{}", sound.label().to_lowercase()))
        .collect()
}

/// Select options for an event's notification sound.
pub(super) fn sound_options(
    keys: &[String],
    current: NotifySound,
) -> Vec<(&str, &str, bool, NotifySound)> {
    NotifySound::ALL
        .iter()
        .zip(keys)
        .map(|(&sound, key)| (sound.label(), key.as_str(), sound == current, sound))
        .collect()
}

pub(in crate::view) fn notifications_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = event_rows(state, cols, kp);
    rows.extend(where_rows(state, cols, kp));
    rows.extend(sound_rows(state, cols, kp));
    rows.extend(system_rows(state, cols, kp));
    rows
}

type EventRow<'a> =
    dyn Fn(Option<AppIcon>, &str, &str, bool, &str, fn(&mut State, bool)) -> El + 'a;

/// A switch with an optional glyph, greyed while notifications are off.
fn event_row<'a>(state: &'a State, cols: SettingsCols, kp: &'a str) -> Box<EventRow<'a>> {
    use crate::view::settings::rows::settings_switch_row_ex;
    let enabled = state.settings().notifications;
    Box::new(
        move |icon: Option<AppIcon>,
              title: &str,
              desc: &str,
              on: bool,
              id: &str,
              action: fn(&mut State, bool)| {
            anchored(
                state,
                kp,
                id,
                settings_switch_row_ex(
                    state,
                    cols,
                    icon,
                    title,
                    desc,
                    on,
                    &format!("{kp}settings.notify.{id}"),
                    !enabled,
                    action,
                ),
            )
        },
    )
}

/// The master switch, which events notify, and the performance notices.
fn event_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    use crate::view::settings::rows::settings_switch_row_ex;
    let prefs = state.settings_ui().prefs();
    let enabled = state.settings().notifications;
    let event_row = event_row(state, cols, kp);
    let mut rows = vec![
        settings_group_marker(""),
        anchored(
            state,
            kp,
            "notifications",
            settings_switch_row(
                state,
                cols,
                "settings_a.notify.enable_title",
                "settings_a.notify.enable_desc",
                enabled,
                &format!("{kp}settings.notify"),
                State::set_notifications,
            ),
        ),
        settings_group_marker("ui_polish.notify.group_events"),
        event_row(
            Some(AppIcon::CircleCheck),
            "settings.turn_complete",
            "fixup.notify.turn_desc",
            prefs.notifies(NotifyEvent::TurnComplete),
            "notify-turn",
            |s, on| s.set_notify_event(NotifyEvent::TurnComplete, on),
        ),
        event_row(
            Some(AppIcon::Bot),
            "settings_a.notify.agent_task_title",
            "settings_a.notify.agent_task_desc",
            prefs.notifies(NotifyEvent::AgentComplete),
            "notify-agent",
            State::set_notify_agent,
        ),
        event_row(
            Some(AppIcon::MessageCircleQuestion),
            "settings_a.notify.agent_input_title",
            "settings_a.notify.agent_input_desc",
            prefs.notifies(NotifyEvent::ApprovalNeeded),
            "notify-approval",
            State::set_notify_approval,
        ),
        event_row(
            Some(AppIcon::CircleAlert),
            "settings.errors",
            "fixup.notify.error_desc",
            prefs.notifies(NotifyEvent::Error),
            "notify-error",
            |s, on| s.set_notify_event(NotifyEvent::Error, on),
        ),
        event_row(
            Some(AppIcon::ListChecks),
            "fixup.notify.job_title",
            "fixup.notify.job_desc",
            prefs.notifies(NotifyEvent::BackgroundJob),
            "notify-job",
            |s, on| s.set_notify_event(NotifyEvent::BackgroundJob, on),
        ),
        event_row(
            Some(AppIcon::Siren),
            "settings.terminal_bell",
            "settings_a.notify.bell_desc",
            prefs.notifies(NotifyEvent::TerminalBell),
            "notify-bell",
            State::set_notify_terminal_bell,
        ),
    ];
    rows.push(anchored(
        state,
        kp,
        "notify-perf-disk",
        settings_switch_row_ex(
            state,
            cols,
            Some(AppIcon::Folder),
            "settings_a.notify.perf_disk",
            "settings_a.notify.perf_disk_desc",
            prefs.perf_disk_notice,
            &format!("{kp}settings.notify.perf_disk"),
            false,
            State::set_perf_disk_notice,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "notify-perf-tabs",
        settings_switch_row_ex(
            state,
            cols,
            Some(AppIcon::Globe),
            "settings_a.notify.perf_tabs",
            "settings_a.notify.perf_tabs_desc",
            prefs.perf_tabs_notice,
            &format!("{kp}settings.notify.perf_tabs"),
            false,
            State::set_perf_tabs_notice,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "notify-perf-history",
        settings_switch_row_ex(
            state,
            cols,
            Some(AppIcon::History),
            "settings_a.notify.perf_history",
            "settings_a.notify.perf_history_desc",
            prefs.perf_history_notice,
            &format!("{kp}settings.notify.perf_history"),
            false,
            State::set_perf_history_notice,
        ),
    ));
    rows
}

/// Where and when banners show.
fn where_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.settings_ui().prefs();
    let event_row = event_row(state, cols, kp);
    let mut rows = Vec::new();
    rows.push(settings_group_marker("ui_polish.notify.group_where"));
    rows.extend([
        // Text only: the other rows of this group have no glyph that fits.
        event_row(
            None,
            "settings_a.notify.hidden_workspaces",
            "settings_a.notify.hidden_workspaces_desc",
            prefs.notify_hidden_workspaces,
            "notify-hidden-workspaces",
            State::set_notify_hidden_workspaces,
        ),
        // Windows has no badge this app can set.
        #[cfg(not(windows))]
        event_row(
            None,
            crate::state::unread_badge_id(crate::state::DesktopOs::current()),
            "settings_a.notify.dock_unread_desc",
            prefs.dock_unread,
            "notify-dock-unread",
            State::set_dock_unread,
        ),
    ]);
    rows.push(event_row(
        None,
        "settings.mute_while_focused",
        "settings_a.notify.focused_desc",
        prefs.suppress_when_focused,
        "notify-focused",
        State::set_suppress_when_focused,
    ));
    rows.push(anchored(
        state,
        kp,
        "notify-dnd",
        settings_switch_row(
            state,
            cols,
            "settings.do_not_disturb",
            "settings.silence_desktop_banners_and_sounds_keep_the_inbox",
            prefs.dnd,
            &format!("{kp}settings.notify.dnd"),
            State::set_dnd,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "notify-quiet",
        settings_switch_row(
            state,
            cols,
            "settings.quiet_hours",
            "settings.scheduled_hours_that_silence_banners_and_sound",
            prefs.quiet_hours,
            &format!("{kp}settings.notify.quiet"),
            State::set_quiet_hours,
        ),
    ));
    if prefs.quiet_hours {
        rows.push(anchored(
            state,
            kp,
            "notify-quiet-start",
            quiet_time_row(state, cols, kp, true),
        ));
        rows.push(anchored(
            state,
            kp,
            "notify-quiet-end",
            quiet_time_row(state, cols, kp, false),
        ));
    }
    rows
}

/// Sounds, their files and volume.
fn sound_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.settings_ui().prefs();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let (turn_keys, agent_keys) = (sound_keys("turn"), sound_keys("agent"));
    let event_row = event_row(state, cols, kp);
    let mut rows = Vec::new();
    rows.push(settings_group_marker("ui_polish.notify.group_sound"));
    // Rows that would do nothing without a sound player are left out.
    let sound_ok = state.notification_status().sound_supported;
    if sound_ok {
        rows.push(event_row(
            Some(AppIcon::Play),
            "settings.notification_sounds",
            "fixup.notify.sounds_desc",
            prefs.notify_sound,
            "notify-sound",
            State::set_notify_sound,
        ));
        rows.push(anchored(
            state,
            kp,
            "notify-turn-sound",
            settings_select_row(
                state,
                small,
                "settings_a.notify.sound_title",
                "fixup.notify.turn_sound_desc",
                &sound_options(&turn_keys, prefs.sound_for_kind("turn")),
                "notify_default_sound",
                kp,
                |s, sound| s.set_turn_notify_sound(sound),
            ),
        ));
        rows.push(anchored(
            state,
            kp,
            "notify-agent-sound",
            settings_select_row(
                state,
                small,
                "fixup.notify.agent_sound_title",
                "fixup.notify.agent_sound_desc",
                &sound_options(&agent_keys, prefs.sound_for_kind("agent")),
                "notify_agent_sound",
                kp,
                |s, sound| s.set_agent_notify_sound(sound),
            ),
        ));
    }
    let custom_path = prefs.notification_custom_file.clone();
    let custom_w = if cols.stacked {
        (cols.content_w - 8.0 - 66.0).max(100.0)
    } else {
        232.0
    };
    if sound_ok {
        rows.push(anchored(
            state,
            kp,
            "notify-custom-file",
            settings_action_row(
                cols,
                "settings_a.notify.custom_file_path_title",
                "settings_a.notify.custom_file_path_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::NotifyCustomFile,
                        "settings_a.notify.custom_file_path_placeholder",
                        custom_w,
                    ),
                    action_button(state, kp, "notify.custom.file", "settings.save", |s| {
                        let path = s
                            .settings_ui()
                            .text(SettingsField::NotifyCustomFile)
                            .to_owned();
                        s.set_notification_custom_file(&path);
                    }),
                ],
            ),
        ));
    }
    if sound_ok && !custom_path.is_empty() {
        rows.push(settings_info_row(
            "settings_a.notify.custom_file_current",
            crate::view::inspector::fit_path::fit_middle(
                &custom_path,
                crate::view::theme::FS_SMALL,
                (cols.content_w - 32.0).max(80.0),
                false,
            ),
        ));
    }
    if sound_ok
        && !custom_path.is_empty()
        && crate::state::sound_volume_supported(crate::state::DesktopOs::current())
    {
        rows.push(anchored(
            state,
            kp,
            "notify-volume",
            settings_select_row(
                state,
                small,
                "settings_a.notify.volume",
                "settings_a.notify.volume_desc",
                &choice_options(
                    match prefs.notification_volume {
                        0..=37 => 25u8,
                        38..=62 => 50,
                        63..=87 => 75,
                        _ => 100,
                    },
                    &[
                        ("25%", "settings.volume.25", 25u8),
                        ("50%", "settings.volume.50", 50u8),
                        ("75%", "settings.volume.75", 75u8),
                        ("100%", "settings.volume.100", 100u8),
                    ],
                ),
                "notify_volume",
                kp,
                State::set_notification_volume,
            ),
        ));
    }
    rows
}

/// The test button, system permission and muted workspaces.
fn system_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let enabled = state.settings().notifications;
    let mut rows = Vec::new();
    rows.push(settings_group_marker("ui_polish.notify.group_system"));
    rows.push(anchored(
        state,
        kp,
        "notify-test",
        row()
            .size(Size::Grow(1.0), Size::Fixed(48.0))
            .align(Align::Center)
            .padding(Edges::xy(SPACE_2XL, SPACE_MD))
            .child(if enabled {
                action_button(
                    state,
                    kp,
                    "notify.test",
                    "settings_a.notify.send_test",
                    |s| {
                        s.send_test_notification();
                    },
                )
            } else {
                crate::view::settings::fields::outline_button(
                    state,
                    &tr("settings_a.notify.send_test"),
                    &format!("{kp}settings.notify.test"),
                    (crate::view::text::text_width_px(
                        &tr("settings_a.notify.send_test"),
                        FS_EMPHASIS,
                        true,
                    ) + 32.0)
                        .ceil(),
                )
            }),
    ));
    // One note about missing banners, under the anchor search opens.
    rows.push(anchored(
        state,
        kp,
        "notify-permission",
        if cfg!(target_os = "macos") {
            settings_action_row(
                cols,
                "settings_a.notify.system_title",
                "settings_a.notify.system_desc",
                vec![action_button(
                    state,
                    kp,
                    "notify.system",
                    "settings_a.notify.open_system",
                    State::open_notification_settings,
                )],
            )
        } else {
            settings_info_row(
                "settings.notification_permission",
                tr("settings_a.general.notification_permission_desc"),
            )
        },
    ));
    rows.push(settings_group_marker(""));
    let muted = state.muted_workspace_paths();
    let summary = if muted.is_empty() {
        tr("settings.no_workspace_is_muted")
    } else {
        tr_args(
            "settings.n_plural_one_workspace_muted_other_workspaces_muted",
            &[("n", Arg::Usize(muted.len()))],
        )
    };
    rows.push(anchored(
        state,
        kp,
        "notify-muted",
        settings_info_row("settings.muted_workspaces", summary),
    ));
    for (index, path) in muted.iter().enumerate() {
        let target = path.clone();
        rows.push(
            row()
                .size(Size::Grow(1.0), Size::Fixed(ROW_DETAIL_H))
                .align(Align::Center)
                .gap(SPACE_SM)
                .padding(Edges::xy(SPACE_2XL, 0.0))
                .child(
                    El::text(
                        crate::view::inspector::fit_path::fit_middle(
                            path,
                            TITLE_FS_PX,
                            (cols.content_w - 130.0).max(40.0),
                            false,
                        ),
                        TITLE_FS_PX,
                        crate::view::theme::fg_body(),
                    )
                    .size(Size::Grow(1.0), Size::Fixed(TITLE_LINE_H_PX)),
                )
                .child(named_button(
                    state,
                    kp,
                    &format!("notify.unmute.{index}"),
                    "settings.unmute",
                    tr_args("settings.unmute_path", &[("path", Arg::Str(path))]),
                    move |s| s.unmute_workspace_path(&target),
                )),
        );
    }
    if muted.is_empty() {
        rows.push(muted_line(
            tr("settings.mute_a_workspace_from_its_repository_settings"),
            cols.content_w - 32.0,
        ));
    }
    rows
}
