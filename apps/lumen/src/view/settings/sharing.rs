//! Sharing pane: artifact publishing controls, destination picker and the local registry of
//! published links (sessions, artifacts and skills). Every destination is local or the user's
//! own: there is no Lumen account or hosted service.

use crate::state::{SHARE_DESTINATION_LABELS, SHARE_LINKS_LISTED, State};
use crate::view::prelude::*;
use crate::view::settings::fields::BUTTON_H;
use crate::view::settings::fields::named_button;
use crate::view::settings::how_to::how_to_row;
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, disclosure_row, settings_action_row, settings_group_marker_desc,
    settings_info_row, settings_select_row,
};
use crate::view::widgets::controls::ConfirmButton;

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
        crate::view::i18n::tr_args(
            "korean.settings.copy_link_for",
            &[("name", lumen_i18n::Arg::Str(&link.name))],
        ),
        move |s| {
            s.sharing_copy_link(&copy_id);
        },
    )];
    if active {
        controls.push(
            ConfirmButton {
                key: &format!("{kp}settings.sharing.link.{index}.revoke"),
                label: &tr("Revoke"),
                confirm: &tr("session.undo.confirm_again"),
                armed: state
                    .settings_ui()
                    .confirm_armed(&crate::state::Confirm::ShareRevoke(revoke_id.clone())),
                height: BUTTON_H,
            }
            .build_named(
                state,
                &crate::view::i18n::tr_args(
                    "korean.settings.revoke_link_for",
                    &[("name", lumen_i18n::Arg::Str(&link.name))],
                ),
                move |s| {
                    if s.settings_confirm(crate::state::Confirm::ShareRevoke(revoke_id.clone())) {
                        s.sharing_revoke(&revoke_id);
                    }
                },
            ),
        );
    }
    settings_action_row(cols, &title, &detail, controls)
}

pub(in crate::view) fn sharing_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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
    // What may be published, and where it goes.
    let mut rows: Vec<El> = vec![
        settings_group_marker_desc(
            "ui_polish.sharing.publishing",
            "ui_polish.sharing.publishing_desc",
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
        crate::view::settings::skills::allow_publish_row(state, cols, kp),
        anchored(
            state,
            kp,
            "share-destination",
            settings_select_row(
                state,
                cols,
                "Share destination",
                "Choose a file export, the companion server, a GitHub gist or an S3 bucket.",
                &destination_options,
                "share-destination",
                kp,
                State::sharing_set_destination,
            ),
        ),
    ];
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
    rows.push(settings_info_row(
        "Sharing targets",
        destination_note.to_owned(),
    ));
    rows.push(settings_group_marker_desc(
        "Published links",
        "Links you've published.",
    ));
    let links = state.share_links();
    let shown = links.len().min(SHARE_LINKS_LISTED);
    if links.is_empty() {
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
    rows.extend(crate::view::settings::skills::skills_rows(state, cols, kp));
    rows.extend(crate::view::settings::artifacts::artifacts_rows(
        state, cols, kp,
    ));
    rows.push(anchored(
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
    ));
    // The numbered walkthroughs are one press away instead of between the switches.
    rows.push(disclosure_row(
        state,
        kp,
        "sharing-how",
        "ui_polish.sharing.how",
    ));
    if state.settings_disclosed("sharing-how") {
        rows.push(anchored(
            state,
            kp,
            "share-open-artifacts",
            how_to_row(
                &[
                    (
                        "Choose a file to share",
                        "Open the HTML or Markdown file and press Share as artifact. An agent can do it for you too.",
                    ),
                    (
                        "Copy the public link",
                        "You get a link once it is published. Pass it on to your team.",
                    ),
                    (
                        "Manage it in Lumen",
                        "Everything you shared is under Artifacts. View a page or take its link down there.",
                    ),
                ],
                card_w,
            ),
        ));
        rows.push(crate::view::settings::skills::share_how_to(card_w));
    }
    rows
}
