//! Git pane controls that change what Lumen does: background fetch, new worktrees and the
//! generated commit message.

use crate::state::{FETCH_MINUTES_CHOICES, SettingsField};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_info_row, settings_select_row, settings_switch_row, settings_toggle_row,
};
use crate::view::text::fit_text;
use crate::view::theme::{FS_BODY, FS_LABEL, FS_TINY, RADIUS_MD};

fn minutes_label(minutes: u32) -> String {
    if minutes == 0 {
        tr("Off")
    } else if minutes >= 60 {
        format!("{} h", minutes / 60)
    } else {
        format!("{minutes} {}", tr("min"))
    }
}

const SC_AI_ACTIONS: [(&str, &str, &str); 8] = [
    (
        "commitMessage",
        "Commit message",
        "Generate the commit message from staged changes.",
    ),
    (
        "pullRequest",
        "Pull request details",
        "Generate the hosted review title and description.",
    ),
    (
        "branchName",
        "Branch name",
        "Rename Lumen-created branches from the initial agent task.",
    ),
    (
        "commitFailure",
        "Commit failure fixes",
        "Start an agent when a commit hook or git commit fails.",
    ),
    (
        "pushFailure",
        "Push failure fixes",
        "Start an agent when a pre-push hook or git push fails.",
    ),
    (
        "checks",
        "Broken checks fixes",
        "Start an agent from failed hosted-review checks.",
    ),
    (
        "conflicts",
        "Conflict resolution",
        "Start an agent for local or hosted-review merge conflicts.",
    ),
    (
        "comments",
        "Review comment resolution",
        "Start an agent from selected unresolved PR or MR comments.",
    ),
];

