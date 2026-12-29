//! Quick commands pane: saved terminal snippets. Each can be typed into the terminal from here,
//! from the terminal header menu or from the palette.

use crate::state::SettingsField;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, named_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
    settings_switch_row,
};

pub(in crate::view) fn quick_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let field_w = if cols.stacked {
        (cols.content_w - 8.0 - 56.0).max(80.0)
    } else {
        214.0 + 40.0
    };
    let commands = state.quick_commands();
    let mut rows = vec![settings_group_marker_desc(
        "Saved commands",
        "Terminal snippets you can type into a pane in one press.",
    )];
    if commands.is_empty() {
        rows.push(anchored(
            state,
            kp,
            "quick-list",
            settings_info_row(
                "No saved commands",
                "Add one below to type it into the terminal in one press.".to_owned(),
            ),
        ));
    }
    for (index, saved) in commands.iter().enumerate() {
        let kind = if saved.is_agent_prompt() {
            format!(
                "{} · {}",
                if saved.agent.is_empty() {
                    tr("Agent")
                } else {
                    saved.agent.clone()
                },
                tr(if saved.new_tab {
                    "New tab"
                } else {
                    "Current terminal"
                })
            )
        } else {
            format!(
                "{} · {}",
                tr(saved.scope.label()),
                tr(if saved.new_tab {
                    "New tab"
                } else {
                    "Current terminal"
                })
            )
        };
        let detail = format!(
            "{} · {}{}",
            saved.command.lines().next().unwrap_or_default(),
            kind,
            if saved.enter { "  ⏎" } else { "" }
        );
        let row = settings_action_row(
            cols,
            &saved.label,
            &detail,
            vec![
                named_button(
                    state,
                    kp,
                    &format!("quick.run.{index}"),
                    "Run",
                    format!("{} {}", tr("Run"), saved.label),
                    move |s| s.settings_quick_run(index),
                ),
                named_button(
                    state,
                    kp,
                    &format!("quick.remove.{index}"),
                    "Remove",
                    format!("{} {}", tr("Remove"), saved.label),
                    move |s| s.remove_quick_command(index),
                ),
            ],
        );
        rows.push(if index == 0 {
            anchored(state, kp, "quick-list", row)
        } else {
            row
        });
    }
    // The form stays closed until asked for: adding a command is rare, running one is not.
    let open = state.settings_disclosed("quick-form");
    let toggle = action_button(state, kp, "quick.new", "settings.add", |s| {
        s.settings_toggle_disclosure("quick-form");
    })
    .access(lumen_framework::AccessInfo::default().with_expanded(open));
    rows.push(anchored(
        state,
        kp,
        "quick-add",
        settings_action_row(
            cols,
            "Add quick command",
            "Save a label, command and Enter behavior for a new snippet.",
            vec![toggle],
        ),
    ));
    if !open {
        return rows;
    }
    rows.push(settings_action_row(
        cols,
        "Label",
        "Shown in the list and the menu. Empty uses the command.",
        vec![text_field(
            state,
            kp,
            SettingsField::QuickLabel,
            "Run tests",
            field_w,
        )],
    ));
    rows.push(settings_action_row(
        cols,
        "Shell command",
        "One line, typed into the active terminal.",
        vec![text_field(
            state,
            kp,
            SettingsField::QuickCommand,
            "cargo test",
            field_w,
        )],
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "Press Enter after typing",
        "Run the command at once instead of leaving it on the prompt.",
        state.settings_quick_enter(),
        &format!("{kp}settings.quick.enter"),
        |s, _| s.settings_quick_toggle_enter(),
    ));
    rows.push(settings_action_row(
        cols,
        "Save command",
        "Adds it to the list above.",
        vec![action_button(state, kp, "quick.add", "Add", |s| {
            s.settings_quick_add();
        })],
    ));
    rows
}
