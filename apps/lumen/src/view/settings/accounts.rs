//! Accounts section of the Chat & agent pane: provider profiles (API key sets, base URLs,
//! default models) with a switcher, inline editing and the last rate-limit/quota note.

use crate::state::{AccountRow, PickerKind, SettingsField};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, status_word, text_field};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_info_row,
};
use crate::view::text::{fit_text, short_time_ago};
use crate::view::theme::{FS_LABEL, dim, fg_body, green};
use crate::view::widgets::small_button;

const ROW_H: f32 = 48.0;

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn profile_row(state: &State, kp: &str, cols: SettingsCols, profile: &AccountRow) -> El {
    let id_use = profile.id.clone();
    let id_edit = profile.id.clone();
    let id_remove = profile.id.clone();
    let detail = format!(
        "{} · {} · {} key{} · {}",
        profile.provider,
        profile.base_host,
        profile.keys,
        if profile.keys == 1 { "" } else { "s" },
        profile.default_model
    );
    let name_budget = (cols.content_w - 236.0).max(80.0);
    let mut el = row_el()
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(40.0))
                .justify(Justify::Center)
                .gap(2.0)
                .child(
                    El::text(
                        fit_text(&profile.name, 13.0, name_budget, false),
                        13.0,
                        fg_body(),
                    )
                    .size(Size::Fixed(name_budget), Size::Fixed(18.0)),
                )
                .child(
                    El::text(
                        fit_text(&detail, FS_LABEL, name_budget, false),
                        FS_LABEL,
                        dim(),
                    )
                    .size(Size::Fixed(name_budget), Size::Fixed(16.0)),
                ),
        )
        .child(if profile.active {
            status_word("active", green(), 48.0)
        } else {
            status_word("", dim(), 48.0)
        });
    if !profile.active {
        el = el.child(
            small_button(
                state,
                "Use",
                &format!("{kp}settings.account.use.{}", profile.id),
                44.0,
            )
            .label(format!("Use account profile {}", profile.name))
            .on_press(move |s: &mut State| s.accounts_select(&id_use)),
        );
    } else {
        el = el.child(row().size(Size::Fixed(44.0), Size::Fixed(24.0)));
    }
    el.child(
        small_button(
            state,
            "Edit",
            &format!("{kp}settings.account.edit.{}", profile.id),
            44.0,
        )
        .label(format!("Edit account profile {}", profile.name))
        .on_press(move |s: &mut State| s.accounts_edit_profile(&id_edit)),
    )
    .child(
        small_button(
            state,
            "Remove",
            &format!("{kp}settings.account.remove.{}", profile.id),
            58.0,
        )
        .label(format!("Remove account profile {}", profile.name))
        .on_press(move |s: &mut State| s.accounts_remove(&id_remove)),
    )
}

fn row_el() -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .align(Align::Center)
        .gap(6.0)
        .padding(Edges::xy(20.0, 0.0))
}

pub(in crate::view) fn accounts_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let rows = state.accounts_view();
    let active = state.account_active_name();
    let mut out = vec![settings_group_marker("Accounts")];
    let switch_controls = vec![
        action_button(state, kp, "account.next", "Next profile", |s| {
            s.accounts_cycle_profile();
        }),
        action_button(state, kp, "account.models", "Model picker", |s| {
            s.set_picker(PickerKind::Models);
        }),
    ];
    out.push(anchored(
        state,
        kp,
        "accounts",
        settings_action_row(
            cols,
            "Provider accounts",
            &format!(
                "Active profile: {active}. Switching applies its keys, base URL and default model through the provider config.",
            ),
            switch_controls,
        ),
    ));
    for row in &rows {
        out.push(profile_row(state, kp, cols, row));
    }
    if rows.is_empty() {
        out.push(settings_info_row(
            "No profiles yet",
            "Use the form below to save an API key set, base URL and default model.".to_owned(),
        ));
    }
    let field_w = 214.0_f32.min((cols.content_w - 24.0).max(120.0));
    let editing = state
        .accounts_editing()
        .map(|id| format!("Editing {id}"))
        .unwrap_or_else(|| "New profile".to_owned());
    let note = state.accounts_note().to_owned();
    out.push(settings_group_marker("Account profile form"));
    out.push(anchored(
        state,
        kp,
        "accounts-form",
        settings_action_row(
            cols,
            "Profile name",
            &format!("{editing}. Keys are stored only in the private provider config file."),
            vec![text_field(
                state,
                kp,
                SettingsField::AccountName,
                "Work",
                field_w,
            )],
        ),
    ));
    out.push(settings_action_row(
        cols,
        "Base URL",
        "OpenGateway endpoint for this profile; empty uses the default.",
        vec![text_field(
            state,
            kp,
            SettingsField::AccountBaseUrl,
            "https://…/v1",
            field_w,
        )],
    ));
    out.push(settings_action_row(
        cols,
        "API keys",
        "Comma or newline separated keys. Only the count is shown after saving.",
        vec![text_field(
            state,
            kp,
            SettingsField::AccountKeys,
            "key-one, key-two",
            field_w,
        )],
    ));
    out.push(settings_action_row(
        cols,
        "Default model",
        "Model id selected when this profile is chosen.",
        vec![text_field(
            state,
            kp,
            SettingsField::AccountModel,
            "vendor/model",
            field_w,
        )],
    ));
    out.push(settings_action_row(
        cols,
        "Models",
        "Optional `id=Name` entries, comma or newline separated.",
        vec![text_field(
            state,
            kp,
            SettingsField::AccountModels,
            "vendor/model=Label",
            field_w,
        )],
    ));
    out.push(settings_action_row(
        cols,
        "Save profile",
        &if note.is_empty() {
            "Press Enter in a field or use Save.".to_owned()
        } else {
            note
        },
        vec![
            action_button(state, kp, "account.save", "Save profile", |s| {
                s.accounts_save_form();
            }),
            action_button(state, kp, "account.clear", "New blank", |s| {
                s.accounts_form_clear();
            }),
        ],
    ));
    let path = state.accounts_path_note();
    out.push(settings_info_row(
        "Profile file",
        format!("{path} (owner-only permissions; never inside sessions.json)"),
    ));
    let limit_text = match state.accounts_limit_note() {
        Some(note) => {
            let age = short_time_ago(note.since, now_secs());
            format!(
                "{} · session \"{}\" · {age}. Gateway adapters do not expose response headers, so the figure comes from the provider's failure text.",
                note.text,
                fit_text(&note.session, FS_LABEL, 160.0, false)
            )
        }
        None => {
            "No rate-limit or quota event in the sessions. The gateway adapters do not expose response headers, so header figures appear only when a provider reports them.".to_owned()
        }
    };
    out.push(settings_info_row("Rate limit & quota", limit_text));
    out
}
