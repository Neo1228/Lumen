//! Accounts section of the Chat & agent pane: provider profiles (API key sets, base URLs,
//! default models) with a switcher, inline editing and the last rate-limit/quota note.

use crate::state::i18n::Arg;
use crate::state::{AccountRow, CliAccountRow, CliKind, SettingsField};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, status_word, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, list_entry_row, settings_action_row, settings_group_marker_desc,
    settings_info_row, settings_select_row, settings_switch_row,
};
use crate::view::text::{fit_text, short_time_ago, text_width_px};
use crate::view::theme::{FS_BODY, RADIUS_MD};
use crate::view::theme::{FS_LABEL, FS_SMALL, control_border, dim, fg_body, green};
use crate::view::widgets::{fixed_label, small_button};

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
    let name = profile.name.clone();
    let mut trailing = vec![if profile.active {
        status_word("settings.active", green(), 48.0)
    } else {
        status_word("", dim(), 48.0)
    }];
    if profile.active {
        trailing.push(row().size(Size::Fixed(44.0), Size::Fixed(24.0)));
    } else {
        trailing.push(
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
    }
    trailing.push(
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
    );
    let remove = remove_label(
        state,
        &crate::state::Confirm::AccountRemove(profile.id.clone()),
    );
    let remove_w = fitted_button_w(&remove, 58.0);
    trailing.push(
        small_button(
            state,
            &remove,
            &format!("{kp}settings.account.remove.{}", profile.id),
            remove_w,
        )
        .label(tr_args(
            "settings.remove_account_profile_name",
            &[("name", Arg::Str(&profile.name))],
        ))
        .on_press(move |s: &mut State| s.accounts_remove(&id_remove)),
    );
    list_entry_row(
        cols.content_w,
        ROW_H,
        40.0,
        move |budget| {
            col()
                .size(Size::Grow(1.0), Size::Fixed(40.0))
                .justify(Justify::Center)
                .gap(2.0)
                .child(
                    El::text(fit_text(&name, 13.0, budget, false), FS_BODY, fg_body())
                        .size(Size::Grow(1.0), Size::Fixed(18.0)),
                )
                .child(
                    El::text(fit_text(&detail, FS_LABEL, budget, false), FS_LABEL, dim())
                        .size(Size::Grow(1.0), Size::Fixed(17.0)),
                )
        },
        trailing,
    )
}

/// Remove reads "Press again to confirm" once armed: it deletes keys or a sign-in folder.
fn remove_label(state: &State, confirm: &crate::state::Confirm) -> String {
    if state.settings_ui().confirm_armed(confirm) {
        tr("settings.press_again_to_confirm")
    } else {
        tr("settings.remove")
    }
}

/// Width of a small button that fits its translated label.
fn fitted_button_w(label: &str, min: f32) -> f32 {
    (text_width_px(label, FS_SMALL, true) + 18.0)
        .ceil()
        .max(min)
}

fn cli_account_row(
    state: &State,
    kp: &str,
    cols: SettingsCols,
    kind: CliKind,
    account: &CliAccountRow,
) -> El {
    let detail = if account.pending {
        tr("settings_a.accounts.cli_detail_pending")
    } else if account.signed_in && !account.email.is_empty() {
        tr_args(
            "settings_a.accounts.cli_detail_email",
            &[("email", Arg::Str(&account.email))],
        )
    } else if account.signed_in {
        tr("settings_a.account_signin.signed_in")
    } else {
        tr("settings_a.accounts.cli_detail_none")
    };
    let name = account.name.clone();
    let cli = kind.id();
    let mut trailing = vec![if account.active {
        status_word("settings.active", green(), 48.0)
    } else {
        status_word("", dim(), 48.0)
    }];
    if account.active {
        trailing.push(row().size(Size::Fixed(44.0), Size::Fixed(24.0)));
    } else if account.signed_in {
        let id = account.id.clone();
        trailing.push(
            small_button(
                state,
                &tr("settings.use"),
                &format!("{kp}settings.cli.{cli}.use.{}", account.id),
                44.0,
            )
            .label(tr_args(
                "settings.use_account_profile_name",
                &[("name", Arg::Str(&account.name))],
            ))
            .on_press(move |s: &mut State| s.cli_account_select(kind, Some(&id))),
        );
    }
    if !account.signed_in {
        let id = account.id.clone();
        let label = tr("settings_a.accounts.cli_sign_in");
        let width = fitted_button_w(&label, 56.0);
        trailing.push(
            small_button(
                state,
                &label,
                &format!("{kp}settings.cli.{cli}.sign_in.{}", account.id),
                width,
            )
            .label(tr_args(
                "settings_a.accounts.cli_sign_in_label",
                &[("name", Arg::Str(&account.name))],
            ))
            .on_press(move |s: &mut State| {
                s.cli_account_sign_in(kind, &id);
            }),
        );
    }
    let id = account.id.clone();
    let remove = remove_label(
        state,
        &crate::state::Confirm::CliAccountRemove(format!("{cli}/{}", account.id)),
    );
    let remove_w = fitted_button_w(&remove, 58.0);
    trailing.push(
        small_button(
            state,
            &remove,
            &format!("{kp}settings.cli.{cli}.remove.{}", account.id),
            remove_w,
        )
        .label(tr_args(
            "settings.remove_account_profile_name",
            &[("name", Arg::Str(&account.name))],
        ))
        .on_press(move |s: &mut State| s.cli_account_remove(kind, &id)),
    );
    cli_entry_row(cols, name, detail, trailing)
}

