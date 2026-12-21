//! Artifacts pane: how many edited files the Artifacts page lists and how much of one it reads.

use crate::state::{ARTIFACT_LIMIT_CHOICES, ARTIFACT_PREVIEW_CHOICES, SettingsPane};
use crate::view::prelude::*;
use crate::view::settings::fields::action_button;
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
    settings_select_row, settings_switch_row,
};

fn preview_label(kib: u32) -> String {
    if kib >= 1024 {
        format!("{} MiB", kib / 1024)
    } else {
        format!("{kib} KiB")
    }
}

pub(super) fn artifacts_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let prefs = state.settings_ui().workflow();
    let (preview, limit) = (prefs.artifact_preview_kib, prefs.artifact_limit);
    let preview_labels: Vec<String> = ARTIFACT_PREVIEW_CHOICES
        .iter()
        .map(|kib| preview_label(*kib))
        .collect();
    let preview_keys: Vec<String> = ARTIFACT_PREVIEW_CHOICES
        .iter()
        .map(|kib| format!("settings.artifacts.preview.{kib}"))
        .collect();
    let preview_options: Vec<(&str, &str, bool, u32)> = ARTIFACT_PREVIEW_CHOICES
        .iter()
        .enumerate()
        .map(|(index, kib)| {
            (
                preview_labels[index].as_str(),
                preview_keys[index].as_str(),
                preview == *kib,
                *kib,
            )
        })
        .collect();
    let limit_labels: Vec<String> = ARTIFACT_LIMIT_CHOICES.iter().map(u32::to_string).collect();
    let limit_keys: Vec<String> = ARTIFACT_LIMIT_CHOICES
        .iter()
        .map(|count| format!("settings.artifacts.limit.{count}"))
        .collect();
    let limit_options: Vec<(&str, &str, bool, u32)> = ARTIFACT_LIMIT_CHOICES
        .iter()
        .enumerate()
        .map(|(index, count)| {
            (
                limit_labels[index].as_str(),
                limit_keys[index].as_str(),
                limit == *count,
                *count,
            )
        })
        .collect();
    let prefs_pane = state.pane_prefs();
    let signed_in = prefs_pane.share_signed_in;
    let mut rows = vec![
        settings_group_marker_desc(
            "Artifacts",
            "Share HTML and Markdown files with your team and manage their public links.",
        ),
        anchored(
            state,
            kp,
            "artifacts-signin",
            if signed_in {
                settings_action_row(
                    cols,
                    "settings_a.account_signin.signed_in",
                    "settings_a.account_signin.signed_desc",
                    vec![action_button(
                        state,
                        kp,
                        "artifacts.signout",
                        "Sign out",
                        |s| {
                            s.set_share_signed_in(false);
                        },
                    )],
                )
            } else {
                settings_action_row(
                    cols,
                    "settings_a.account_signin.share_title",
                    "settings_a.account_signin.share_desc",
                    vec![
                        action_button(
                            state,
                            kp,
                            "artifacts.signin",
                            "settings_a.account_signin.sign_in",
                            |s| {
                                s.set_share_signed_in(true);
                            },
                        ),
                        action_button(
                            state,
                            kp,
                            "artifacts.open_account",
                            "settings_a.account_signin.open_account",
                            |s| {
                                s.show_settings_pane(SettingsPane::Accounts);
                            },
                        ),
                    ],
                )
            },
        ),
        anchored(
            state,
            kp,
            "share-artifact-links",
            settings_switch_row(
                state,
                cols,
                "Allow publishing public artifact links",
                "Anyone with the link can view or install what you publish. Links stay active until revoked.",
                prefs_pane.share_artifact_links,
                &format!("{kp}settings.share.artifact_links"),
                State::set_share_artifact_links,
            ),
        ),
        anchored(
            state,
            kp,
            "share-artifact-show-button",
            settings_switch_row(
                state,
                cols,
                "Show artifacts button",
                "Show the Artifacts shortcut in the sidebar.",
                prefs_pane.share_show_artifacts_button,
                &format!("{kp}settings.share.show_artifacts_button"),
                State::set_share_show_artifacts_button,
            ),
        ),
        settings_group_marker_desc(
            "Artifacts page",
            "Files agents produced, how many are listed and how much previews.",
        ),
        anchored(
            state,
            kp,
            "artifacts-open",
            settings_action_row(
                cols,
                "Open artifacts",
                "Files the agent created or changed, collected from session transcripts.",
                vec![action_button(state, kp, "artifacts.open", "Open", |s| {
                    s.open_artifacts_page();
                })],
            ),
        ),
        anchored(
            state,
            kp,
            "artifact-limit",
            settings_select_row(
                state,
                small,
                "Artifacts listed",
                "Most files listed; the newest sessions win.",
                &limit_options,
                "artifact_limit",
                kp,
                State::settings_set_artifact_limit,
            ),
        ),
        anchored(
            state,
            kp,
            "artifact-preview",
            settings_select_row(
                state,
                small,
                "Preview size",
                "Most of a file the preview reads; larger files are cut off.",
                &preview_options,
                "artifact_preview",
                kp,
                State::settings_set_artifact_preview,
            ),
        ),
    ];
    if !signed_in {
        rows.push(settings_info_row(
            "settings_a.account_signin.publishing_disabled_title",
            tr("settings_a.account_signin.publishing_disabled"),
        ));
    }
    rows
}
