//! Skills pane: every skill and custom command found for this workspace, each switched on or off,
//! and the shortcut to the Skills page.

use crate::state::{SkillEntry, SkillKind};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, named_button};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_info_row,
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
    // The Skills page shows the whole description; the list keeps the first 160 characters.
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
    let (enabled, total) = state.skills_count_enabled();
    let entries = state.skills_all();
    let mut rows = vec![
        settings_group_marker("Skills and commands"),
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
                vec![
                    action_button(state, kp, "skills.refresh", "Refresh", |s| {
                        s.refresh_skills();
                    }),
                    action_button(state, kp, "skills.open", "Open", |s| {
                        s.open_skills_page();
                    }),
                ],
            ),
        ),
    ];
    if entries.is_empty() {
        rows.push(anchored(
            state,
            kp,
            "skills-list",
            settings_info_row(
                "No skills found",
                "Nothing in .claude, .agents or .lumen for this workspace or your home folder."
                    .to_owned(),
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
    rows
}
