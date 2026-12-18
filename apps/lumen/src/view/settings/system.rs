//! Privacy and Advanced panes.

use crate::state::Confirm;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, danger_button, muted_line, status_word};
use crate::view::settings::i18n::{lang, tr};
use crate::view::settings::metrics::{DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_info_row,
};
use crate::view::text::{fit_text, format_bytes};
use crate::view::theme::{FS_LABEL, dim, fg_body, green, yellow};

pub(super) fn privacy_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let privacy = state.settings_ui().privacy();
    let dir = state.data_dir().to_string_lossy().into_owned();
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
        &format!("{dir} · {size}"),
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
                vec![danger_button(state, kp, id, "Clear", is_armed, run)],
            ),
        )
    };
    vec![
        settings_group_marker("Telemetry"),
        anchored(
            state,
            kp,
            "telemetry",
            settings_info_row(
                "Telemetry",
                tr("Lumen sends no telemetry, analytics or crash reports.").into_owned(),
            ),
        ),
        settings_info_row(
            "Network use",
            tr("Only the model provider you choose and the tools you run are contacted.")
                .into_owned(),
        ),
        settings_group_marker("Data"),
        anchored(
            state,
            kp,
            "data-dir",
            settings_action_row(
                cols,
                "Data directory",
                &shown,
                vec![action_button(state, kp, "privacy.copy", "Copy", move |s| {
                    let dir = s.data_dir().to_string_lossy().into_owned();
                    s.copy_text(&dir, "data directory");
                })],
            ),
        ),
        settings_group_marker("Clear data"),
        clear_row(
            "privacy.history",
            "clear-history",
            "Clear session history",
            "Deletes every session and leaves one empty one.",
            Confirm::ClearHistory,
            State::clear_session_history,
        ),
        clear_row(
            "privacy.inbox",
            "clear-inbox",
            "Clear notifications",
            "Empties the notification inbox.",
            Confirm::ClearInbox,
            State::clear_notification_inbox,
        ),
        clear_row(
            "privacy.recents",
            "clear-recents",
            "Clear recent files",
            "Forgets recent files and workspaces.",
            Confirm::ClearRecents,
            State::clear_recent_history,
        ),
        clear_row(
            "privacy.trust",
            "forget-trust",
            "Forget workspace trust",
            "Hooks and MCP servers must be trusted again in every workspace.",
            Confirm::ForgetTrust,
            State::forget_workspace_trust,
        ),
    ]
}

pub(super) fn advanced_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let doctor = state.settings_ui().doctor();
    let diagnostics = if state.diagnostics_has_run() {
        match lang() {
            crate::state::Language::En => format!(
                "{} finding{} · cargo check",
                state.inspector().diagnostics.len(),
                if state.inspector().diagnostics.len() == 1 {
                    ""
                } else {
                    "s"
                }
            ),
            crate::state::Language::Ko => {
                format!(
                    "{}개 항목 · cargo check",
                    state.inspector().diagnostics.len()
                )
            }
        }
    } else {
        format!("{} · cargo check", tr("Not run"))
    };
    let found = doctor
        .results()
        .iter()
        .filter(|probe| probe.found())
        .count();
    let summary = if doctor.running() {
        tr("Checking…").into_owned()
    } else if doctor.ran() {
        format!("{found} / {}", doctor.results().len())
    } else {
        tr("Not run").into_owned()
    };
    let mut rows = vec![
        settings_group_marker("Diagnostics"),
        anchored(
            state,
            kp,
            "diagnostics",
            settings_action_row(
                cols,
                "Diagnostics",
                &diagnostics,
                vec![action_button(state, kp, "diag", "Run", |s| {
                    s.run_diagnostics(true)
                })],
            ),
        ),
        settings_group_marker("Environment doctor"),
        anchored(
            state,
            kp,
            "doctor",
            settings_action_row(
                cols,
                "Environment doctor",
                &summary,
                vec![action_button(state, kp, "doctor.run", "Check", |s| {
                    s.run_doctor()
                })],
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
                    status_word("Found", green(), 72.0)
                } else {
                    status_word("Not found", yellow(), 72.0)
                }),
        );
    }
    if doctor.results().is_empty() && !doctor.running() {
        rows.push(muted_line(
            tr("Tools Lumen relies on, found the way a new terminal finds them.").into_owned(),
            cols.content_w - 32.0,
        ));
    }
    rows
}
