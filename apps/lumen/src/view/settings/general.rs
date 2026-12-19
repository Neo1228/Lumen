//! General, Appearance and Notifications panes.

use crate::keepawake::KeepAwakeMode;
use crate::state::i18n::Arg;
use crate::state::{Density, Lang, NotifyEvent, ReduceMotion};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, muted_line, named_button};
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_info_row,
    settings_switch_row, settings_toggle_row,
};
use crate::view::text::fit_text;
use crate::view::theme::{FS_LABEL, fg_text};

/// Segment options for a toggle row: `current` marks the selected entry.
pub(super) fn choice_options<'a, T: Copy + PartialEq>(
    current: T,
    choices: &[(&'a str, &'a str, T)],
) -> Vec<(&'a str, &'a str, bool, T)> {
    choices
        .iter()
        .map(|&(label, key, value)| (label, key, current == value, value))
        .collect()
}

pub(super) fn general_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let system_label = tr("settings.system").to_string();
    let language_choices = [
        (system_label.as_str(), "settings.lang.system", Lang::System),
        (Lang::En.native_name(), "settings.lang.en", Lang::En),
        (Lang::Ko.native_name(), "settings.lang.ko", Lang::Ko),
    ];
    vec![
        settings_group_marker("settings.preferences"),
        anchored(
            state,
            kp,
            "language",
            settings_toggle_row(
                state,
                small,
                "settings.language",
                "settings.language_of_the_app_system_follows_your_locale",
                &choice_options(state.settings_ui().prefs().lang, &language_choices),
                kp,
                State::set_language,
            ),
        ),
        anchored(
            state,
            kp,
            "keepawake",
            settings_toggle_row(
                state,
                small,
                "settings.keep_computer_awake",
                "settings.agent_mode_prevents_idle_sleep_while_agents_work_keep_the_lid_op",
                &choice_options(
                    state.settings().keepawake_mode,
                    &[
                        (
                            "settings.on",
                            "settings.awake.always",
                            KeepAwakeMode::Always,
                        ),
                        ("settings.agent", "settings.awake.busy", KeepAwakeMode::Busy),
                        ("settings.off", "settings.awake.off", KeepAwakeMode::Off),
                    ],
                ),
                kp,
                State::set_keepawake_mode,
            ),
        ),
        anchored(
            state,
            kp,
            "menu-bar",
            settings_switch_row(
                state,
                cols,
                "settings.menu_bar",
                "settings.show_the_file_edit_view_go_window_and_help_menus_in_the_window",
                state.menu_bar_visible(),
                &format!("{kp}settings.menu-bar"),
                |s, on| s.set_menu_bar(on),
            ),
        ),
        settings_group_marker("settings.workspace"),
        anchored(
            state,
            kp,
            "workdir",
            settings_info_row(
                "settings.working_directory",
                fit_text(
                    &state.cwd().to_string_lossy(),
                    FS_LABEL,
                    (cols.content_w - 32.0).max(120.0),
                    true,
                ),
            ),
        ),
    ]
}

/// UI zoom as a stepper: minus, percentage, plus and reset.
fn zoom_row(state: &State, cols: SettingsCols, kp: &str) -> El {
    let percent = (state.ui_zoom() * 100.0).round() as i32;
    let value = El::text(
        tr_args(
            "settings.percent",
            &[("percent", Arg::Usize(percent as usize))],
        ),
        13.0,
        fg_text(),
    )
    .medium()
    .size(Size::Fixed(48.0), Size::Fixed(24.0))
    .center();
    let controls = vec![
        named_button(
            state,
            kp,
            "zoom.out",
            "−",
            "settings.zoom_out".into(),
            |s| {
                s.step_ui_zoom(-0.1);
            },
        ),
        value,
        named_button(state, kp, "zoom.in", "+", "settings.zoom_in".into(), |s| {
            s.step_ui_zoom(0.1);
        }),
        action_button(state, kp, "zoom.reset", "settings.reset", |s| {
            s.reset_ui_zoom()
        }),
    ];
    settings_action_row(
        cols,
        "settings.ui_zoom",
        "settings.scale_of_the_whole_interface_cmd_cmd_cmd_0",
        controls,
    )
}

