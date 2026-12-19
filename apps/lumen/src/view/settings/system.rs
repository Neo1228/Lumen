//! Privacy and Advanced panes.

use crate::state::Confirm;
use crate::state::i18n::Arg;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, danger_button, muted_line, status_word};
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_info_row,
};
use crate::view::text::{fit_text, format_bytes};
use crate::view::theme::{FS_LABEL, dim, fg_body, green, yellow};

pub(super) fn privacy_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let privacy = state.settings_ui().privacy();
    let dir = state.data_dir().to_string_lossy().to_string();
    let size = match privacy.bytes() {
        Some(bytes) => {
            let text = format_bytes(bytes);
            if privacy.truncated() {
                format!("{text}+")
            } else {
                text
            }
        }
        None => "…".to_owned(),
    };
    let shown = fit_text(
        &tr_args(
            "settings.dir_size",
            &[("dir", Arg::Str(&dir)), ("size", Arg::Str(&size))],
        ),
        FS_LABEL,
        (cols.content_w - 110.0).max(100.0),
        false,
    );
    let armed = |action: Confirm| state.settings_ui().confirm_armed(&action);
    let clear_row = |id: &'static str,
                     anchor: &'static str,
                     title: &str,
                     desc: &str,
                     action: Confirm,
                     run: fn(&mut State)| {
        let is_armed = armed(action);
        anchored(
            state,
            kp,
            anchor,
            settings_action_row(
                cols,
                title,
                desc,
                vec![danger_button(
                    state,
                    kp,
                    id,
                    "settings.clear",
                    is_armed,
                    run,
                )],
            ),
        )
    };
    vec![
        settings_group_marker("settings.telemetry"),
        anchored(
            state,
            kp,
            "telemetry",
            settings_info_row(
                "settings.telemetry",
                tr("settings.lumen_sends_no_telemetry_analytics_or_crash_reports").to_string(),
            ),
        ),
        settings_info_row(
            "settings.network_use",
            tr("settings.only_the_model_provider_you_choose_and_the_tools_you_run_are_con")
                .to_string(),
        ),
        settings_group_marker("settings.data"),
        anchored(
            state,
            kp,
            "data-dir",
            settings_action_row(
                cols,
                "settings.data_directory",
                &shown,
                vec![action_button(
                    state,
                    kp,
                    "privacy.copy",
                    "settings.copy",
                    move |s| {
                        let dir = s.data_dir().to_string_lossy().to_string();
                        s.copy_text(&dir, "data directory");
                    },
                )],
            ),
        ),
        settings_group_marker("settings.clear_data"),
        clear_row(
            "privacy.history",
            "clear-history",
            "settings.clear_session_history",
            "settings.deletes_every_session_and_leaves_one_empty_one",
            Confirm::ClearHistory,
            State::clear_session_history,
        ),
        clear_row(
            "privacy.inbox",
            "clear-inbox",
            "settings.clear_notifications",
            "settings.empties_the_notification_inbox",
            Confirm::ClearInbox,
            State::clear_notification_inbox,
        ),
        clear_row(
            "privacy.recents",
            "clear-recents",
            "settings.clear_recent_files",
            "settings.forgets_recent_files_and_workspaces",
            Confirm::ClearRecents,
            State::clear_recent_history,
        ),
        clear_row(
            "privacy.trust",
            "forget-trust",
            "settings.forget_workspace_trust",
            "settings.hooks_and_mcp_servers_must_be_trusted_again_in_every_workspace",
            Confirm::ForgetTrust,
            State::forget_workspace_trust,
        ),
    ]
}

pub(super) fn advanced_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let doctor = state.settings_ui().doctor();
    let diagnostics = if state.diagnostics_has_run() {
        tr_args(
            "settings.n_plural_one_finding_other_findings_cargo_check",
            &[("n", Arg::Usize(state.inspector().diagnostics.len()))],
        )
    } else {
        tr_args(
            "settings.status_cargo_check",
            &[("status", Arg::Str(&tr("settings.not_run")))],
        )
    };
    let found = doctor
        .results()
        .iter()
        .filter(|probe| probe.found())
        .count();
    let summary = if doctor.running() {
        tr("settings.checking").to_string()
    } else if doctor.ran() {
        tr_args(
            "settings.found_total",
            &[
                ("found", Arg::Usize(found)),
                ("total", Arg::Usize(doctor.results().len())),
            ],
        )
    } else {
        tr("settings.not_run").to_string()
    };
    let mut rows = vec![
        settings_group_marker("settings.diagnostics"),
        anchored(
            state,
            kp,
            "diagnostics",
            settings_action_row(
                cols,
                "settings.diagnostics",
                &diagnostics,
                vec![action_button(state, kp, "diag", "settings.run", |s| {
                    s.run_diagnostics(true)
                })],
            ),
        ),
        settings_group_marker("settings.environment_doctor"),
        anchored(
            state,
            kp,
            "doctor",
            settings_action_row(
                cols,
                "settings.environment_doctor",
                &summary,
                vec![action_button(
                    state,
                    kp,
                    "doctor.run",
                    "settings.check",
                    |s| s.run_doctor(),
                )],
            ),
        ),
    ];
    for probe in doctor.results() {
        let detail = match (&probe.path, probe.version.is_empty()) {
            (Some(_), false) => probe.version.clone(),
            (Some(path), true) => path.clone(),
            (None, _) => probe.purpose.to_owned(),
        };
        rows.push(
            row()
                .size(Size::Grow(1.0), Size::Fixed(44.0))
                .align(Align::Center)
                .gap(8.0)
                .padding(Edges::xy(20.0, 0.0))
                .child(
                    El::text(probe.name, TITLE_FS_PX, fg_body())
                        .size(Size::Fixed(110.0), Size::Fixed(TITLE_LINE_H_PX)),
                )
                .child(
                    El::text(
                        fit_text(
                            &detail,
                            FS_LABEL,
                            (cols.content_w - 110.0 - 90.0 - 56.0).max(40.0),
                            false,
                        ),
                        FS_LABEL,
                        dim(),
                    )
                    .size(Size::Grow(1.0), Size::Fixed(DESC_LINE_H_PX)),
                )
                .child(if probe.found() {
                    status_word("settings.found", green(), 72.0)
                } else {
                    status_word("settings.not_found", yellow(), 72.0)
                }),
        );
    }
    if doctor.results().is_empty() && !doctor.running() {
        rows.push(muted_line(
            tr("settings.tools_lumen_relies_on_found_the_way_a_new_terminal_finds_them")
                .to_string(),
            cols.content_w - 32.0,
        ));
    }
    rows
}
