//! MCP servers pane: the user's servers with add, edit, enable and remove, the add/edit form, and
//! the trust state of the servers the workspace brings.

use crate::state::{Confirm, McpEntry, McpTransport, SettingsField, WorkspaceMcpTrust};
use crate::view::prelude::*;
use crate::view::settings::fields::{
    action_button, danger_button, muted_line, named_button, status_word, text_field,
};
use crate::view::settings::i18n::{count, lang, tr};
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
        McpTransport::Stdio => format!(
            "{} · {}",
            entry.target,
            count(entry.arg_count, "arg", "args", "개 인자")
        ),
    };
    let armed = state
        .settings_ui()
        .confirm_armed(&Confirm::McpRemove(name.clone()));
    let id = &entry.name;
    let enable = !entry.enabled;
    let toggle_label = if entry.enabled { "Disable" } else { "Enable" };
    let remove_el = danger_button(
        state,
        kp,
        &format!("mcp.remove.{id}"),
        "Remove",
        armed,
        move |s| {
            s.mcp_remove(&remove_name);
        },
    )
    .label(format!("Remove MCP server {}", entry.name));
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
            status_word("enabled", green(), 56.0)
        } else {
            status_word("disabled", dim(), 56.0)
        })
        .child(named_button(
            state,
            kp,
            &format!("mcp.edit.{id}"),
            "Edit",
            format!("Edit MCP server {}", entry.name),
            move |s| s.mcp_form_open(Some(&edit_name)),
        ))
        .child(named_button(
            state,
            kp,
            &format!("mcp.toggle.{id}"),
            toggle_label,
            format!("{toggle_label} MCP server {}", entry.name),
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
        "Edit MCP server"
    } else {
        "Add MCP server"
    };
    let mut rows = vec![
        settings_group_marker(heading),
        field_row(
            state,
            kp,
            cols,
            "Name",
            "How the server appears in tool names.",
            SettingsField::McpName,
            "files",
        ),
        field_row(
            state,
            kp,
            cols,
            "Command or URL",
            "A program to run or an https:// address.",
            SettingsField::McpTarget,
            "npx or https://…",
        ),
        field_row(
            state,
            kp,
            cols,
            "Arguments",
            "Space-separated; quote ones with spaces.",
            SettingsField::McpArgs,
            "-y @scope/server",
        ),
        field_row(
            state,
            kp,
            cols,
            "Environment or headers",
            "KEY=VALUE pairs (headers for a URL).",
            SettingsField::McpExtra,
            "TOKEN=…",
        ),
    ];
    let note = ui.form_error().map_or_else(
        || tr("Saved to your mcp.json; used on the next tool call.").into_owned(),
        str::to_owned,
    );
    rows.push(settings_action_row(
        cols,
        if form.editing.is_some() {
            "Save changes"
        } else {
            "Add server"
        },
        &note,
        vec![
            action_button(state, kp, "mcp.form.save", "Save", |s| s.mcp_form_submit()),
            action_button(state, kp, "mcp.form.cancel", "Cancel", |s| {
                s.mcp_form_close()
            }),
        ],
    ));
    rows
}

pub(super) fn mcp_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let ui = state.settings_ui().mcp();
    let enabled = ui.entries().iter().filter(|entry| entry.enabled).count();
    let summary = match lang() {
        crate::state::Language::En => {
            format!("{} configured · {enabled} enabled", ui.entries().len())
        }
        crate::state::Language::Ko => {
            format!("{}개 설정됨 · {enabled}개 사용 중", ui.entries().len())
        }
    };
    let mut rows = vec![
        settings_group_marker("Servers"),
        anchored(
            state,
            kp,
            "mcp-servers",
            settings_info_row("MCP servers", summary),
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
            tr("No MCP servers configured").into_owned(),
            cols.content_w - 32.0,
        ));
    }
    rows.push(anchored(
        state,
        kp,
        "mcp-add",
        settings_action_row(
            cols,
            "Add MCP server",
            "Run a local command or connect to a URL.",
            vec![action_button(state, kp, "mcp.add", "Add", |s| {
                s.mcp_form_open(None)
            })],
        ),
    ));
    rows.extend(form_rows(state, kp, cols));
    rows.push(settings_group_marker("Workspace MCP servers"));
    let names = ui.workspace_servers();
    let (status, buttons) = match ui.trust() {
        WorkspaceMcpTrust::NoFile => (tr("No mcp.json in this workspace").into_owned(), Vec::new()),
        WorkspaceMcpTrust::Trusted => (
            format!("{} · {}", tr("Trusted"), names.join(", ")),
            vec![action_button(state, kp, "mcp.untrust", "Untrust", |s| {
                s.mcp_untrust_workspace();
            })],
        ),
        WorkspaceMcpTrust::Pending { changed } => (
            format!(
                "{} · {}",
                tr(if changed {
                    "Changed since trusted"
                } else {
                    "Pending approval"
                }),
                names.join(", ")
            ),
            vec![action_button(state, kp, "mcp.trust", "Trust", |s| {
                s.mcp_trust_workspace()
            })],
        ),
    };
    rows.push(anchored(
        state,
        kp,
        "mcp-workspace",
        settings_action_row(
            cols,
            "Workspace MCP servers",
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
