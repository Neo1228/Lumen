//! Sharing pane: artifact publishing controls, destination picker and the local registry of
//! published links (sessions, artifacts and skills), replacing the reference cloud account rows
//! with Lumen's local-first targets.

use crate::state::{SHARE_DESTINATION_LABELS, SHARE_LINKS_LISTED, State};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, named_button};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
    settings_select_row, settings_switch_row,
};
use crate::view::theme::{muted, over};
use crate::view::widgets::{fixed_label, fixed_label_medium};

/// A numbered step of the artifacts guide, with description wrapping to the card width.
fn step(number: &str, title: &str, desc: &str, card_w: f32) -> El {
    let text_w = (card_w - 8.0 - 24.0 - 30.0).max(120.0);
    let desc = tr(desc);
    let lines = crate::view::text::wrap_to_width(&desc, 12.5, text_w, false);
    let text_h = 20.0 + 2.0 + 17.0 * lines.len().max(1) as f32;
    let mut text = col()
        .size(Size::Grow(1.0), Size::Fixed(text_h))
        .justify(Justify::Center)
        .gap(2.0)
        .child(fixed_label_medium(
            &tr(title),
            14.0,
            crate::view::theme::fg_text(),
            20.0,
        ));
    for line in &lines {
        text = text.child(fixed_label(line, 12.5, muted(), 17.0));
    }
    row()
        .size(Size::Grow(1.0), Size::Fixed(text_h.max(24.0) + 16.0))
        .align(Align::Center)
        .gap(30.0)
        .padding(Edges::xy(4.0, 8.0))
        .child(
            row()
                .size(Size::Fixed(24.0), Size::Fixed(24.0))
                .radius(999.0)
                .fill(over(t().accent, t().card))
                .center()
                .child(El::text(number.to_owned(), 12.0, muted())),
        )
        .child(text)
}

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
            "Revoke",
            format!("Revoke link for {}", link.name),
            move |s| {
                s.sharing_revoke(&revoke_id);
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
    let mut rows: Vec<El> = vec![
        settings_group_marker_desc(
            "Artifacts",
            "Share HTML, Markdown, sessions and skills with your team and manage their links.",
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
                prefs.share_artifact_links,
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
                prefs.share_show_artifacts_button,
                &format!("{kp}settings.share.show_artifacts_button"),
                State::set_share_show_artifacts_button,
            ),
        ),
        anchored(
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
        ),
        anchored(
            state,
            kp,
            "share-open-artifacts",
            settings_action_row(
                cols,
                "Open artifacts",
                "Files the agent created or changed, with a Share button in the preview.",
                vec![action_button(
                    state,
                    kp,
                    "sharing.open_artifacts",
                    "Open",
                    |s| {
                        s.open_artifacts_page();
                    },
                )],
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
    rows.push(settings_action_row(
        cols,
        "Share session or artifact",
        "Session export dialog and the Artifacts preview carry a Share button. Settings → Skills imports skills from a link or bundle.",
        vec![action_button(state, kp, "sharing.import", "Import skills", |s| {
            s.skills_import_open("");
        })],
    ));
    rows.push(settings_group_marker_desc(
        "How to use Artifacts",
        "Export a bundle or publish an unlisted link, then share the path or URL.",
    ));
    rows.push(step(
        "1",
        "Choose a destination",
        "Pick file export, this computer, a GitHub secret gist or an S3-compatible bucket above.",
        card_w,
    ));
    rows.push(step(
        "2",
        "Choose a file or session to share",
        "Use Share in the Artifacts preview or the session export dialog, or Share skills on a skill row.",
        card_w,
    ));
    rows.push(step(
        "3",
        "Review and redact",
        "Secrets and absolute home paths are replaced before packing; scripts and executables are listed in skills.",
        card_w,
    ));
    rows.push(step(
        "4",
        "Copy the link or path",
        "Revoke from Shared links below or on the shelf; revoked links stop working immediately.",
        card_w,
    ));
    rows.push(settings_group_marker_desc(
        "Shared links",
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
    rows
}
