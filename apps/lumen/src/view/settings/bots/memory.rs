//! Memory and work item rows.

use super::*;
use crate::view::settings::fields::BUTTON_H;
use crate::view::widgets::controls::ConfirmButton;

pub(super) fn memory_rows(state: &State, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    let facts = state.bots_memory_facts();
    let mut rows = vec![settings_group_marker_desc(
        "Memory",
        "What the bot knows. Added to every run.",
    )];
    if facts.is_empty() {
        rows.push(settings_info_row(
            "Nothing remembered yet",
            tr("Add a fact below, or let the bot add its own."),
        ));
    }
    for fact in facts {
        let anchor = fact.anchor.clone();
        rows.push(settings_action_row(
            cols,
            &fact.text,
            "",
            vec![
                ConfirmButton {
                    key: &format!("{kp}settings.bots.forget.{}", fact.anchor),
                    label: &tr("Forget"),
                    confirm: &tr("session.undo.confirm_again"),
                    armed: state
                        .settings_ui()
                        .confirm_armed(&crate::state::Confirm::MemoryForget(anchor.clone())),
                    height: BUTTON_H,
                }
                .build_named(
                    state,
                    &format!("{} {}", tr("Forget"), fact.text),
                    move |s| {
                        if s.settings_confirm(crate::state::Confirm::MemoryForget(anchor.clone())) {
                            s.bots_memory_forget(&anchor);
                        }
                    },
                ),
            ],
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Add a fact",
        "One short fact. Press Enter to save.",
        vec![text_field(
            state,
            kp,
            SettingsField::BotMemoryAdd,
            "Prefers short answers",
            field_w,
        )],
    ));
    for (index, entry) in state.bots_memory_history().into_iter().take(3).enumerate() {
        let title = tr_args(
            "bots.memory.history_row",
            &[
                ("op", Arg::Str(&entry.op)),
                ("source", Arg::Str(&entry.source)),
            ],
        );
        let detail = if entry.after.is_empty() {
            entry.before.clone()
        } else {
            entry.after.clone()
        };
        rows.push(settings_action_row(
            cols,
            &title,
            &detail,
            vec![named_button(
                state,
                kp,
                &format!("bots.undo.{index}"),
                "Undo",
                format!("{} {}", tr("Undo"), detail),
                move |s| s.bots_memory_undo(&entry),
            )],
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Open memory file",
        &crate::view::i18n::tr("korean.bots.memory_md_in_the_bot_s_folder"),
        vec![
            action_button(state, kp, "bots.memory.tidy", "Remove duplicates", |s| {
                s.bots_memory_tidy()
            }),
            action_button(
                state,
                kp,
                "bots.memory.tidy_model",
                &crate::view::i18n::tr("korean.bots.tidy_with_model"),
                |s| s.bots_memory_tidy_model(),
            ),
            action_button(state, kp, "bots.memory.open", "Open memory file", |s| {
                s.bots_open_file("MEMORY.md")
            }),
        ],
    ));
    rows
}
