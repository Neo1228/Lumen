//! MCP servers pane: the user's servers with add, edit, enable and remove, the add/edit form, and
//! the trust state of the servers the workspace brings.

use crate::state::i18n::Arg;
use crate::state::{Confirm, McpEntry, McpTransport, SettingsField, WorkspaceMcpTrust};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{
    action_button, danger_button, muted_line, named_button, status_word, text_field,
};
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_info_row,
};
use crate::view::text::fit_text;
use crate::view::theme::{FS_LABEL, dim, fg_body, green, yellow};

fn list_row() -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(44.0))
        .align(Align::Center)
        .gap(6.0)
        .padding(Edges::xy(20.0, 0.0))
}

fn entry_row(state: &State, kp: &str, cols: SettingsCols, entry: &McpEntry) -> El {
    let name = entry.name.clone();
    let (toggle_name, remove_name, edit_name) = (name.clone(), name.clone(), name.clone());
    let detail = match entry.transport {
        McpTransport::Http => entry.target.clone(),
        McpTransport::Stdio if entry.arg_count == 0 => entry.target.clone(),
        McpTransport::Stdio => tr_args(
            "settings.target_n_plural_one_arg_other_args",
            &[
                ("target", Arg::Str(&entry.target)),
                ("n", Arg::Usize(entry.arg_count)),
            ],
        ),
    };
    let armed = state
        .settings_ui()
        .confirm_armed(&Confirm::McpRemove(name.clone()));
    let id = &entry.name;
    let enable = !entry.enabled;
    let toggle_label = if entry.enabled {
        "settings.disable"
    } else {
        "settings.enable"
    };
    let remove_el = danger_button(
        state,
        kp,
        &format!("mcp.remove.{id}"),
        "settings.remove",
        armed,
        move |s| {
            s.mcp_remove(&remove_name);
        },
    )
    .label(tr_args(
        "settings.remove_mcp_server_name",
        &[("name", Arg::Str(&entry.name))],
    ));
    let fixed = 64.0 + 52.0 + 64.0 + 18.0;
    list_row()
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(38.0))
                .justify(Justify::Center)
                .child(
                    El::text(
                        fit_text(
                            &entry.name,
                            TITLE_FS_PX,
                            (cols.content_w - fixed - 70.0).max(40.0),
                            false,
                        ),
                        TITLE_FS_PX,
                        fg_body(),
                    )
                    .size(Size::Grow(1.0), Size::Fixed(TITLE_LINE_H_PX)),
                )
                .child(
                    El::text(
                        fit_text(
                            &detail,
                            FS_LABEL,
                            (cols.content_w - fixed - 70.0).max(40.0),
                            false,
                        ),
                        FS_LABEL,
                        dim(),
                    )
                    .size(Size::Grow(1.0), Size::Fixed(DESC_LINE_H_PX)),
                ),
        )
        .child(if entry.enabled {
            status_word("settings.enabled", green(), 56.0)
        } else {
            status_word("settings.disabled", dim(), 56.0)
        })
        .child(named_button(
            state,
            kp,
            &format!("mcp.edit.{id}"),
            "settings.edit",
            tr_args(
                "settings.edit_mcp_server_name",
                &[("name", Arg::Str(&entry.name))],
            ),
            move |s| s.mcp_form_open(Some(&edit_name)),
        ))
        .child(named_button(
            state,
            kp,
            &format!("mcp.toggle.{id}"),
            toggle_label,
            tr_args(
                "settings.action_mcp_server_name",
                &[
                    ("action", Arg::Str(&tr(toggle_label))),
                    ("name", Arg::Str(&entry.name)),
                ],
            ),
            move |s| s.mcp_set_enabled(&toggle_name, enable),
        ))
        .child(remove_el)
}

fn field_row(
    state: &State,
    kp: &str,
    cols: SettingsCols,
    title: &str,
    description: &str,
    field: SettingsField,
    placeholder: &str,
) -> El {
    let width = if cols.stacked {
        (cols.content_w - 8.0).max(120.0)
    } else {
        232.0
    };
    settings_action_row(
        cols,
        title,
        description,
        vec![text_field(state, kp, field, placeholder, width)],
    )
}