#[allow(clippy::too_many_arguments)]
fn sc_ai_recipe_card(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    id: &str,
    title: &str,
    desc: &str,
    active: bool,
    template: &str,
    args: &str,
    field_w: f32,
) -> El {
    let width = (cols.content_w - 8.0).max(200.0);
    let inner_w = (width - 24.0).max(120.0);
    let text_w = (inner_w - 150.0).max(80.0);
    let mut card = col()
        .size(
            Size::Fixed(width),
            Size::Fixed(if active { 172.0 } else { 70.0 }),
        )
        .padding(Edges::all(12.0))
        .radius(RADIUS_MD)
        .fill(t().card)
        .border(t().border, 1.0)
        .gap(8.0);
    let mut header = row()
        .size(Size::Fixed(inner_w), Size::Fixed(38.0))
        .align(Align::Start)
        .gap(8.0)
        .child(
            col()
                .size(Size::Fixed(text_w), Size::Fixed(38.0))
                .gap(0.0)
                .child(
                    El::text(tr(title), FS_BODY, crate::view::theme::fg_text())
                        .medium()
                        .size(Size::Fixed(text_w), Size::Fixed(20.0)),
                )
                .child(
                    El::text(
                        fit_text(&tr(desc), 11.0, text_w, false),
                        FS_TINY,
                        crate::view::theme::muted(),
                    )
                    .size(Size::Fixed(text_w), Size::Fixed(16.0)),
                ),
        );
    if active {
        header = header.child(
            row()
                .size(Size::Fixed(144.0), Size::Fixed(32.0))
                .align(Align::Center)
                .justify(Justify::End)
                .gap(6.0)
                .child(action_button(state, kp, "git.ai.save", "Save", |s| {
                    s.settings_save_sc_ai_recipe();
                }))
                .child(action_button(state, kp, "git.ai.reset", "Reset", |s| {
                    s.settings_reset_sc_ai_recipe();
                })),
        );
    } else {
        let summary = if template == "{basePrompt}" && args.is_empty() {
            tr("Default")
        } else {
            fit_text(template, 11.0, 160.0, false)
        };
        header = header.child(
            row()
                .size(Size::Fixed(58.0), Size::Fixed(20.0))
                .align(Align::Center)
                .justify(Justify::End)
                .child(El::text(summary, FS_TINY, crate::view::theme::muted())),
        );
        let edit_id = id.to_owned();
        header = header.child(action_button(
            state,
            kp,
            &format!("git.ai.edit.{id}"),
            "Edit",
            move |s| s.settings_select_sc_ai_action(&edit_id),
        ));
    }
    card = card.child(header);
    if active {
        let label_w = 112.0;
        let args_w = (inner_w - label_w - 8.0).clamp(120.0, 260.0);
        card = card.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(32.0))
                .align(Align::Center)
                .gap(8.0)
                .child(
                    El::text(
                        tr("settings.arguments"),
                        FS_LABEL,
                        crate::view::theme::muted(),
                    )
                    .size(Size::Fixed(label_w), Size::Fixed(18.0)),
                )
                .child(text_field(
                    state,
                    kp,
                    SettingsField::ScAiArgs,
                    "--flag value",
                    args_w,
                )),
        );
        card = card.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(32.0))
                .align(Align::Center)
                .gap(8.0)
                .child(
                    El::text(
                        tr("Command template"),
                        FS_LABEL,
                        crate::view::theme::muted(),
                    )
                    .size(Size::Fixed(label_w), Size::Fixed(18.0)),
                )
                .child(text_field(
                    state,
                    kp,
                    SettingsField::ScAiTemplate,
                    "{basePrompt}",
                    (inner_w - label_w - 8.0).clamp(120.0, 420.0),
                )),
        );
        let _ = field_w;
    }
    card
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
    ]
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
    let jira_case = prefs.jira_issue_key_case.as_str();
    let jira_case_options: Vec<(&'static str, &'static str, bool, &'static str)> = vec![
        (
            "Lowercase",
            "settings.git.jira.lowercase",
            jira_case == "lowercase",
            "lowercase",
        ),
        (
            "Uppercase key",
            "settings.git.jira.preserve",
            jira_case == "preserve",
            "preserve",
        ),
    ];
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
            "git-jira-case",
            settings_toggle_row(
                state,
                small,
                "Jira issue key case",
                "settings_a.git.jira_case_desc",
                &jira_case_options,
                kp,
                State::settings_set_jira_issue_key_case,
            ),
        ),
        anchored(
            state,
            kp,
            "git-update-local-base",
            settings_switch_row(
                state,
                cols,
                "Update the local base branch",
                "Refresh the remote base and fast-forward the matching local branch when creating a workspace. Skip branches with uncommitted changes or local-only commits.",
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
                "Choose whether Staged Changes or Changes appear first in Source Control.",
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
                "Compare commits against the repository default or the branch’s upstream. If there’s no upstream, use the repository default. Override per worktree in Git. PR and rebase targets stay unchanged.",
                &compare_options,
                kp,
                State::settings_set_compare_against_upstream,
            ),
        ),
        anchored(
            state,
            kp,
            "git-auto-rename",
            settings_switch_row(
                state,
                cols,
                "Automatically rename branches and worktrees",
                "When an agent starts, rename the generated branch (e.g. Nautilus) to match the task. Pushed and manually named branches stay unchanged.",
                prefs.auto_rename_branch_from_work,
                &format!("{kp}settings.git.auto_rename"),
                State::settings_set_auto_rename_branch,
            ),
        ),
    ]);
    rows.extend([
        settings_group_marker_desc(
            "Hosted-review creation defaults",
            "Defaults used when the hosted-review composer opens.",
        ),
        anchored(
            state,
            kp,
            "git-pr-draft",
            settings_switch_row(
                state,
                cols,
                "Draft by default",
                "Create hosted reviews as drafts unless changed in the composer.",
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
                "Prefer repository pull request templates when no description is set.",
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
                "Run hosted-review detail generation once when the composer opens.",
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
                "Open the created hosted review in your browser after submit.",
                prefs.pr_open_after_create,
                &format!("{kp}settings.git.pr_open_after"),
                State::settings_set_pr_open_after_create,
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
        settings_group_marker_desc(
            "Source Control AI defaults",
            "Choose which AI actions appear and the agent recipes they run.",
        ),
        anchored(
            state,
            kp,
            "git-ai-enabled",
            settings_switch_row(
                state,
                cols,
                "Show Source Control AI actions",
                "Adds action recipes for Source Control commit, pull request, branch-name, and fix actions.",
                prefs.source_control_ai_enabled,
                &format!("{kp}settings.git.ai_enabled"),
                State::settings_set_source_control_ai_enabled,
            ),
        ),
        anchored(
            state,
            kp,
            "git-action-recipes",
            settings_info_row(
                "Action recipes",
                "Agent, CLI arguments, and command template used by each Source Control AI button.".to_owned(),
            ),
        ),
    ]);
    if prefs.source_control_ai_enabled {
        let active = state
            .settings_ui()
            .workflow()
            .source_control_ai_action
            .clone();
        for (id, title, desc) in SC_AI_ACTIONS {
            let template = state
                .settings_ui()
                .workflow()
                .source_control_ai_templates
                .get(id)
                .cloned()
                .unwrap_or_else(|| "{basePrompt}".to_owned());
            let args = state
                .settings_ui()
                .workflow()
                .source_control_ai_args
                .get(id)
                .cloned()
                .unwrap_or_default();
            rows.push(sc_ai_recipe_card(
                state,
                cols,
                kp,
                id,
                title,
                desc,
                active == id,
                &template,
                &args,
                field_w,
            ));
        }
    }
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
        settings_group_marker_desc(
            "Updates",
            "How often to check for pull request and CI changes.",
        ),
        anchored(
            state,
            kp,
            "git-pr-refresh",
            settings_select_row(
                state,
                small,
                "PR Updates",
                "How often Lumen checks GitHub for pull request and CI changes.",
                &cadence_options,
                "git_pr_refresh",
                kp,
                State::settings_set_pr_auto_refresh,
            ),
        ),
        settings_group_marker_desc(
            "GitHub API budget",
            "Current GitHub CLI REST, Search, and GraphQL rate limits.",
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
            "Current GitLab CLI REST rate-limit headers when available.",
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