fn cli_entry_row(cols: SettingsCols, name: String, detail: String, trailing: Vec<El>) -> El {
    list_entry_row(
        cols.content_w,
        ROW_H,
        40.0,
        move |budget| {
            col()
                .size(Size::Grow(1.0), Size::Fixed(40.0))
                .justify(Justify::Center)
                .gap(2.0)
                .child(
                    El::text(fit_text(&name, 13.0, budget, false), FS_BODY, fg_body())
                        .size(Size::Grow(1.0), Size::Fixed(18.0)),
                )
                .child(
                    El::text(fit_text(&detail, FS_LABEL, budget, false), FS_LABEL, dim())
                        .size(Size::Grow(1.0), Size::Fixed(17.0)),
                )
        },
        trailing,
    )
}

/// One CLI with managed sign-ins: the Add account row, the system default and each account.
/// CLIs without a per-account login folder have no row here.
fn cli_section(state: &State, kp: &str, cols: SettingsCols, kind: CliKind) -> Vec<El> {
    let cli = kind.id();
    let (title, desc) = match kind {
        CliKind::Claude => (
            "settings_a.providers.claude",
            "settings_a.accounts.cli_claude_desc",
        ),
        CliKind::Codex => (
            "settings_a.accounts.codex_title",
            "settings_a.accounts.cli_codex_desc",
        ),
    };
    let mut out = vec![anchored(
        state,
        kp,
        &format!("accounts-{cli}"),
        settings_action_row(
            cols,
            title,
            desc,
            vec![action_button(
                state,
                kp,
                &format!("account.{cli}.add"),
                "settings_a.accounts.add_account",
                move |s| {
                    s.cli_account_add(kind);
                },
            )],
        ),
    )];
    let default_active = state.cli_accounts_default_active(kind);
    let mut trailing = vec![if default_active {
        status_word("settings.active", green(), 48.0)
    } else {
        status_word("", dim(), 48.0)
    }];
    if default_active {
        trailing.push(row().size(Size::Fixed(44.0), Size::Fixed(24.0)));
    } else {
        trailing.push(
            small_button(
                state,
                &tr("settings.use"),
                &format!("{kp}settings.cli.{cli}.use.default"),
                44.0,
            )
            .label(tr_args(
                "settings.use_account_profile_name",
                &[(
                    "name",
                    Arg::Str(&tr("settings_a.accounts.cli_default_name")),
                )],
            ))
            .on_press(move |s: &mut State| s.cli_account_select(kind, None)),
        );
    }
    out.push(cli_entry_row(
        cols,
        tr("settings_a.accounts.cli_default_name"),
        tr("settings_a.accounts.cli_default_desc"),
        trailing,
    ));
    for account in state.cli_accounts_view(kind) {
        out.push(cli_account_row(state, kp, cols, kind, &account));
    }
    out
}

