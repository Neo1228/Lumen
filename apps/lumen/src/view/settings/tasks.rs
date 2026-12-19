//! Tasks pane: what the Tasks page and the pull request page start on.

use lumen_integrations::forge::MergeMethod;

use crate::state::{TaskKindFilter, TaskSourceFilter, TaskStateFilter};
use crate::view::prelude::*;
use crate::view::settings::fields::action_button;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_select_row,
    settings_toggle_row,
};

const METHODS: [(MergeMethod, &str, &str); 3] = [
    (MergeMethod::Merge, "Merge commit", "merge"),
    (MergeMethod::Squash, "Squash", "squash"),
    (MergeMethod::Rebase, "Rebase", "rebase"),
];

pub(super) fn tasks_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let prefs = state.settings_ui().workflow();
    let (source, kind, task_state, method) = (
        prefs.task_source(),
        prefs.task_kind(),
        prefs.task_state(),
        prefs.merge_method(),
    );
    let source_keys: Vec<String> = TaskSourceFilter::ALL
        .iter()
        .enumerate()
        .map(|(index, _)| format!("settings.tasks.source.{index}"))
        .collect();
    let source_options: Vec<(&str, &str, bool, TaskSourceFilter)> = TaskSourceFilter::ALL
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            (
                choice.label(),
                source_keys[index].as_str(),
                source == *choice,
                *choice,
            )
        })
        .collect();
    let kind_keys: Vec<String> = TaskKindFilter::ALL
        .iter()
        .enumerate()
        .map(|(index, _)| format!("settings.tasks.kind.{index}"))
        .collect();
    let kind_options: Vec<(&str, &str, bool, TaskKindFilter)> = TaskKindFilter::ALL
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            (
                choice.label(),
                kind_keys[index].as_str(),
                kind == *choice,
                *choice,
            )
        })
        .collect();
    let states = [TaskStateFilter::Open, TaskStateFilter::All];
    let state_keys = ["settings.tasks.state.open", "settings.tasks.state.all"];
    let state_options: Vec<(&str, &str, bool, TaskStateFilter)> = states
        .iter()
        .zip(state_keys)
        .map(|(choice, key)| (choice.label(), key, task_state == *choice, *choice))
        .collect();
    let method_keys: Vec<String> = METHODS
        .iter()
        .map(|(_, _, id)| format!("settings.tasks.merge.{id}"))
        .collect();
    let method_options: Vec<(&str, &str, bool, MergeMethod)> = METHODS
        .iter()
        .enumerate()
        .map(|(index, (choice, label, _))| {
            (
                *label,
                method_keys[index].as_str(),
                method == *choice,
                *choice,
            )
        })
        .collect();
    vec![
        settings_group_marker("Tasks page"),
        anchored(
            state,
            kp,
            "tasks-source",
            settings_select_row(
                state,
                small,
                "Default task source",
                "Where the Tasks page loads items from when it first opens.",
                &source_options,
                "tasks_source",
                kp,
                State::settings_set_tasks_source,
            ),
        ),
        anchored(
            state,
            kp,
            "tasks-kind",
            settings_toggle_row(
                state,
                small,
                "Default task type",
                "Issues, pull requests or both.",
                &kind_options,
                kp,
                State::settings_set_tasks_kind,
            ),
        ),
        anchored(
            state,
            kp,
            "tasks-state",
            settings_toggle_row(
                state,
                small,
                "Default task state",
                "Open items only, or every state.",
                &state_options,
                kp,
                State::settings_set_tasks_state,
            ),
        ),
        settings_action_row(
            cols,
            "Tasks page",
            "Issues and pull requests from GitHub, GitLab, Linear and Jira.",
            vec![action_button(state, kp, "tasks.open", "Open", |s| {
                s.open_tasks();
            })],
        ),
        settings_group_marker("Pull requests"),
        anchored(
            state,
            kp,
            "merge-method",
            settings_toggle_row(
                state,
                small,
                "Merge method",
                "Strategy a pull request page starts on; the page can still change it.",
                &method_options,
                kp,
                State::settings_set_merge_method,
            ),
        ),
    ]
}
