//! Git pane controls that change what Lumen does: background fetch, new worktrees and the
//! generated commit message.

use crate::state::{FETCH_MINUTES_CHOICES, SettingsField};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_info_row, settings_select_row, settings_switch_row, settings_toggle_row,
};
use lumen_i18n::Arg;

fn minutes_label(minutes: u32) -> String {
    if minutes == 0 {
        tr("Off")
    } else if minutes >= 60 {
        format!("{} h", minutes / 60)
    } else {
        tr_args(
            "settings.git.fetch_minutes",
            &[("n", Arg::Usize(minutes as usize))],
        )
    }
}

pub(super) fn repository_git_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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
    vec![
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
    ]
}

pub(super) fn git_workflow_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = branch_rows(state, cols, kp);
    rows.extend(hosted_review_rows(state, cols, kp));
    rows.extend(commit_rows(state, cols, kp));
    rows.extend(refresh_rows(state, cols, kp));
    rows
}

/// Branch prefix, local base, group order and comparison base.
fn branch_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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
    let group_order = prefs.source_control_group_order.as_str();
    let group_order_options: Vec<(&'static str, &'static str, bool, &'static str)> = vec![
        (
            "Changes first",
            "settings.git.groups.changes",
            group_order == "changes-first",
            "changes-first",
        ),
        (
            "Staged first",
            "settings.git.groups.staged",
            group_order == "staged-first",
            "staged-first",
        ),
    ];
    let compare_options: Vec<(&'static str, &'static str, bool, bool)> = vec![
        (
            "Repository default",
            "settings.git.compare.repository",
            !prefs.compare_against_upstream,
            false,
        ),
        (
            "Branch upstream",
            "settings.git.compare.upstream",
            prefs.compare_against_upstream,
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
    let mut rows = vec![
        settings_group_marker(""),
        anchored(
            state,
            kp,
            "git-branch-prefix-mode",
            settings_toggle_row(
                state,
                small,
                "Branch prefix",
                "What branches made with /worktree new start with: your Git name, a text of your own, or nothing.",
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
            "git-update-local-base",
            settings_switch_row(
                state,
                cols,
                "Update the local base branch",
                "A new workspace starts from the newest remote base, and your local copy of that branch moves up to it. A branch with uncommitted changes or commits of its own is left alone.",
                prefs.update_local_base_branch,
                &format!("{kp}settings.git.update_local_base"),
                State::settings_set_update_local_base_branch,
            ),
        ),
        anchored(
            state,
            kp,
            "git-group-order",
            settings_toggle_row(
                state,
                small,
                "Source control group order",
                "Which group stands on top in Source Control: Staged Changes or Changes.",
                &group_order_options,
                kp,
                State::settings_set_source_control_group_order,
            ),
        ),
        anchored(
            state,
            kp,
            "git-compare-base",
            settings_toggle_row(
                state,
                small,
                "Default comparison base",
                "What a branch is measured against: the repository's default branch, or its own upstream where it has one. A worktree can differ, in Git. Pull request and rebase targets are not affected.",
                &compare_options,
                kp,
                State::settings_set_compare_against_upstream,
            ),
        ),
    ]);
    rows
}

/// Defaults the hosted-review composer opens with.
fn hosted_review_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.settings_ui().workflow();
    let mut rows: Vec<El> = Vec::new();
    rows.extend([
        settings_group_marker_desc(
            "Hosted-review creation defaults",
            "How the form for a new pull request is filled in at first.",
        ),
        anchored(
            state,
            kp,
            "git-pr-draft",
            settings_switch_row(
                state,
                cols,
                "Draft by default",
                "A new pull request starts as a draft. You can still change it in the form.",
                state.pane_prefs().pr_draft,
                &format!("{kp}settings.git.pr_draft"),
                State::set_pr_draft,
            ),
        ),
        anchored(
            state,
            kp,
            "git-pr-use-template",
            settings_switch_row(
                state,
                cols,
                "Use review template when available",
                "An empty description is filled from the repository's own template, if it has one.",
                prefs.pr_use_template,
                &format!("{kp}settings.git.pr_use_template"),
                State::settings_set_pr_use_template,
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
                "An agent drafts the title and description when you open the form for a new pull request.",
                prefs.pr_generate_on_open,
                &format!("{kp}settings.git.pr_generate"),
                State::settings_set_pr_generate_on_open,
            ),
        ),
        anchored(
            state,
            kp,
            "git-pr-open-after",
            settings_switch_row(
                state,
                cols,
                "Open hosted review after creation",
                "Show the new pull request in your browser as soon as it exists.",
                prefs.pr_open_after_create,
                &format!("{kp}settings.git.pr_open_after"),
                State::settings_set_pr_open_after_create,
            ),
        ),
        anchored(
            state,
            kp,
            "git-pr-archive-merged",
            settings_switch_row(
                state,
                cols,
                "review_loop.settings.archive_merged",
                "review_loop.settings.archive_merged_detail",
                prefs.archive_merged_workspaces,
                &format!("{kp}settings.git.archive_merged"),
                State::settings_set_archive_merged_workspaces,
            ),
        ),
    ]);
    rows
}