pub(in crate::view) fn accounts_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let rows = state.accounts_view();
    let active = state.account_active_name();
    let mut out = vec![settings_group_marker_desc(
        "settings.accounts",
        "settings.provider_profiles_and_the_api_keys_and_endpoints_they_use",
    )];
    out.push(anchored(
        state,
        kp,
        "accounts-host",
        settings_action_row(
            cols,
            "settings_a.accounts.this_device",
            "settings_a.accounts.this_device_desc",
            vec![
                row()
                    .key(format!("{kp}settings.accounts.host"))
                    .size(Size::Fixed(96.0), Size::Fixed(28.0))
                    .radius(RADIUS_MD)
                    .fill(crate::view::settings::fields::control_fill())
                    .border(control_border(), 1.0)
                    .center()
                    .child(fixed_label(
                        &tr("settings_a.accounts.this_device"),
                        FS_SMALL,
                        fg_body(),
                        16.0,
                    )),
            ],
        ),
    ));
    out.push(anchored(
        state,
        kp,
        "accounts-auto-switch",
        settings_switch_row(
            state,
            cols,
            "settings_a.accounts.auto_switch_title",
            "settings.after_a_rate_or_usage_limit_move_to_the_next_provider",
            state.pane_prefs().auto_switch_account,
            &format!("{kp}settings.accounts.auto_switch"),
            State::set_auto_switch_account,
        ),
    ));
    let query = state
        .settings_ui()
        .text(SettingsField::AccountSearch)
        .trim()
        .to_lowercase();
    let all_count = rows.len();
    let shown_rows: Vec<AccountRow> = rows
        .iter()
        .filter(|r| {
            query.is_empty()
                || r.name.to_lowercase().contains(&query)
                || r.provider.to_lowercase().contains(&query)
                || r.base_host.to_lowercase().contains(&query)
                || r.default_model.to_lowercase().contains(&query)
                || r.id.to_lowercase().contains(&query)
        })
        .cloned()
        .collect();
    let search_row = row()
        .key(format!("{kp}settings.accounts.search"))
        .size(Size::Fixed(cols.content_w), Size::Fixed(36.0))
        .child(crate::view::settings::fields::search_field(
            state,
            kp,
            SettingsField::AccountSearch,
            "settings_a.accounts.search_placeholder",
            cols.content_w,
            36.0,
        ));
    out.push(anchored(state, kp, "accounts-search", search_row));
    let active_note = tr_args(
        "settings.active_profile_active_switching_applies_its_keys_base_url_and_de",
        &[("active", Arg::Str(&active))],
    );
    // Cycling needs a second profile; the model itself is chosen in the Defaults group.
    out.push(anchored(
        state,
        kp,
        "accounts",
        if all_count > 1 {
            settings_action_row(
                cols,
                "settings.provider_accounts",
                &active_note,
                vec![action_button(
                    state,
                    kp,
                    "account.next",
                    "settings.next_profile",
                    |s| {
                        s.accounts_cycle_profile();
                    },
                )],
            )
        } else {
            settings_info_row("settings.provider_accounts", active_note)
        },
    ));
    for row in &shown_rows {
        out.push(profile_row(state, kp, cols, row));
    }
    if all_count == 0 {
        out.push(settings_info_row(
            "settings.no_profiles_yet",
            tr("settings.use_the_form_below_to_save_an_api_key_set_base_url_and_default_m"),
        ));
    } else if shown_rows.is_empty() {
        out.push(settings_action_row(
            cols,
            "settings_a.accounts.no_matches",
            "",
            vec![action_button(
                state,
                kp,
                "account.search.clear",
                "artifacts.search_clear",
                |s| s.accounts_clear_search(),
            )],
        ));
    }
    for kind in [CliKind::Claude, CliKind::Codex] {
        out.extend(cli_section(state, kp, cols, kind));
    }
    out.push(anchored(
        state,
        kp,
        "accounts-more-providers",
        settings_action_row(
            cols,
            "settings_a.accounts.more_title",
            "settings_a.accounts.more_desc",
            vec![action_button(
                state,
                kp,
                "account.more.add",
                "settings.new_profile",
                |s| {
                    s.accounts_form_clear();
                    s.settings_focus_field(SettingsField::AccountName);
                },
            )],
        ),
    ));
    let field_w = 214.0_f32.min((cols.content_w - 24.0).max(120.0));
    let editing = state
        .accounts_editing()
        .map(|id| tr_args("settings.editing_id", &[("id", Arg::Str(id))]))
        .unwrap_or_else(|| tr("settings.new_profile"));
    let note = state.accounts_note().to_owned();
    out.push(settings_group_marker_desc(
        "settings.account_profile_form",
        "settings.add_or_edit_a_provider_profile",
    ));
    out.push(anchored(
        state,
        kp,
        "accounts-form",
        settings_action_row(
            cols,
            "settings.profile_name",
            &tr_args(
                "settings_a.accounts.editing_note",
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
    let provider = state.accounts_form_provider();
    let choices = [
        ("chat_agents.provider.opengateway", "opengateway"),
        ("chat_agents.provider.openai", "openai"),
        ("chat_agents.provider.anthropic", "anthropic"),
        ("chat_agents.provider.gemini", "gemini"),
        ("chat_agents.provider.ollama", "ollama"),
    ]
    .map(|(label, id)| (label, id, provider == id, id));
    out.push(anchored(
        state,
        kp,
        "accounts-provider",
        settings_select_row(
            state,
            cols,
            "chat_agents.accounts.provider",
            "chat_agents.accounts.provider_desc",
            &choices,
            "account-provider",
            &format!("{kp}settings.accounts.provider."),
            State::accounts_set_form_provider,
        ),
    ));
    out.push(settings_action_row(
        cols,
        "settings.base_url",
        if provider == "opengateway" {
            "settings.opengateway_endpoint_for_this_profile_empty_uses_the_default"
        } else {
            "chat_agents.accounts.base_url_desc"
        },
        vec![text_field(
            state,
            kp,
            SettingsField::AccountBaseUrl,
            "settings.https_v1",
            field_w,
        )],
    ));
    let reveal = if state.settings_ui().keys_revealed() {
        tr("settings.hide_keys")
    } else {
        tr("settings.show_keys")
    };
    out.push(anchored(
        state,
        kp,
        "accounts-keys",
        settings_action_row(
            cols,
            "settings.api_keys",
            "settings.comma_or_newline_separated_keys_only_the_count_is_shown_after_sa",
            vec![
                text_field(
                    state,
                    kp,
                    SettingsField::AccountKeys,
                    "settings.key_one_key_two",
                    field_w,
                ),
                action_button(
                    state,
                    kp,
                    "accounts.keys.reveal",
                    &reveal,
                    |s: &mut State| {
                        s.settings_toggle_keys();
                    },
                ),
            ],
        ),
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
            "settings_a.accounts.profile_file_desc",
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