pub(super) fn appearance_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let panels = state.panels();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    vec![
        settings_group_marker("settings.theme"),
        anchored(
            state,
            kp,
            "theme",
            settings_toggle_row(
                state,
                cols,
                "settings.theme",
                "settings.dark_or_light_workspace_palette",
                &choice_options(
                    state.settings().theme_dark,
                    &[
                        ("settings.dark", "settings.theme.dark", true),
                        ("settings.light", "settings.theme.light", false),
                    ],
                ),
                kp,
                State::set_theme,
            ),
        ),
        anchored(
            state,
            kp,
            "colour-theme",
            settings_action_row(
                cols,
                "settings.colour_theme",
                "settings.built_in_palette_or_a_custom_json_theme_from_the_themes_folder",
                vec![
                    named_button(
                        state,
                        kp,
                        "theme.prev",
                        "‹",
                        "settings.previous_colour_theme".into(),
                        |s| {
                            s.step_colour_theme(-1);
                        },
                    ),
                    El::text(
                        fit_text(&state.active_theme_label(), FS_LABEL, 140.0, false),
                        FS_LABEL,
                        fg_text(),
                    )
                    .size(Size::Fixed(140.0), Size::Fixed(24.0))
                    .center(),
                    named_button(
                        state,
                        kp,
                        "theme.next",
                        "›",
                        "settings.next_colour_theme".into(),
                        |s| {
                            s.step_colour_theme(1);
                        },
                    ),
                ],
            ),
        ),
        anchored(state, kp, "ui-zoom", zoom_row(state, cols, kp)),
        anchored(
            state,
            kp,
            "density",
            settings_toggle_row(
                state,
                cols,
                "settings.density",
                "settings.row_spacing_across_lists_and_the_settings_page",
                &choice_options(
                    state.settings_ui().prefs().density,
                    &[
                        (
                            "settings.comfortable",
                            "settings.density.comfortable",
                            Density::Comfortable,
                        ),
                        (
                            "settings.compact",
                            "settings.density.compact",
                            Density::Compact,
                        ),
                    ],
                ),
                kp,
                State::set_density,
            ),
        ),
        anchored(
            state,
            kp,
            "reduce-motion",
            settings_toggle_row(
                state,
                small,
                "settings.reduce_motion",
                "settings.stop_caret_blink_pet_animation_and_animated_transitions_system_f",
                &choice_options(
                    state.settings_ui().prefs().reduce_motion,
                    &[
                        (
                            "settings.system",
                            "settings.motion.system",
                            ReduceMotion::System,
                        ),
                        (
                            "settings.reduced",
                            "settings.motion.reduced",
                            ReduceMotion::Reduced,
                        ),
                        ("settings.full", "settings.motion.full", ReduceMotion::Full),
                    ],
                ),
                kp,
                State::set_reduce_motion,
            ),
        ),
        settings_group_marker("settings.layout"),
        anchored(
            state,
            kp,
            "sidebar",
            settings_switch_row(
                state,
                cols,
                "settings.sidebar",
                "settings.sessions_agents_and_activity_on_the_left",
                panels.sidebar_open,
                &format!("{kp}settings.layout.sidebar"),
                |s, on| {
                    if on != s.panels().sidebar_open {
                        s.toggle_sidebar();
                    }
                },
            ),
        ),
        anchored(
            state,
            kp,
            "inspector",
            settings_switch_row(
                state,
                cols,
                "settings.inspector",
                "settings.files_diffs_and_the_open_file_on_the_right",
                panels.inspector_open,
                &format!("{kp}settings.layout.inspector"),
                |s, on| {
                    if on != s.panels().inspector_open {
                        s.toggle_inspector();
                    }
                },
            ),
        ),
        anchored(
            state,
            kp,
            "inspector-wide",
            settings_switch_row(
                state,
                cols,
                "settings.wide_inspector",
                "settings.give_the_inspector_more_room_next_to_the_chat",
                panels.inspector_wide,
                &format!("{kp}settings.layout.wide"),
                |s, on| {
                    if on != s.panels().inspector_wide {
                        s.toggle_inspector_wide();
                    }
                },
            ),
        ),
    ]
}