/// How commit messages are written.
fn commit_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let field_w = if cols.stacked {
        (cols.content_w - 8.0 - 64.0).max(80.0)
    } else {
        214.0 + 40.0
    };
    let prefs = state.settings_ui().workflow();
    let rows = vec![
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
        settings_group_marker(""),
        anchored(
            state,
            kp,
            "git-ai-enabled",
            settings_switch_row(
                state,
                cols,
                "Show Source Control AI actions",
                "Show the Draft with AI button in the Source Control commit box.",
                prefs.source_control_ai_enabled,
                &format!("{kp}settings.git.ai_enabled"),
                State::settings_set_source_control_ai_enabled,
            ),
        ),
    ];
    rows
}

/// Pull request polling and the API budgets.
fn refresh_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let prefs = state.settings_ui().workflow();
    let mut rows: Vec<El> = Vec::new();
    let cadence = prefs.pr_auto_refresh.as_str();
    let cadence_options: Vec<(&'static str, &'static str, bool, &'static str)> = vec![
        (
            "Automatic",
            "settings.git.pr_refresh.default",
            cadence == "default",
            "default",
        ),
        (
            "Less often",
            "settings.git.pr_refresh.reduced",
            cadence == "reduced",
            "reduced",
        ),
        (
            "Manual",
            "settings.git.pr_refresh.off",
            cadence == "off",
            "off",
        ),
    ];
    rows.extend([
        settings_group_marker(""),
        anchored(
            state,
            kp,
            "git-pr-refresh",
            settings_select_row(
                state,
                small,
                "PR Updates",
                "Time between two looks at GitHub for new pull request and CI results.",
                &cadence_options,
                "git_pr_refresh",
                kp,
                State::settings_set_pr_auto_refresh,
            ),
        ),
        settings_group_marker_desc(
            "GitHub API budget",
            "How much of GitHub's hourly allowance is left for REST, search and GraphQL.",
        ),
        anchored(
            state,
            kp,
            "git-github-budget",
            settings_info_row(
                "REST",
                "Connect GitHub CLI to read the rate limit.".to_owned(),
            ),
        ),
        settings_info_row(
            "Search",
            "Connect GitHub CLI to read the search rate limit.".to_owned(),
        ),
        settings_info_row(
            "GraphQL",
            "Connect GitHub CLI to read the GraphQL rate limit.".to_owned(),
        ),
        settings_group_marker_desc(
            "GitLab API budget",
            "What GitLab reports as left of its request allowance, when it reports it.",
        ),
        anchored(
            state,
            kp,
            "git-gitlab-budget",
            settings_info_row(
                "GitLab REST",
                "Connect GitLab CLI to read the rate limit.".to_owned(),
            ),
        ),
    ]);
    rows
}
