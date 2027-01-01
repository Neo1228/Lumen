//! Skills pane: share skills with an unlisted link, and every skill and command found for
//! this workspace, each switched on or off.

use crate::view::prelude::*;
use crate::view::settings::fields::action_button;
use crate::view::settings::how_to::how_to_row;
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
    settings_switch_row,
};

/// Most entries listed; the Skills page lists the rest.
const LISTED: usize = 30;

/// The permission for commands to publish skill links.
pub(super) fn allow_publish_row(state: &State, cols: SettingsCols, kp: &str) -> El {
    anchored(
        state,
        kp,
        "share-allow",
        settings_switch_row(
            state,
            cols,
            "Let agents and the Lumen CLI publish skill links",
            "A command may then publish a skill by name. It starts switched off: a skill folder can hold scripts, settings or secrets.",
            state.pane_prefs().share_allow_publish,
            &format!("{kp}settings.share.allow_publish"),
            State::set_share_allow_publish,
        ),
    )
}

/// The numbered steps of publishing a skill bundle.
pub(super) fn share_how_to(card_w: f32) -> El {
    how_to_row(
        &[
            (
                "Select one or more skills",
                "In Skills, press Share skills and tick what should go behind one link.",
            ),
            (
                "Review and publish",
                "Look through the files, above all scripts and programs. A published bundle cannot be changed.",
            ),
            (
                "Copy the unlisted link",
                "Whoever has the link can read the skills and install any of them. No account is needed.",
            ),
            (
                "Manage or revoke links",
                "The link stops working. Copies that someone already installed stay with them.",
            ),
        ],
        card_w,
    )
}

/// The skills section: the Skills page, its sidebar button, installing from a link, and what
/// was installed that way.
pub(super) fn skills_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let (enabled, total) = state.skills_count_enabled();
    let mut rows: Vec<El> = vec![
        settings_group_marker_desc(
            "Installed from links",
            "Skills installed from bundles, URLs or git, with their source and digest.",
        ),
        anchored(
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
                vec![action_button(state, kp, "skills.open", "Open", |s| {
                    s.open_skills_page();
                })],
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
        anchored(
            state,
            kp,
            "share-show-skills",
            settings_switch_row(
                state,
                cols,
                "Show Skills button",
                "Show the Skills shortcut in the sidebar.",
                prefs.show_skills_button,
                &format!("{kp}settings.share.show_skills_button"),
                State::set_show_skills_button,
            ),
        ),
    ];
    let waiting = state.skills_held_count();
    if waiting > 0 {
        rows.push(anchored(
            state,
            kp,
            "skills-changed",
            settings_action_row(
                cols,
                &crate::view::i18n::tr("sidebar_home.pins.settings_title"),
                &crate::view::i18n::tr_args(
                    "sidebar_home.pins.settings_desc",
                    &[("n", lumen_i18n::Arg::Usize(waiting))],
                ),
                vec![action_button(state, kp, "skills.changed", "Open", |s| {
                    s.open_skills_page();
                })],
            ),
        ));
    }
    let provenance = state.sharing_provenance();
    if provenance.is_empty() {
        rows.push(anchored(
            state,
            kp,
            "skills-list",
            settings_info_row(
                "No imported skills",
                tr("Skills you install from a link or bundle appear here with provenance."),
            ),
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
                crate::view::i18n::tr_args(
                    "korean.settings.digest_commit",
                    &[
                        ("digest", lumen_i18n::Arg::Str(&digest)),
                        ("commit", lumen_i18n::Arg::Str(&record.commit)),
                    ],
                )
            };
            let detail = format!(
                "{} · {} · {}",
                record.source_kind, record.source_url, freshness
            );
            let row = settings_info_row(&record.name, detail);
            rows.push(if index == 0 {
                anchored(state, kp, "skills-list", row)
            } else {
                row
            });
        }
    }
    rows
}