fn form_rows(state: &State, kp: &str, cols: SettingsCols) -> Vec<El> {
    let ui = state.settings_ui().mcp();
    let Some(form) = ui.form() else {
        return Vec::new();
    };
    let heading = if form.editing.is_some() {
        "settings.edit_mcp_server"
    } else {
        "settings.add_mcp_server"
    };
    let mut rows = vec![
        settings_group_marker(heading),
        field_row(
            state,
            kp,
            cols,
            "settings.name",
            "settings.how_the_server_appears_in_tool_names",
            SettingsField::McpName,
            "settings.files",
        ),
        field_row(
            state,
            kp,
            cols,
            "settings.command_or_url",
            "settings.a_program_to_run_or_an_https_address",
            SettingsField::McpTarget,
            "settings.npx_or_https",
        ),
        field_row(
            state,
            kp,
            cols,
            "settings.arguments",
            "settings.space_separated_quote_ones_with_spaces",
            SettingsField::McpArgs,
            "settings.y_scope_server",
        ),
        field_row(
            state,
            kp,
            cols,
            "settings.environment_or_headers",
            "settings.key_value_pairs_headers_for_a_url",
            SettingsField::McpExtra,
            "settings.token",
        ),
    ];
    let note = ui.form_error().map_or_else(
        || tr("settings.saved_to_your_mcp_json_used_on_the_next_tool_call").to_string(),
        str::to_owned,
    );
    rows.push(settings_action_row(
        cols,
        if form.editing.is_some() {
            "settings.save_changes"
        } else {
            "settings.add_server"
        },
        &note,
        vec![
            action_button(state, kp, "mcp.form.save", "settings.save", |s| {
                s.mcp_form_submit()
            }),
            action_button(state, kp, "mcp.form.cancel", "settings.cancel", |s| {
                s.mcp_form_close()
            }),
        ],
    ));
    rows
}

pub(super) fn mcp_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let ui = state.settings_ui().mcp();
    let enabled = ui.entries().iter().filter(|entry| entry.enabled).count();
    let summary = tr_args(
        "settings.configured_configured_enabled_enabled",
        &[
            ("configured", Arg::Usize(ui.entries().len())),
            ("enabled", Arg::Usize(enabled)),
        ],
    );
    let mut rows = vec![
        settings_group_marker("settings.servers"),
        anchored(
            state,
            kp,
            "mcp-servers",
            settings_info_row("settings.mcp_servers", summary),
        ),
    ];
    if let Some(error) = ui.file_error() {
        rows.push(muted_line(error.to_owned(), cols.content_w - 32.0));
    }
    for entry in ui.entries() {
        rows.push(entry_row(state, kp, cols, entry));
    }
    if ui.entries().is_empty() && ui.file_error().is_none() {
        rows.push(muted_line(
            tr("settings.no_mcp_servers_configured").to_string(),
            cols.content_w - 32.0,
        ));
    }
    rows.push(anchored(
        state,
        kp,
        "mcp-add",
        settings_action_row(
            cols,
            "settings.add_mcp_server",
            "settings.run_a_local_command_or_connect_to_a_url",
            vec![action_button(state, kp, "mcp.add", "settings.add", |s| {
                s.mcp_form_open(None)
            })],
        ),
    ));
    rows.extend(form_rows(state, kp, cols));
    rows.push(settings_group_marker("settings.workspace_mcp_servers"));
    let names = ui.workspace_servers();
    let (status, buttons) = match ui.trust() {
        WorkspaceMcpTrust::NoFile => (
            tr("settings.no_mcp_json_in_this_workspace").to_string(),
            Vec::new(),
        ),
        WorkspaceMcpTrust::Trusted => (
            format!("{} · {}", tr("settings.trusted"), names.join(", ")),
            vec![action_button(
                state,
                kp,
                "mcp.untrust",
                "settings.untrust",
                |s| {
                    s.mcp_untrust_workspace();
                },
            )],
        ),
        WorkspaceMcpTrust::Pending { changed } => (
            format!(
                "{} · {}",
                tr(if changed {
                    "settings.changed_since_trusted"
                } else {
                    "settings.pending_approval"
                }),
                names.join(", ")
            ),
            vec![action_button(
                state,
                kp,
                "mcp.trust",
                "settings.trust",
                |s| s.mcp_trust_workspace(),
            )],
        ),
    };
    rows.push(anchored(
        state,
        kp,
        "mcp-workspace",
        settings_action_row(
            cols,
            "settings.workspace_mcp_servers",
            &fit_text(&status, FS_LABEL, (cols.content_w - 130.0).max(80.0), false),
            buttons,
        ),
    ));
    if let Some(warning) = ui.warnings().first() {
        rows.push(
            El::text(
                fit_text(warning, FS_LABEL, (cols.content_w - 32.0).max(80.0), false),
                FS_LABEL,
                yellow(),
            )
            .size(Size::Grow(1.0), Size::Fixed(44.0))
            .padding(Edges::xy(20.0, 0.0)),
        );
    }
    rows
}
