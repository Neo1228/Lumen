//! Sharing pane: artifact publishing controls, destination picker and the local registry of
//! published links (sessions, artifacts and skills), replacing the reference cloud account rows
//! with Lumen's local-first targets.

use crate::icons::AppIcon;
use crate::state::SettingsPane;
use crate::state::{SHARE_DESTINATION_LABELS, SHARE_LINKS_LISTED, State};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, named_button};
use crate::view::settings::how_to::{OpenButton, how_to_row};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
    settings_select_row,
};

fn link_row(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    index: usize,
    link: &crate::state::SharedLink,
) -> El {
    let active = link.is_active(lumen_core::timeutil::now_secs());
    let destination = crate::state::destination_label(link.destination);
    let state_word = if link.revoked {
        "Revoked"
    } else if active {
        "Active"
    } else {
        "Expired"
    };
    let detail = format!("{} · {} · {}", destination, state_word, link.url);
    let title = format!("{} · {}", link.name, link.kind.slug());
    let copy_id = link.id.clone();
    let revoke_id = link.id.clone();
    let mut controls = vec![named_button(
        state,
        kp,
        &format!("sharing.link.{index}.copy"),
        "Copy",
        format!("Copy link for {}", link.name),
        move |s| {
            s.sharing_copy_link(&copy_id);
        },
    )];
    if active {
        controls.push(named_button(
            state,
            kp,
            &format!("sharing.link.{index}.revoke"),
            if state
                .settings_ui()
                .confirm_armed(&crate::state::Confirm::ShareRevoke(revoke_id.clone()))
            {
                "session.undo.confirm_again"
            } else {
                "Revoke"
            },
            format!("Revoke link for {}", link.name),
            move |s| {
                if s.settings_confirm(crate::state::Confirm::ShareRevoke(revoke_id.clone())) {
                    s.sharing_revoke(&revoke_id);
                }
            },
        ));
    }
    settings_action_row(cols, &title, &detail, controls)
}

