//! Settings rows for the platform services: updater preferences, telemetry and the local control
//! endpoint. Texts come from the `platform.*` catalog ids.

use crate::state::{Channel, Mode, SettingsField, TelemetryPane};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, destructive_action, text_field};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
    settings_switch_row, settings_toggle_row, settings_toggle_row_locked,
};
use lumen_i18n::Arg;

fn set_delay(state: &mut State, days: u32) {
    state.set_update_delay_days(days);
}

/// Channel, background mode, adoption delay, signing and rollback rows of the About pane.
pub(super) fn update_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let settings = state.update_settings();
    let mut rows = vec![
        anchored(
            state,
            kp,
            "update-release-channel",
            settings_toggle_row_locked(
                state,
                cols,
                "platform.settings.channel",
                "platform.settings.channel_desc",
                &[
                    (
                        "platform.channel.stable",
                        "update-channel-stable",
                        settings.channel == Channel::Stable,
                        Channel::Stable,
                    ),
                    (
                        "platform.channel.beta",
                        "update-channel-beta",
                        settings.channel == Channel::Beta,
                        Channel::Beta,
                    ),
                ],
                kp,
                State::set_update_channel,
                &[state.update_channel_locked(); 2],
            ),
        ),
        anchored(
            state,
            kp,
            "update-mode",
            settings_toggle_row(
                state,
                cols,
                "platform.settings.mode",
                "platform.settings.mode_desc",
                &[
                    (
                        "platform.mode.off",
                        "update-mode-off",
                        settings.mode == Mode::Off,
                        Mode::Off,
                    ),
                    (
                        "platform.mode.notify",
                        "update-mode-notify",
                        settings.mode == Mode::Notify,
                        Mode::Notify,
                    ),
                    (
                        "platform.mode.download",
                        "update-mode-download",
                        settings.mode == Mode::Download,
                        Mode::Download,
                    ),
                ],
                kp,
                State::set_update_mode,
            ),
        ),
        settings_toggle_row(
            state,
            cols,
            "platform.settings.delay",
            "platform.settings.delay_desc",
            &[
                (
                    "platform.delay.0",
                    "update-delay-0",
                    settings.delay_days == 0,
                    0u32,
                ),
                (
                    "platform.delay.1",
                    "update-delay-1",
                    settings.delay_days == 1,
                    1,
                ),
                (
                    "platform.delay.3",
                    "update-delay-3",
                    settings.delay_days == 3,
                    3,
                ),
                (
                    "platform.delay.7",
                    "update-delay-7",
                    settings.delay_days == 7,
                    7,
                ),
                (
                    "platform.delay.14",
                    "update-delay-14",
                    settings.delay_days == 14,
                    14,
                ),
                (
                    "platform.delay.30",
                    "update-delay-30",
                    settings.delay_days == 30,
                    30,
                ),
            ],
            kp,
            set_delay,
        ),
        settings_info_row("about.feed_url", state.feed_url()),
        settings_info_row(
            "platform.settings.trust",
            tr(if settings.public_key.trim().is_empty() {
                "platform.settings.trust_builtin"
            } else {
                "platform.settings.trust_custom"
            }),
        ),
    ];
    // A build with a release key ignores the setting.
    if lumen_platform::updater::BUILTIN_PUBLIC_KEY
        .trim()
        .is_empty()
    {
        rows.push(settings_switch_row(
            state,
            cols,
            "platform_cli.update.allow_unsigned",
            "platform_cli.update.allow_unsigned_desc",
            settings.allow_unsigned,
            "update-allow-unsigned",
            State::set_update_allow_unsigned,
        ));
    }
    if let Some(version) = state.update_rollback_version() {
        rows.push(settings_action_row(
            cols,
            "platform.settings.rollback",
            &tr_args(
                "platform.settings.rollback_desc",
                &[("version", Arg::Str(&version))],
            ),
            vec![destructive_action(
                state,
                kp,
                "update-rollback",
                "platform.update.rollback_button",
                false,
                |s| s.rollback_update(),
            )],
        ));
    }
    rows
}

fn telemetry_state_text(pane: &TelemetryPane) -> String {
    if pane.enabled {
        tr_args(
            "platform.viewer.state_on",
            &[
                ("logged", Arg::Str(&pane.logged.to_string())),
                ("queued", Arg::Str(&pane.queued.to_string())),
            ],
        )
    } else {
        tr_args(
            "platform.viewer.state_off",
            &[(
                "reason",
                Arg::Str(&pane.off_reason.map(tr).unwrap_or_default()),
            )],
        )
    }
}

/// The Privacy pane's extra telemetry, crash-report and control-endpoint rows.
pub(super) fn privacy_extra_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let pane = state.telemetry_pane();
    let destination = if pane.endpoint.is_empty() {
        tr("platform.viewer.not_sent")
    } else {
        tr_args(
            "platform.viewer.sent_to",
            &[("endpoint", Arg::Str(&pane.endpoint))],
        )
    };
    let crash_destination = if state.crash_endpoint_configured() {
        tr("platform.settings.crash_endpoint_set")
    } else {
        tr("platform.settings.crash_endpoint_none")
    };
    let field_w = if cols.stacked {
        (cols.content_w - 8.0 - 66.0).max(80.0)
    } else {
        // Holds the whole placeholder address with the widest platform font metrics.
        232.0
    };
    let apply = |field: SettingsField, label: &'static str, action: fn(&mut State, &str)| {
        action_button(state, kp, label, "settings.apply", move |s| {
            let value = s.settings_ui().text(field).to_owned();
            action(s, &value);
        })
    };
    let mut rows = vec![
        anchored(
            state,
            kp,
            "telemetry-log",
            settings_action_row(
                cols,
                "platform.settings.log",
                &format!("{}. {}", telemetry_state_text(&pane), destination),
                vec![
                    action_button(
                        state,
                        kp,
                        "telemetry-view",
                        "platform.settings.view_log",
                        |s| s.set_telemetry_viewer(true),
                    ),
                    destructive_action(
                        state,
                        kp,
                        "telemetry-delete",
                        "platform.viewer.delete",
                        false,
                        |s| s.delete_telemetry_data(),
                    ),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "telemetry-endpoint",
            settings_action_row(
                cols,
                "platform.settings.telemetry_endpoint",
                "platform.settings.telemetry_endpoint_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::TelemetryEndpoint,
                        "platform.settings.endpoint_placeholder",
                        field_w,
                    ),
                    apply(
                        SettingsField::TelemetryEndpoint,
                        "telemetry-endpoint-save",
                        State::set_telemetry_endpoint,
                    ),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "crash-endpoint",
            settings_action_row(
                cols,
                "platform.settings.crash_reports",
                &crash_destination,
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::CrashEndpoint,
                        "platform.settings.endpoint_placeholder",
                        field_w,
                    ),
                    apply(
                        SettingsField::CrashEndpoint,
                        "crash-endpoint-save",
                        State::set_crash_endpoint,
                    ),
                ],
            ),
        ),
    ];
    rows.push(settings_group_marker_desc(
        "platform.settings.control",
        "platform.settings.control_desc",
    ));
    match state.ipc_endpoint_label() {
        Some(label) => rows.push(settings_action_row(
            cols,
            "platform.settings.control_endpoint",
            &label,
            vec![action_button(
                state,
                kp,
                "ipc-rotate",
                "platform.settings.rotate",
                |s| s.rotate_ipc_token(),
            )],
        )),
        None => rows.push(settings_info_row(
            "platform.settings.control_endpoint",
            tr("platform.settings.control_off"),
        )),
    }
    rows
}