pub(super) fn notifications_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let ui = state.settings_ui();
    let prefs = ui.prefs();
    let mut rows = vec![
        settings_group_marker("settings.delivery"),
        anchored(
            state,
            kp,
            "notifications",
            settings_switch_row(
                state,
                cols,
                "settings.desktop_notifications",
                "settings.desktop_notifications_when_turns_or_agents_finish",
                state.settings().notifications,
                &format!("{kp}settings.notify"),
                State::set_notifications,
            ),
        ),
        anchored(
            state,
            kp,
            "notify-sound",
            settings_switch_row(
                state,
                cols,
                "settings.notification_sounds",
                "settings.play_a_system_sound_with_desktop_notifications_macos",
                prefs.notify_sound,
                &format!("{kp}settings.notify.sound"),
                State::set_notify_sound,
            ),
        ),
        anchored(
            state,
            kp,
            "notify-test",
            settings_action_row(
                cols,
                "settings.send_a_test_notification",
                "settings.adds_an_inbox_entry_and_shows_a_banner_when_desktop_notification",
                vec![action_button(
                    state,
                    kp,
                    "notify.test",
                    "settings.send",
                    |s| {
                        s.send_test_notification();
                    },
                )],
            ),
        ),
        settings_group_marker("settings.events"),
        anchored(
            state,
            kp,
            "notify-turn",
            settings_switch_row(
                state,
                cols,
                "settings.turn_complete",
                "settings.when_a_reply_finishes",
                prefs.notifies(NotifyEvent::TurnComplete),
                &format!("{kp}settings.notify.turn"),
                State::set_notify_turn,
            ),
        ),
        anchored(
            state,
            kp,
            "notify-turn-sound",
            settings_action_row(
                cols,
                "settings.turn_complete_sound",
                "settings.sound_played_for_this_event",
                vec![action_button(
                    state,
                    kp,
                    "notify.soundturn",
                    state.settings_ui().prefs().sound_for_kind("turn").label(),
                    |s| s.cycle_notify_sound(NotifyEvent::TurnComplete),
                )],
            ),
        ),
        anchored(
            state,
            kp,
            "notify-agent",
            settings_switch_row(
                state,
                cols,
                "settings.agent_complete",
                "settings.when_a_scout_reviewer_worker_or_tester_finishes",
                prefs.notifies(NotifyEvent::AgentComplete),
                &format!("{kp}settings.notify.agent"),
                State::set_notify_agent,
            ),
        ),
        anchored(
            state,
            kp,
            "notify-agent-sound",
            settings_action_row(
                cols,
                "settings.agent_complete_sound",
                "settings.sound_played_for_this_event",
                vec![action_button(
                    state,
                    kp,
                    "notify.soundagent",
                    state.settings_ui().prefs().sound_for_kind("agent").label(),
                    |s| s.cycle_notify_sound(NotifyEvent::AgentComplete),
                )],
            ),
        ),
        settings_group_marker("settings.muted_workspaces"),
    ];
    let muted = state.muted_workspace_paths();
    let summary = if muted.is_empty() {
        tr("settings.no_workspace_is_muted").to_string()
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
                .size(Size::Grow(1.0), Size::Fixed(44.0))
                .align(Align::Center)
                .gap(6.0)
                .padding(Edges::xy(20.0, 0.0))
                .child(
                    El::text(
                        fit_text(path, TITLE_FS_PX, (cols.content_w - 130.0).max(40.0), false),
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
            tr("settings.mute_a_workspace_from_its_repository_settings").to_string(),
            cols.content_w - 32.0,
        ));
    }
    rows
}