pub(super) fn sharing_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let card_w = cols.content_w - 2.0 * 21.0 - 2.0;
    let selected = usize::from(prefs.share_destination.min(3));
    let option_keys: Vec<String> = (0..SHARE_DESTINATION_LABELS.len())
        .map(|index| format!("settings.share.destination.{index}"))
        .collect();
    let label_strings: Vec<String> = SHARE_DESTINATION_LABELS
        .iter()
        .map(|label| tr(label))
        .collect();
    let destination_options: Vec<(&str, &str, bool, u8)> = label_strings
        .iter()
        .enumerate()
        .map(|(index, label)| {
            (
                label.as_str(),
                option_keys[index].as_str(),
                index == selected,
                index as u8,
            )
        })
        .collect();
    let signed_in = prefs.share_signed_in;
    let mut rows: Vec<El> = vec![
        settings_group_marker_desc(
            "Shared links",
            "Where links go and the links you've published.",
        ),
        anchored(
            state,
            kp,
            "share-publish",
            crate::view::settings::rows::settings_switch_row(
                state,
                cols,
                "settings_a.share.publish_title",
                "settings_a.share.publish_desc",
                prefs.share_publish_links,
                &format!("{kp}settings.share.publish"),
                State::set_share_publish_links,
            ),
        ),
        anchored(
            state,
            kp,
            "share-show-button",
            crate::view::settings::rows::settings_switch_row(
                state,
                cols,
                "settings_a.share.show_button_title",
                "settings_a.share.show_button_desc",
                prefs.show_artifacts_button,
                &format!("{kp}settings.share.show_button"),
                State::set_show_artifacts_button,
            ),
        ),
        anchored(
            state,
            kp,
            "share-signin",
            if signed_in {
                settings_action_row(
                    cols,
                    "settings_a.account_signin.signed_in",
                    "settings_a.account_signin.signed_desc",
                    vec![action_button(
                        state,
                        kp,
                        "sharing.signout",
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
                            "sharing.signin",
                            "settings_a.account_signin.sign_in",
                            |s| {
                                s.set_share_signed_in(true);
                            },
                        ),
                        action_button(
                            state,
                            kp,
                            "sharing.open_account",
                            "settings_a.account_signin.open_account",
                            |s| {
                                s.show_settings_pane(SettingsPane::Accounts);
                            },
                        ),
                    ],
                )
            },
        ),
        settings_group_marker_desc(
            "How to use Artifacts",
            if prefs.share_publish_links {
                "Publish HTML or Markdown files as public links, then share them with your team."
            } else {
                "Enable artifact sharing above to publish HTML or Markdown files as public links."
            },
        ),
        anchored(
            state,
            kp,
            "share-open-artifacts",
            how_to_row(
                &[
                    (
                        "Choose a file to share",
                        "Open an HTML or Markdown file and select Share as artifact, or ask an agent to share it.",
                    ),
                    (
                        "Copy the public link",
                        "After publishing, copy the link and send it to your team.",
                    ),
                    (
                        "Manage it in Lumen",
                        "Open Artifacts from the sidebar to preview or remove links.",
                    ),
                ],
                Some(OpenButton {
                    key: format!("{kp}settings.sharing.open_artifacts"),
                    title: "Open artifacts",
                    description: "Preview, copy, and manage links shared through your account.",
                    icon: AppIcon::Files,
                    on_press: |s| {
                        s.open_artifacts_page();
                    },
                }),
                card_w,
            ),
        ),
        settings_group_marker_desc("Published links", "Links you've published."),
    ];
    if signed_in {
        rows.push(settings_info_row(
            "settings_a.account_signin.controls_title",
            tr("settings_a.account_signin.rows_sort"),
        ));
    }
    let links = if signed_in {
        state.share_links()
    } else {
        Vec::new()
    };
    let shown = links.len().min(SHARE_LINKS_LISTED);
    if !signed_in {
        rows.push(anchored(
            state,
            kp,
            "share-links",
            settings_info_row(
                "Shared links",
                tr("settings_a.account_signin.links_loading"),
            ),
        ));
    } else if links.is_empty() {
        rows.push(anchored(
            state,
            kp,
            "share-links",
            settings_info_row(
                "No shared links yet",
                "Share a session, artifact or skill and it will appear here with Copy and Revoke."
                    .to_owned(),
            ),
        ));
    } else {
        for (index, link) in links.iter().take(shown).enumerate() {
            let row = link_row(state, cols, kp, index, link);
            rows.push(if index == 0 {
                anchored(state, kp, "share-links", row)
            } else {
                row
            });
        }
    }
    if links.len() > shown {
        rows.push(settings_info_row(
            "More links",
            format!(
                "+{} · {}",
                links.len() - shown,
                tr("older links are kept in the share index.")
            ),
        ));
    }
    let destination_note = match state.share_destination_kind() {
        crate::state::DestinationKind::FileExport => {
            "Bundles are written to the Lumen data folder as private .lumenshare files."
        }
        crate::state::DestinationKind::Companion => {
            "Links are served by the companion server with an expiring token. Start the companion in Mobile settings first."
        }
        crate::state::DestinationKind::GitHubGist => {
            "Uses sharing.json (gist token) or the gh CLI to create secret gists."
        }
        crate::state::DestinationKind::S3 => {
            "Uses the bucket, endpoint, region and credentials stored in sharing.json."
        }
    };
    rows.push(settings_group_marker_desc(
        "Sharing targets",
        "Where new links and exported bundles go. No Lumen account is needed.",
    ));
    rows.push(anchored(
        state,
        kp,
        "share-destination",
        settings_select_row(
            state,
            cols,
            "Share destination",
            "Where new links and exported bundles go. No Lumen account is needed.",
            &destination_options,
            "share-destination",
            kp,
            State::sharing_set_destination,
        ),
    ));
    rows.push(settings_info_row(
        "Sharing targets",
        destination_note.to_owned(),
    ));
    rows.push(settings_action_row(
        cols,
        "Share session or artifact",
        "Session export dialog and the Artifacts preview carry a Share button. Settings → Skills imports skills from a link or bundle.",
        vec![action_button(state, kp, "sharing.import", "Import skills", |s| {
            s.skills_import_open("");
        })],
    ));
    rows
}
