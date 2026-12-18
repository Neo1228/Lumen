//! General, Appearance and Notifications panes.

use crate::keepawake::KeepAwakeMode;
use crate::state::{Density, Lang, NotifyEvent, ReduceMotion};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, muted_line, named_button};
use crate::view::settings::i18n::{count, tr};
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
    let system_label = tr("System").into_owned();
    let language_choices = [
        (system_label.as_str(), "settings.lang.system", Lang::System),
        (Lang::En.native_name(), "settings.lang.en", Lang::En),
        (Lang::Ko.native_name(), "settings.lang.ko", Lang::Ko),
    ];
    vec![
        settings_group_marker("Preferences"),
        anchored(
            state,
            kp,
            "language",
            settings_toggle_row(
                state,
                small,
                "Language",
                "Language of the app. System follows your locale.",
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
                "Keep computer awake",
                "Agent mode prevents idle sleep while agents work. Keep the lid open.",
                &choice_options(
                    state.settings().keepawake_mode,
                    &[
                        ("On", "settings.awake.always", KeepAwakeMode::Always),
                        ("Agent", "settings.awake.busy", KeepAwakeMode::Busy),
                        ("Off", "settings.awake.off", KeepAwakeMode::Off),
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
                "Menu bar",
                "Show the File, Edit, View, Go, Window and Help menus in the window.",
                state.menu_bar_visible(),
                &format!("{kp}settings.menu-bar"),
                |s, on| s.set_menu_bar(on),
            ),
        ),
        settings_group_marker("Workspace"),
        anchored(
            state,
            kp,
            "workdir",
            settings_info_row(
                "Working directory",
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
    let value = El::text(format!("{percent}%"), 13.0, fg_text())
        .medium()
        .size(Size::Fixed(48.0), Size::Fixed(24.0))
        .center();
    let controls = vec![
        named_button(state, kp, "zoom.out", "−", "Zoom out".into(), |s| {
            s.step_ui_zoom(-0.1);
        }),
        value,
        named_button(state, kp, "zoom.in", "+", "Zoom in".into(), |s| {
            s.step_ui_zoom(0.1);
        }),
        action_button(state, kp, "zoom.reset", "Reset", |s| s.reset_ui_zoom()),
    ];
    settings_action_row(
        cols,
        "UI zoom",
        "Scale of the whole interface. Cmd+= / Cmd+- / Cmd+0.",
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
        settings_group_marker("Theme"),
        anchored(
            state,
            kp,
            "theme",
            settings_toggle_row(
                state,
                cols,
                "Theme",
                "Dark or light workspace palette.",
                &choice_options(
                    state.settings().theme_dark,
                    &[
                        ("Dark", "settings.theme.dark", true),
                        ("Light", "settings.theme.light", false),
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
                "Colour theme",
                "Built-in palette or a custom JSON theme from the themes folder.",
                vec![
                    named_button(
                        state,
                        kp,
                        "theme.prev",
                        "‹",
                        "Previous colour theme".into(),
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
                        "Next colour theme".into(),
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
                "Density",
                "Row spacing across lists and the Settings page.",
                &choice_options(
                    state.settings_ui().prefs().density,
                    &[
                        (
                            "Comfortable",
                            "settings.density.comfortable",
                            Density::Comfortable,
                        ),
                        ("Compact", "settings.density.compact", Density::Compact),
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
                "Reduce motion",
                "Stop caret blink, pet animation and animated transitions. System follows the OS.",
                &choice_options(
                    state.settings_ui().prefs().reduce_motion,
                    &[
                        ("System", "settings.motion.system", ReduceMotion::System),
                        ("Reduced", "settings.motion.reduced", ReduceMotion::Reduced),
                        ("Full", "settings.motion.full", ReduceMotion::Full),
                    ],
                ),
                kp,
                State::set_reduce_motion,
            ),
        ),
        settings_group_marker("Layout"),
        anchored(
            state,
            kp,
            "sidebar",
            settings_switch_row(
                state,
                cols,
                "Sidebar",
                "Sessions, agents and activity on the left.",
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
                "Inspector",
                "Files, diffs and the open file on the right.",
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
                "Wide inspector",
                "Give the inspector more room next to the chat.",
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
        settings_group_marker("Delivery"),
        anchored(
            state,
            kp,
            "notifications",
            settings_switch_row(
                state,
                cols,
                "Desktop notifications",
                "Desktop notifications when turns or agents finish.",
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
                "Notification sounds",
                "Play a system sound with desktop notifications (macOS).",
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
                "Send a test notification",
                "Adds an inbox entry and shows a banner when desktop notifications are on.",
                vec![action_button(state, kp, "notify.test", "Send", |s| {
                    s.send_test_notification();
                })],
            ),
        ),
        settings_group_marker("Events"),
        anchored(
            state,
            kp,
            "notify-turn",
            settings_switch_row(
                state,
                cols,
                "Turn complete",
                "When a reply finishes.",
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
                "Turn complete sound",
                "Sound played for this event.",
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
                "Agent complete",
                "When a scout, reviewer, worker or tester finishes.",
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
                "Agent complete sound",
                "Sound played for this event.",
                vec![action_button(
                    state,
                    kp,
                    "notify.soundagent",
                    state.settings_ui().prefs().sound_for_kind("agent").label(),
                    |s| s.cycle_notify_sound(NotifyEvent::AgentComplete),
                )],
            ),
        ),
        settings_group_marker("Muted workspaces"),
    ];
    let muted = state.muted_workspace_paths();
    let summary = if muted.is_empty() {
        tr("No workspace is muted.").into_owned()
    } else {
        count(
            muted.len(),
            "workspace muted",
            "workspaces muted",
            "개 워크스페이스 알림 끔",
        )
    };
    rows.push(anchored(
        state,
        kp,
        "notify-muted",
        settings_info_row("Muted workspaces", summary),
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
                    "Unmute",
                    format!("Unmute {path}"),
                    move |s| s.unmute_workspace_path(&target),
                )),
        );
    }
    if muted.is_empty() {
        rows.push(muted_line(
            tr("Mute a workspace from its Repository settings.").into_owned(),
            cols.content_w - 32.0,
        ));
    }
    rows
}
