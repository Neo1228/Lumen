//! About pane: version, build facts, update channel and the off-thread update check.

use crate::state::UpdateStatus;
use crate::state::i18n::Arg;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::settings::fields::action_button;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
};

fn status_text(status: &UpdateStatus, has_url: bool) -> String {
    match status {
        UpdateStatus::Idle => {
            if has_url {
                tr("settings.check_the_configured_release_feed_for_a_newer_version")
            } else {
                tr("settings.no_update_channel_configured")
            }
        }
        UpdateStatus::NoChannel => tr("settings.no_update_channel_configured"),
        UpdateStatus::Checking => tr("settings.checking_for_updates"),
        UpdateStatus::UpToDate { latest, .. } => tr_args(
            "settings.lumen_is_up_to_date_newest_release_latest",
            &[("latest", Arg::Str(latest))],
        ),
        UpdateStatus::Available { latest, url, .. } => {
            if url.is_empty() {
                tr_args(
                    "settings.update_available_lumen_latest",
                    &[("latest", Arg::Str(latest))],
                )
            } else {
                tr_args(
                    "settings.update_available_lumen_latest_url",
                    &[("latest", Arg::Str(latest)), ("url", Arg::Str(url))],
                )
            }
        }
        UpdateStatus::Failed(message) => message.clone(),
    }
}

pub(in crate::view) fn about_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let url = state.feed_url();
    let has_url = true;
    let channel = if has_url {
        url.clone()
    } else {
        tr("settings.no_update_channel_configured")
    };
    let status = status_text(state.update_status(), has_url);
    let hint = tr("settings.set_lumen_releases_url_or_updates_json_in_the_data_directory");
    let checking = matches!(state.update_status(), UpdateStatus::Checking);
    let mut rows = vec![
        settings_group_marker_desc(
            "settings.lumen",
            "settings.app_version_build_platform_and_release_channel",
        ),
        anchored(
            state,
            kp,
            "version",
            settings_info_row("settings.version", env!("CARGO_PKG_VERSION").to_owned()),
        ),
        settings_info_row(
            "settings.platform",
            tr_args(
                "settings.build_build",
                &[
                    ("os", Arg::Str(std::env::consts::OS)),
                    ("arch", Arg::Str(std::env::consts::ARCH)),
                    ("build", Arg::Str(build)),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "copy-version",
            settings_action_row(
                cols,
                "settings.copy_version_info",
                "settings.version_platform_and_release_feed",
                vec![action_button(
                    state,
                    kp,
                    "about.copy",
                    "settings.copy",
                    |s| {
                        let text = format!(
                            "Lumen {} ({}, {})", // i18n-ignore
                            env!("CARGO_PKG_VERSION"),
                            std::env::consts::OS,
                            if cfg!(debug_assertions) {
                                "debug"
                            } else {
                                "release"
                            }
                        );
                        s.copy_text(&text, "version");
                    },
                )],
            ),
        ),
        settings_group_marker_desc(
            "settings.updates",
            "settings.check_for_app_updates_and_install_a_newer_version",
        ),
        anchored(
            state,
            kp,
            "update-channel",
            settings_info_row("settings.update_channel", channel),
        ),
        anchored(
            state,
            kp,
            "update-check",
            settings_action_row(
                cols,
                "settings.check_for_updates",
                &status,
                vec![action_button(
                    state,
                    kp,
                    "update-check",
                    "settings.check_now",
                    |s| {
                        s.check_for_updates();
                    },
                )],
            ),
        ),
        settings_info_row(
            "settings.release_feed",
            if checking {
                format!("{}…", tr("settings.checking_2"))
            } else {
                hint.to_owned()
            },
        ),
    ];
    rows.extend(crate::view::settings::platform_rows::update_rows(
        state, cols, kp,
    ));
    rows
}
