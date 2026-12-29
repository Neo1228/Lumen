//! The add and edit form of one server.

use super::*;

pub(super) fn field_row(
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

pub(super) fn form_rows(state: &State, kp: &str, cols: SettingsCols) -> Vec<El> {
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
            action_button(state, kp, "mcp.form.cancel", "settings.cancel", |s| {
                s.mcp_form_close()
            }),
            crate::view::settings::fields::primary_action_button(
                state,
                kp,
                "mcp.form.save",
                "settings.save",
                |s| s.mcp_form_submit(),
            ),
        ],
    ));
    rows
}
