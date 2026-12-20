//! Skills pane: share skills with an unlisted link, and every skill and command found for
//! this workspace, each switched on or off.

use crate::icons::AppIcon;
use crate::state::{SHARE_DESTINATION_LABELS, SkillEntry, SkillKind};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, named_button};
use crate::view::settings::how_to::{OpenButton, how_to_row};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
    settings_select_row, settings_switch_row,
};
use crate::view::theme::{green, yellow};

/// Most entries listed; the Skills page lists the rest.
const LISTED: usize = 30;

fn entry_row(state: &State, cols: SettingsCols, kp: &str, index: usize, entry: &SkillEntry) -> El {
    let kind = match entry.kind {
        SkillKind::Skill => "Skill",
        SkillKind::Command => "Command",
    };
    let detail = if entry.description.is_empty() {
        entry.display.clone()
    } else {
        entry.description.clone()
    };
    let detail = if detail.chars().count() > 160 {
        format!(
            "{}…",
            detail.chars().take(160).collect::<String>().trim_end()
        )
    } else {
        detail
    };
    let detail = format!("{} · {}", tr(kind), detail);
    let path = entry.path.to_string_lossy().into_owned();
    let (word, color, button) = if entry.enabled {
        ("On", green(), "Disable")
    } else {
        ("Off", yellow(), "Enable")
    };
    let name = if entry.kind == SkillKind::Command {
        format!("/{}", entry.name)
    } else {
        entry.name.clone()
    };
    settings_action_row(
        cols,
        &name,
        &detail,
        vec![
            El::text(tr(word).to_string(), 13.0, color).size(Size::Fixed(28.0), Size::Fixed(20.0)),
            named_button(
                state,
                kp,
                &format!("skills.toggle.{index}"),
                button,
                format!("{} {}", tr(button), name),
                move |s| s.skills_toggle_path(&path),
            ),
        ],
    )
}

pub(super) fn skills_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let selected_destination = usize::from(prefs.share_destination.min(3));
    let destination_keys: Vec<String> = (0..SHARE_DESTINATION_LABELS.len())
        .map(|index| format!("settings.share.destination.{index}"))
        .collect();
    let destination_labels: Vec<String> = SHARE_DESTINATION_LABELS
        .iter()
        .map(|label| tr(label))
        .collect();
    let destination_options: Vec<(&str, &str, bool, u8)> = destination_labels
        .iter()
        .enumerate()
        .map(|(index, label)| {
            (
                label.as_str(),
                destination_keys[index].as_str(),
                index == selected_destination,
                index as u8,
            )
        })
        .collect();
    let (enabled, total) = state.skills_count_enabled();
    // Card inner width: the group card's padding and border come off the page column.
    let card_w = cols.content_w - 2.0 * 21.0 - 2.0;
    let entries = state.skills_all();
    let mut rows: Vec<El> = vec![
        settings_group_marker_desc(
            "Unlisted skill links",
            "Bundles are unlisted. Anyone with the link has access, so share it only with people you trust.",
        ),
        anchored(
            state,
            kp,
            "share-allow",
            settings_switch_row(
                state,
                cols,
                "Allow agents and the Lumen CLI to publish skill links",
                "Let commands publish named skills. Off by default because folders may contain scripts, settings or secrets.",
                prefs.share_allow_publish,
                &format!("{kp}settings.share.allow_publish"),
                State::set_share_allow_publish,
            ),
        ),
        anchored(
            state,
            kp,
            "share-show-button",
            settings_switch_row(
                state,
                cols,
                "Show Skills button",
                "Show the Skills shortcut in the sidebar.",
                prefs.share_show_skills_button,
                &format!("{kp}settings.share.show_skills_button"),
                State::set_share_show_skills_button,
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
                "Where new skill links go. No Lumen account is needed.",
                &destination_options,
                "skills-share-destination",
                kp,
                State::sharing_set_destination,
            ),
        ),
        anchored(
            state,
            kp,
            "skills-import",
            settings_action_row(
                cols,
                "Import skills from a link or bundle",
                "Inspect files, scripts and executables before trusting and installing.",
                vec![action_button(state, kp, "skills.import", "Import", |s| {
                    s.skills_import_open("");
                })],
            ),
        ),
        settings_group_marker_desc(
            "How to share skills",
            "Publish one skill or a bundle of skills behind one link.",
        ),
        how_to_row(
            &[
                (
                    "Select one or more skills",
                    "Open Skills, choose Share skills, and select the skills to bundle behind one link.",
                ),
                (
                    "Review and publish",
                    "Review included files, scripts, and executables before uploading the immutable bundle.",
                ),
                (
                    "Copy the unlisted link",
                    "Anyone with the link can inspect and install all or selected skills without signing in.",
                ),
                (
                    "Manage or revoke links",
                    "Revoking blocks future access. Skills already installed on another machine remain there.",
                ),
            ],
            Some(OpenButton {
                key: format!("{kp}settings.skills.open_row"),
                title: "Open skills",
                description: "Publish a bundle, install from a link, or manage installed and shared skills.",
                icon: AppIcon::Brain,
                on_press: |s| s.open_skills_page(),
            }),
            card_w,
        ),
    ];
    // Existing installed-skills list stays below the sharing controls.
    rows.push(settings_group_marker_desc(
        "Installed skills",
        "Skills found on this computer and how many are enabled.",
    ));
    rows.push(anchored(
        state,
        kp,
        "skills-open",
        settings_action_row(
            cols,
            "Open skills",
            &format!(
                "{enabled} / {total} · {}",
                tr("Create, edit and search them on the Skills page.")
            ),
            vec![
                action_button(state, kp, "skills.refresh", "Refresh", |s| {
                    s.refresh_skills();
                }),
                action_button(state, kp, "skills.open", "Open", |s| {
                    s.open_skills_page();
                }),
            ],
        ),
    ));
    if entries.is_empty() {
        rows.push(anchored(
            state,
            kp,
            "skills-list",
            settings_info_row(
                "No skills found",
                tr("Nothing in .claude, .agents or .lumen for this workspace or your home folder."),
            ),
        ));
        return rows;
    }
    for (index, entry) in entries.iter().take(LISTED).enumerate() {
        let row = entry_row(state, cols, kp, index, entry);
        rows.push(if index == 0 {
            anchored(state, kp, "skills-list", row)
        } else {
            row
        });
    }
    if entries.len() > LISTED {
        rows.push(settings_info_row(
            "More skills",
            format!(
                "+{} · {}",
                entries.len() - LISTED,
                tr("more on the Skills page.")
            ),
        ));
    }
    rows.push(settings_group_marker_desc(
        "Installed from links",
        "Skills installed from bundles, URLs or git, with their source and digest.",
    ));
    let provenance = state.sharing_provenance();
    if provenance.is_empty() {
        rows.push(settings_info_row(
            "No imported skills",
            tr("Skills you install from a link or bundle appear here with provenance."),
        ));
    } else {
        for (index, record) in provenance.iter().take(LISTED).enumerate() {
            let digest = record.digest.chars().take(12).collect::<String>();
            let freshness = if record.commit.is_empty() {
                if record.etag.is_empty() {
                    format!("digest {digest}")
                } else {
                    format!("digest {digest} · {}", record.etag)
                }
            } else {
                format!("digest {digest} · commit {}", record.commit)
            };
            let detail = format!(
                "{} · {} · {}",
                record.source_kind, record.source_url, freshness
            );
            let row = settings_info_row(&record.name, detail);
            rows.push(if index == 0 {
                anchored(state, kp, "skills-provenance", row)
            } else {
                row
            });
        }
    }
    rows
}
