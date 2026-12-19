//! Git pane controls that change what Lumen does: background fetch, new worktrees and the
//! generated commit message.

use crate::state::{FETCH_MINUTES_CHOICES, SettingsField};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_select_row,
    settings_switch_row, settings_toggle_row,
};

fn minutes_label(minutes: u32) -> String {
    if minutes == 0 {
        "Off".to_owned()
    } else if minutes >= 60 {
        format!("{} h", minutes / 60)
    } else {
        format!("{minutes} {}", tr("min"))
    }
}

pub(super) fn git_workflow_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let field_w = if cols.stacked {
        (cols.content_w - 8.0 - 64.0).max(80.0)
    } else {
        214.0 + 40.0
    };
    let prefs = state.settings_ui().workflow();
    let minutes = prefs.fetch_minutes;
    let labels: Vec<String> = FETCH_MINUTES_CHOICES
        .iter()
        .map(|value| minutes_label(*value))
        .collect();
    let keys: Vec<String> = FETCH_MINUTES_CHOICES
        .iter()
        .map(|value| format!("settings.git.fetch.{value}"))
        .collect();
    let fetch_options: Vec<(&str, &str, bool, u32)> = FETCH_MINUTES_CHOICES
        .iter()
        .enumerate()
        .map(|(index, value)| {
            (
                labels[index].as_str(),
                keys[index].as_str(),
                minutes == *value,
                *value,
            )
        })
        .collect();
    let in_data = prefs.worktrees_in_data_dir();
    let location_options: Vec<(&str, &str, bool, bool)> = vec![
        (
            "Next to the repository",
            "settings.git.location.sibling",
            !in_data,
            false,
        ),
        (
            "Lumen data folder",
            "settings.git.location.data",
            in_data,
            true,
        ),
    ];
    vec![
        settings_group_marker("Remote"),
        anchored(
            state,
            kp,
            "git-fetch",
            settings_select_row(
                state,
                small,
                "Background fetch",
                "Fetch all remotes at this interval while a repository is open. Off never fetches by itself.",
                &fetch_options,
                "git_fetch",
                kp,
                State::settings_set_fetch_minutes,
            ),
        ),
        settings_group_marker("New worktrees"),
        anchored(
            state,
            kp,
            "git-default-base",
            settings_action_row(
                cols,
                "Default base branch",
                "New worktree branches start from this branch unless the repository sets its own. Empty starts from the current commit.",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::GitDefaultBase,
                        "origin/main",
                        field_w,
                    ),
                    action_button(state, kp, "git.base.save", "Save", |s| {
                        s.settings_save_default_base();
                    }),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "git-branch-prefix",
            settings_action_row(
                cols,
                "Branch prefix",
                "Put before the name when /worktree new is given no branch.",
                vec![
                    text_field(state, kp, SettingsField::GitBranchPrefix, "wt/", field_w),
                    action_button(state, kp, "git.prefix.save", "Save", |s| {
                        s.settings_save_branch_prefix();
                    }),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "git-worktree-location",
            settings_toggle_row(
                state,
                small,
                "Worktree location",
                "Where /worktree new creates the folder.",
                &location_options,
                kp,
                State::settings_set_worktree_location,
            ),
        ),
        settings_group_marker("Commit message"),
        anchored(
            state,
            kp,
            "git-commit-style",
            settings_switch_row(
                state,
                cols,
                "Conventional commits",
                "Ask the agent for a feat/fix/docs style subject line.",
                prefs.commit_conventional(),
                &format!("{kp}settings.git.conventional"),
                State::settings_set_commit_conventional,
            ),
        ),
        anchored(
            state,
            kp,
            "git-commit-hint",
            settings_action_row(
                cols,
                "Commit message instructions",
                "Extra rules added to the prompt, such as the language or a ticket prefix.",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::GitCommitHint,
                        "Mention the ticket id",
                        field_w,
                    ),
                    action_button(state, kp, "git.hint.save", "Save", |s| {
                        s.settings_save_commit_hint();
                    }),
                ],
            ),
        ),
    ]
}
