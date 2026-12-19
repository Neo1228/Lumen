//! Accounts section of the Chat & agent pane: provider profiles (API key sets, base URLs,
//! default models) with a switcher, inline editing and the last rate-limit/quota note.

use crate::state::i18n::Arg;
use crate::state::{AccountRow, PickerKind, SettingsField};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, status_word, text_field};
use crate::view::settings::i18n::tr;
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
    let detail = tr_args(
        "settings.provider_host_keys_plural_one_key_other_keys_model",
        &[
            ("provider", Arg::Str(&profile.provider)),
            ("host", Arg::Str(&profile.base_host)),
            ("keys", Arg::Usize(profile.keys)),
            ("model", Arg::Str(&profile.default_model)),
        ],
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
            status_word("settings.active", green(), 48.0)
        } else {
            status_word("", dim(), 48.0)
        });
    if !profile.active {
        el = el.child(
            small_button(
                state,
                &tr("settings.use"),
                &format!("{kp}settings.account.use.{}", profile.id),
                44.0,
            )
            .label(tr_args(
                "settings.use_account_profile_name",
                &[("name", Arg::Str(&profile.name))],
            ))
            .on_press(move |s: &mut State| s.accounts_select(&id_use)),
        );
    } else {
        el = el.child(row().size(Size::Fixed(44.0), Size::Fixed(24.0)));
    }
    el.child(
        small_button(
            state,
            &tr("settings.edit"),
            &format!("{kp}settings.account.edit.{}", profile.id),
            44.0,
        )
        .label(tr_args(
            "settings.edit_account_profile_name",
            &[("name", Arg::Str(&profile.name))],
        ))
        .on_press(move |s: &mut State| s.accounts_edit_profile(&id_edit)),
    )
    .child(
        small_button(
            state,
            &tr("settings.remove"),
            &format!("{kp}settings.account.remove.{}", profile.id),
            58.0,
        )
        .label(tr_args(
            "settings.remove_account_profile_name",
            &[("name", Arg::Str(&profile.name))],
        ))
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
    let mut out = vec![settings_group_marker("settings.accounts")];
    let switch_controls = vec![
        action_button(state, kp, "account.next", "settings.next_profile", |s| {
            s.accounts_cycle_profile();
        }),
        action_button(state, kp, "account.models", "settings.model_picker", |s| {
            s.set_picker(PickerKind::Models);
        }),
    ];
    out.push(anchored(
        state,
        kp,
        "accounts",
        settings_action_row(
            cols,
            "settings.provider_accounts",
            &tr_args(
                "settings.active_profile_active_switching_applies_its_keys_base_url_and_de",
                &[("active", Arg::Str(&active))],
            ),
            switch_controls,
        ),
    ));
    for row in &rows {
        out.push(profile_row(state, kp, cols, row));
    }
    if rows.is_empty() {
        out.push(settings_info_row(
            "settings.no_profiles_yet",
            tr("settings.use_the_form_below_to_save_an_api_key_set_base_url_and_default_m"),
        ));
    }
    let field_w = 214.0_f32.min((cols.content_w - 24.0).max(120.0));
    let editing = state
        .accounts_editing()
        .map(|id| tr_args("settings.editing_id", &[("id", Arg::Str(id))]))
        .unwrap_or_else(|| tr("settings.new_profile"));
    let note = state.accounts_note().to_owned();
    out.push(settings_group_marker("settings.account_profile_form"));
    out.push(anchored(
        state,
        kp,
        "accounts-form",
        settings_action_row(
            cols,
            "settings.profile_name",
            &tr_args(
                "settings.editing_keys_are_stored_only_in_the_private_provider_config_file",
                &[("editing", Arg::Str(&editing))],
            ),
            vec![text_field(
                state,
                kp,
                SettingsField::AccountName,
                "settings.work",
                field_w,
            )],
        ),
    ));
    out.push(settings_action_row(
        cols,
        "settings.base_url",
        "settings.opengateway_endpoint_for_this_profile_empty_uses_the_default",
        vec![text_field(
            state,
            kp,
            SettingsField::AccountBaseUrl,
            "settings.https_v1",
            field_w,
        )],
    ));
    out.push(settings_action_row(
        cols,
        "settings.api_keys",
        "settings.comma_or_newline_separated_keys_only_the_count_is_shown_after_sa",
        vec![text_field(
            state,
            kp,
            SettingsField::AccountKeys,
            "settings.key_one_key_two",
            field_w,
        )],
    ));
    out.push(settings_action_row(
        cols,
        "settings.default_model",
        "settings.model_id_selected_when_this_profile_is_chosen",
        vec![text_field(
            state,
            kp,
            SettingsField::AccountModel,
            "settings.vendor_model",
            field_w,
        )],
    ));
    out.push(settings_action_row(
        cols,
        "settings.models",
        "settings.optional_id_name_entries_comma_or_newline_separated",
        vec![text_field(
            state,
            kp,
            SettingsField::AccountModels,
            "settings.vendor_model_label",
            field_w,
        )],
    ));
    out.push(settings_action_row(
        cols,
        "settings.save_profile",
        &if note.is_empty() {
            tr("settings.press_enter_in_a_field_or_use_save")
        } else {
            note
        },
        vec![
            action_button(state, kp, "account.save", "settings.save_profile", |s| {
                s.accounts_save_form();
            }),
            action_button(state, kp, "account.clear", "settings.new_blank", |s| {
                s.accounts_form_clear();
            }),
        ],
    ));
    let path = state.accounts_path_note();
    out.push(settings_info_row(
        "settings.profile_file",
        tr_args(
            "settings.path_owner_only_permissions_never_inside_sessions_json",
            &[("path", Arg::Str(&path))],
        ),
    ));
    if let Some(header_text) = state.provider_headers_detail() {
        out.push(settings_info_row(
            "settings.provider_response_headers",
            header_text,
        ));
    }
    let limit_text = match state.accounts_limit_note() {
        Some(note) => {
            let age = short_time_ago(note.since, now_secs());
            tr_args(
                "settings.text_session_session_age_the_figure_comes_from_the_provider_s_fa",
                &[
                    ("text", Arg::Str(&note.text)),
                    (
                        "session",
                        Arg::Str(&fit_text(&note.session, FS_LABEL, 160.0, false)),
                    ),
                    ("age", Arg::Str(&age)),
                ],
            )
        }
        None => tr("settings.no_rate_limit_or_quota_event_in_the_sessions_header_figures_from"),
    };
    out.push(settings_info_row("settings.rate_limit_quota", limit_text));
    out
}
