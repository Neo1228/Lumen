//! The data folder and the rows that clear it.

use super::*;
use crate::view::theme::FS_SMALL;

/// The data folder, its size and a copy button.
pub(super) fn data_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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
        FS_SMALL,
        (cols.content_w - 110.0).max(100.0),
        false,
    );
    let mut rows = Vec::new();
    rows.push(settings_group_marker_desc(
        "settings.data",
        "settings.where_lumen_keeps_your_settings_sessions_and_files",
    ));
    rows.push(anchored(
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
    ));
    rows
}

/// The destructive rows, each asking to be confirmed.
pub(super) fn clear_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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
                vec![destructive_action(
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
    let mut rows = vec![settings_group_marker_desc(
        "settings.clear_data",
        "settings.delete_history_and_trust_data_from_this_computer",
    )];
    rows.push(clear_row(
        "privacy.history",
        "clear-history",
        "settings.clear_session_history",
        "settings.deletes_every_session_and_leaves_one_empty_one",
        Confirm::ClearHistory,
        State::clear_session_history,
    ));
    rows.push(clear_row(
        "privacy.inbox",
        "clear-inbox",
        "settings.clear_notifications",
        "settings.empties_the_notification_inbox",
        Confirm::ClearInbox,
        State::clear_notification_inbox,
    ));
    rows.push(clear_row(
        "privacy.recents",
        "clear-recents",
        "settings.clear_recent_files",
        "settings.forgets_recent_files_and_workspaces",
        Confirm::ClearRecents,
        State::clear_recent_history,
    ));
    rows.push(clear_row(
        "privacy.trust",
        "forget-trust",
        "settings.forget_workspace_trust",
        "settings.hooks_and_mcp_servers_must_be_trusted_again_in_every_workspace",
        Confirm::ForgetTrust,
        State::forget_workspace_trust,
    ));
    rows
}
