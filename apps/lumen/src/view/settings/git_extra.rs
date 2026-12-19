//! Git pane controls that change what Lumen does: background fetch, new worktrees and the
//! generated commit message.

use crate::state::{FETCH_MINUTES_CHOICES, SettingsField};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_select_row,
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
    let prefix_mode = prefs.branch_prefix_mode.as_str();
    let prefix_mode_options: Vec<(&'static str, &'static str, bool, &'static str)> = vec![
        (
            "Git username",
            "settings.git.prefix-mode.username",
            prefix_mode == "git-username",
            "git-username",
        ),
        (
            "Custom",
            "settings.git.prefix-mode.custom",
            prefix_mode == "custom",
            "custom",
        ),
        (
            "None",
            "settings.git.prefix-mode.none",
            prefix_mode == "none",
            "none",
        ),
    ];
    let template = state.pane_prefs().branch_template.clone();
    let template_labels: Vec<String> = lumen_state::BRANCH_TEMPLATES
        .iter()
        .map(|value| {
            if value.is_empty() {
                format!("{}{{name}}", prefs.branch_prefix)
            } else {
                (*value).to_owned()
            }
        })
        .collect();
    let template_keys: Vec<String> = (0..lumen_state::BRANCH_TEMPLATES.len())
        .map(|i| format!("settings.git.template.{i}"))
        .collect();
    let template_options: Vec<(&str, &str, bool, usize)> = lumen_state::BRANCH_TEMPLATES
        .iter()
        .enumerate()
        .map(|(i, value)| {
            (
                template_labels[i].as_str(),
                template_keys[i].as_str(),
                template == *value,
                i,
            )
        })
        .collect();
    let mut rows = vec![
        settings_group_marker_desc("Remote", "How often to fetch remotes in the background."),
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
        settings_group_marker_desc(
            "New worktrees",
            "Base branch, branch naming and where new worktree folders go.",
        ),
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
            "git-branch-prefix-mode",
            settings_toggle_row(
                state,
                small,
                "Branch prefix",
                "Use your Git username, a custom prefix or no prefix for /worktree new.",
                &prefix_mode_options,
                kp,
                State::settings_set_branch_prefix_mode_choice,
            ),
        ),
    ];
    if prefix_mode == "custom" {
        rows.push(anchored(
            state,
            kp,
            "git-branch-prefix",
            settings_action_row(
                cols,
                "Custom branch prefix",
                "Put before the name when /worktree new is given no branch.",
                vec![
                    text_field(state, kp, SettingsField::GitBranchPrefix, "wt/", field_w),
                    action_button(state, kp, "git.prefix.save", "Save", |s| {
                        s.settings_save_branch_prefix();
                    }),
                ],
            ),
        ));
    }
    rows.extend([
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
        anchored(
            state,
            kp,
            "git-branch-template",
            settings_select_row(
                state,
                small,
                "Branch name pattern",
                "How /worktree new names a branch when none is given. {user} is your git name, {date} is YYYYMMDD.",
                &template_options,
                "git_branch_template",
                kp,
                State::set_branch_template_choice,
            ),
        ),
        anchored(
            state,
            kp,
            "git-delete-branch",
            settings_switch_row(
                state,
                cols,
                "Delete branch on workspace removal",
                "Delete the merged worktree branch with git branch -d when its workspace is removed.",
                prefs.delete_branch_on_remove,
                &format!("{kp}settings.git.delete_branch"),
                State::settings_set_delete_branch_on_remove,
            ),
        ),
        settings_group_marker_desc(
            "Pull requests",
            "Defaults for pull requests opened from Lumen.",
        ),
        anchored(
            state,
            kp,
            "git-pr-draft",
            settings_switch_row(
                state,
                cols,
                "Draft by default",
                "Create pull requests as drafts in the PR composer and with /git pr.",
                state.pane_prefs().pr_draft,
                &format!("{kp}settings.git.pr_draft"),
                State::set_pr_draft,
            ),
        ),
        anchored(
            state,
            kp,
            "git-pr-generate",
            settings_switch_row(
                state,
                cols,
                "Generate details when opening Create PR",
                "Fill the PR title and description from the branch commits when the composer opens.",
                prefs.pr_generate_on_open,
                &format!("{kp}settings.git.pr_generate"),
                State::settings_set_pr_generate_on_open,
            ),
        ),
        settings_group_marker_desc("Commit message", "How commit messages are written."),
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
        anchored(
            state,
            kp,
            "git-commit-prompt",
            settings_action_row(
                cols,
                "Commit message prompt",
                "Agent instructions for the commit message; {diff} inserts the staged diff. Empty uses the built-in prompt.",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::GitCommitPrompt,
                        "Write a short commit message",
                        field_w,
                    ),
                    action_button(state, kp, "git.prompt.save", "Save", |s| {
                        s.settings_save_commit_prompt();
                    }),
                ],
            ),
        ),
    ]);
    rows
}
