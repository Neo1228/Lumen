//! MCP servers pane: the user's servers with add, edit, enable and remove, the add/edit form, and
//! the trust state of the servers the workspace brings.

use crate::state::i18n::{Arg, relative_time};
use crate::state::{McpAuth, McpEntry, McpTransport, SettingsField, WorkspaceMcpTrust};
use crate::view::i18n::{lang, tr_args};
use crate::view::prelude::*;
use crate::view::settings::fields::{
    action_button, action_button_width, muted_line, named_button, status_word, status_word_width,
    text_field,
};
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, anchored, list_entry_row, settings_action_row, settings_group_marker,
    settings_group_marker_desc,
};
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{ALPHA_FAINT, ALPHA_TINT, FS_XL};
use crate::view::theme::{ALPHA_SOFT, FS_BODY, FS_MD, FS_SMALL, FS_TINY, ICON_XL, RADIUS_MD};
use crate::view::theme::{FS_LABEL, dim, fg_body, fg_text, green, muted, yellow};
use crate::view::widgets::controls::row_overflow;
use lumen_provider::{McpDiffKind, McpToolChange};

fn entry_row(state: &State, kp: &str, cols: SettingsCols, entry: &McpEntry) -> El {
    let toggle_name = entry.name.clone();
    let mut detail = match entry.transport {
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
    if entry.blocked {
        detail = [tr("fixup.admin.not_allowed").to_string(), detail].join(" \u{b7} ");
    }
    let id = &entry.name;
    let enable = !entry.enabled;
    let toggle_label = tr_args(
        "settings.action_mcp_server_name",
        &[
            (
                "action",
                Arg::Str(&tr(if entry.enabled {
                    "settings.disable"
                } else {
                    "settings.enable"
                })),
            ),
            ("name", Arg::Str(&entry.name)),
        ],
    );
    let title = entry.name.clone();
    let mut trailing = sign_in_controls(state, kp, entry);
    // The switch shows on or off; an administrator's lock draws it disabled and says so.
    let toggle_key = format!("{kp}settings.mcp.toggle.{id}");
    if entry.blocked {
        trailing.push(status_word(
            "fixup.admin.locked",
            yellow(),
            status_word_width("fixup.admin.locked"),
        ));
        trailing.push(crate::view::widgets::switch_control_disabled(
            state,
            &toggle_key,
            &toggle_label,
            entry.enabled,
        ));
    } else {
        trailing.push(crate::view::widgets::switch_control_with(
            state,
            &toggle_key,
            &toggle_label,
            entry.enabled,
            move |s: &mut State, _| s.mcp_set_enabled(&toggle_name, enable),
        ));
    }
    trailing.push(row_overflow(
        state,
        &format!("{kp}settings.mcp.more.{id}"),
        &entry.name,
    ));
    list_entry_row(
        cols.content_w,
        44.0,
        38.0,
        move |budget| {
            col()
                .size(Size::Grow(1.0), Size::Fixed(38.0))
                .justify(Justify::Center)
                .child(
                    El::text(
                        fit_text(&title, TITLE_FS_PX, budget, false),
                        TITLE_FS_PX,
                        fg_body(),
                    )
                    .size(Size::Grow(1.0), Size::Fixed(TITLE_LINE_H_PX)),
                )
                .child(
                    El::text(fit_text(&detail, FS_LABEL, budget, false), FS_LABEL, dim())
                        .size(Size::Grow(1.0), Size::Fixed(DESC_LINE_H_PX + 1.0)),
                )
        },
        trailing,
    )
}

/// What an HTTP server asks of the user before agents can use it, and the button that does it.
fn sign_in_controls(state: &State, kp: &str, entry: &McpEntry) -> Vec<El> {
    if entry.blocked || !entry.enabled || entry.transport != McpTransport::Http {
        return Vec::new();
    }
    let id = &entry.name;
    let name = entry.name.clone();
    let button = |key: &str, label: &'static str, press: fn(&mut State, &str)| {
        named_button(
            state,
            kp,
            &format!("mcp.{key}.{id}"),
            label,
            tr_args(
                "settings.action_mcp_server_name",
                &[
                    ("action", Arg::Str(&tr(label))),
                    ("name", Arg::Str(&entry.name)),
                ],
            ),
            {
                let name = name.clone();
                move |s| press(s, &name)
            },
        )
    };
    // Every row reserves the same two columns, so rows wrap alike and their buttons line up.
    let status_w = crate::view::widgets::column_width(&AUTH_WORDS, status_word_width);
    let button_w = crate::view::widgets::column_width(&AUTH_ACTIONS, action_button_width);
    let slot = |width: f32| row().size(Size::Fixed(width), Size::Fixed(24.0));
    let word = |text: &str, color: Color| status_word(text, color, status_w);
    let sized = |control: El| slot(button_w).child(control);
    match state.mcp_auth(&entry.name) {
        McpAuth::NotNeeded => vec![slot(status_w), slot(button_w)],
        McpAuth::NeedsKey => vec![word("chat_agents.mcp.needs_key", yellow()), slot(button_w)],
        McpAuth::NeedsSignIn => vec![
            word("chat_agents.mcp.needs_sign_in", yellow()),
            sized(button(
                "signin",
                "chat_agents.mcp.sign_in",
                State::mcp_sign_in,
            )),
        ],
        McpAuth::Failed(_) => vec![
            word("chat_agents.mcp.failed", yellow()),
            sized(button(
                "signin",
                "chat_agents.mcp.sign_in",
                State::mcp_sign_in,
            )),
        ],
        McpAuth::SigningIn => vec![
            word("chat_agents.mcp.waiting", dim()),
            sized(button("cancel", "settings.cancel", |s, _| {
                s.mcp_sign_in_cancel()
            })),
        ],
        McpAuth::SignedIn => vec![
            word("chat_agents.mcp.signed_in", green()),
            sized(button(
                "signout",
                "chat_agents.mcp.sign_out",
                State::mcp_sign_out,
            )),
        ],
    }
}

const AUTH_WORDS: [&str; 5] = [
    "chat_agents.mcp.needs_key",
    "chat_agents.mcp.needs_sign_in",
    "chat_agents.mcp.failed",
    "chat_agents.mcp.waiting",
    "chat_agents.mcp.signed_in",
];
const AUTH_ACTIONS: [&str; 3] = [
    "chat_agents.mcp.sign_in",
    "chat_agents.mcp.sign_out",
    "settings.cancel",
];

/// Under a server's row: what its tools cost, when they were last used, and a launch that fetches
/// whatever is newest.
fn note_lines(state: &State, cols: SettingsCols, name: &str) -> Vec<El> {
    let ui = state.settings_ui().mcp();
    let Some(note) = ui.note(name) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    if let Some(stats) = note.stats {
        let last = stats.last_call.map_or_else(
            || tr("settings_a.mcp.never_called").to_string(),
            |then| {
                let then = i64::try_from(then).unwrap_or(i64::MAX);
                tr_args(
                    "settings_a.mcp.last_call",
                    &[("when", Arg::Str(&relative_time(lang(), then, ui.read_at())))],
                )
            },
        );
        let cost = tr_args(
            "settings_a.mcp.tool_cost",
            &[
                ("tools", Arg::Usize(stats.tools)),
                ("tokens", Arg::Usize(stats.tokens)),
            ],
        );
        lines.push(BlockLine::plain([cost, last].join(" \u{b7} "), muted()));
    }
    if let Some(package) = &note.unpinned {
        let warning = tr_args("settings_a.mcp.unpinned", &[("package", Arg::Str(package))]);
        lines.push(BlockLine::plain(warning, yellow()));
    }
    if lines.is_empty() {
        Vec::new()
    } else {
        vec![text_block(&lines, cols.content_w - 40.0)]
    }
}

/// One line of a [`text_block`].
struct BlockLine {
    /// Change marker in the margin. Kept apart from the text, which is shown as the server sent it.
    mark: Option<&'static str>,
    text: String,
    color: Color,
}

impl BlockLine {
    fn plain(text: String, color: Color) -> Self {
        Self {
            mark: None,
            text,
            color,
        }
    }
}

/// Wrapped lines, each in its own colour, as one block of the card: no rules between them, and a
/// line keeps its indentation.
fn text_block(lines: &[BlockLine], budget: f32) -> El {
    const INDENT_PX: f32 = 6.0;
    const MARK_PX: f32 = 12.0;
    const PAD_PX: f32 = 6.0;
    let marked = lines.iter().any(|line| line.mark.is_some());
    let margin = if marked { MARK_PX } else { 0.0 };
    let mut rows = Vec::new();
    for line in lines {
        let body = line.text.trim_start_matches(' ');
        let indent = (line.text.len() - body.len()) as f32 * INDENT_PX;
        let width = (budget - margin - indent).max(80.0);
        let wrapped = wrap_to_width(body, FS_LABEL, width, false);
        for (index, piece) in wrapped.into_iter().enumerate() {
            let mut el = row()
                .size(Size::Grow(1.0), Size::Fixed(DESC_LINE_H_PX))
                .padding(Edges {
                    left: indent,
                    top: 0.0,
                    right: 0.0,
                    bottom: 0.0,
                });
            if marked {
                let mark = line.mark.filter(|_| index == 0).unwrap_or_default();
                el = el.child(
                    El::text(mark, FS_LABEL, line.color)
                        .size(Size::Fixed(MARK_PX), Size::Fixed(DESC_LINE_H_PX)),
                );
            }
            rows.push(
                el.child(
                    El::text(piece, FS_LABEL, line.color)
                        .size(Size::Grow(1.0), Size::Fixed(DESC_LINE_H_PX)),
                ),
            );
        }
    }
    let height = rows.len() as f32 * DESC_LINE_H_PX + 2.0 * PAD_PX;
    col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(Edges::xy(20.0, PAD_PX))
        .children(rows)
}

/// Every tool that is off because it changed: what changed, then the button that accepts it.
fn change_rows(state: &State, kp: &str, cols: SettingsCols) -> Vec<El> {
    let changes = state.settings_ui().mcp().changes();
    if changes.is_empty() {
        return Vec::new();
    }
    let mut rows = vec![settings_group_marker_desc(
        "settings_a.mcp.changed_group",
        "settings_a.mcp.changed_group_desc",
    )];
    for (index, change) in changes.iter().enumerate() {
        rows.push(settings_action_row(
            cols,
            &change.title(),
            &tr("settings_a.mcp.changed_tool"),
            vec![approve_button(state, kp, index, change)],
        ));
        let lines: Vec<BlockLine> = change
            .diff()
            .into_iter()
            .map(|line| {
                let (mark, color) = match line.kind {
                    McpDiffKind::Same | McpDiffKind::Gap => (None, dim()),
                    McpDiffKind::Removed => (Some("\u{2212}"), t().destructive),
                    McpDiffKind::Added => (Some("+"), green()),
                    McpDiffKind::Section => (None, fg_body()),
                };
                BlockLine {
                    mark,
                    text: line.text,
                    color,
                }
            })
            .collect();
        rows.push(text_block(&lines, cols.content_w - 40.0));
    }
    rows
}

fn approve_button(state: &State, kp: &str, index: usize, change: &McpToolChange) -> El {
    let (server, tool, hash) = (
        change.server_id.clone(),
        change.tool.clone(),
        change.hash.clone(),
    );
    named_button(
        state,
        kp,
        &format!("mcp.approve.{index}"),
        "settings_a.mcp.approve",
        tr_args(
            "settings_a.mcp.approve_named",
            &[
                ("tool", Arg::Str(&change.tool)),
                ("name", Arg::Str(&change.server)),
            ],
        ),
        move |s| s.mcp_approve_tool(&server, &tool, &hash),
    )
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
    // Changed tools come first: something the user relied on is off until they act.
    let mut rows = change_rows(state, kp, cols);
    rows.extend([
        settings_group_marker_desc(
            "settings.yours",
            "settings.mcp_servers_configured_on_this_computer",
        ),
        anchored(
            state,
            kp,
            "mcp-servers",
            // One row says how many there are (or that there are none) and adds one.
            settings_action_row(
                cols,
                if ui.entries().is_empty() && ui.file_error().is_none() {
                    "settings.no_mcp_servers_on_this_computer"
                } else {
                    // The page is already "MCP servers": the card says only what it lists.
                    "settings.servers"
                },
                &if ui.entries().is_empty() && ui.file_error().is_none() {
                    tr("settings.add_a_local_command_or_a_url_to_give_agents_extra_tools")
                } else {
                    summary
                },
                vec![anchored(
                    state,
                    kp,
                    "mcp-add",
                    row()
                        .size(
                            Size::Fixed(action_button_width("settings.add")),
                            Size::Fixed(32.0),
                        )
                        .align(Align::Center)
                        .child(action_button(state, kp, "mcp.add", "settings.add", |s| {
                            s.mcp_catalog_open()
                        })),
                )],
            ),
        ),
    ]);
    if let Some(error) = ui.file_error() {
        rows.push(muted_line(error.to_owned(), cols.content_w - 40.0));
    }
    for entry in ui.entries() {
        rows.push(entry_row(state, kp, cols, entry));
        rows.extend(note_lines(state, cols, &entry.name));
    }
    rows.push(anchored(
        state,
        kp,
        "mcp-shared",
        crate::view::settings::rows::settings_switch_row(
            state,
            cols,
            "settings_a.mcp.shared_title",
            "settings_a.mcp.shared_desc",
            state.pane_prefs().mcp_share_process,
            &format!("{kp}settings.mcp.shared"),
            State::set_mcp_share_process,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "mcp-defer",
        crate::view::settings::rows::settings_switch_row(
            state,
            cols,
            "settings_a.mcp.defer_title",
            "settings_a.mcp.defer_desc",
            state.pane_prefs().mcp_defer_tools,
            &format!("{kp}settings.mcp.defer"),
            State::set_mcp_defer_tools,
        ),
    ));
    rows.extend(form_rows(state, kp, cols));
    rows.push(settings_group_marker_desc(
        "settings.workspace_servers",
        "settings.mcp_servers_defined_in_this_workspace_s_mcp_json",
    ));
    let names = ui.workspace_servers();
    let (status, mut buttons) = match ui.trust() {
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
    if !names.is_empty() {
        buttons.push(action_button(
            state,
            kp,
            "mcp.workspace.copy",
            "settings_a.mcp.copy_to_lumen",
            |s| s.mcp_copy_workspace_servers(),
        ));
        buttons.push(action_button(
            state,
            kp,
            "mcp.workspace.move",
            "settings_a.mcp.move_all",
            |s| s.mcp_move_workspace_servers(),
        ));
    }
    rows.push(anchored(
        state,
        kp,
        "mcp-workspace",
        settings_action_row(cols, "settings.workspace_mcp_servers", &status, buttons),
    ));
    // Servers only the workspace has; the user's own are annotated above.
    for name in names {
        if !ui.entries().iter().any(|entry| &entry.name == name) {
            rows.extend(note_lines(state, cols, name));
        }
    }
    if let Some(warning) = ui.warnings().first() {
        rows.push(
            El::text(
                fit_text(warning, FS_LABEL, (cols.content_w - 40.0).max(80.0), false),
                FS_LABEL,
                yellow(),
            )
            .size(Size::Grow(1.0), Size::Fixed(44.0))
            .padding(Edges::xy(20.0, 0.0)),
        );
    }
    rows
}

fn catalog_pill(
    state: &State,
    key: &str,
    label: &str,
    width: f32,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let _ = width;
    let hovered = crate::view::widgets::is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(key.to_owned(), label.to_owned())
        .frame(crate::view::widgets::badge_pill(
            label,
            12.0,
            true,
            fg_body(),
            if hovered {
                crate::theme_tokens::fg_u8(ALPHA_TINT)
            } else {
                crate::theme_tokens::fg_u8(ALPHA_SOFT)
            },
            None,
            10.0,
            26.0,
            13.0,
            None,
        ))
        .on_press(on_press)
}

fn catalog_chip(
    state: &State,
    key: &str,
    label: &str,
    selected: bool,
    width: f32,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let _ = width;
    let hovered = crate::view::widgets::is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(key.to_owned(), label.to_owned())
        .frame(crate::view::widgets::badge_pill(
            label,
            13.0,
            true,
            if selected { t().background } else { fg_body() },
            if selected {
                t().foreground
            } else if hovered {
                t().accent
            } else {
                crate::theme_tokens::fg_u8(ALPHA_SOFT)
            },
            None,
            12.0,
            28.0,
            14.0,
            None,
        ))
        .on_press(on_press)
}

fn catalog_entry_row(
    state: &State,
    kp: &str,
    entry: &crate::state::McpCatalogEntry,
    width: f32,
    key_prefix: &str,
) -> El {
    let ui = state.settings_ui().mcp();
    let existing = ui.entries().iter().find(|server| {
        server.name == entry.id
            || server.target.trim_end_matches('/') == entry.url.trim_end_matches('/')
    });
    let added = existing.is_some();
    let key = format!("{kp}{key_prefix}.row.{}", entry.id);
    let hovered = crate::view::widgets::is_hovered(state, &key);
    let action_key = format!("{kp}{key_prefix}.action.{}", entry.id);
    let action = if added {
        let name = existing
            .map(|s| s.name.clone())
            .unwrap_or_else(|| entry.id.to_owned());
        catalog_pill(
            state,
            &action_key,
            &tr("settings_a.mcp.manage"),
            64.0,
            move |s| {
                s.mcp_catalog_close();
                s.mcp_form_open(Some(&name));
            },
        )
    } else {
        let id = entry.id.to_owned();
        catalog_pill(
            state,
            &action_key,
            &tr("settings_a.mcp.add"),
            52.0,
            move |s| {
                s.mcp_catalog_add(&id);
            },
        )
    };
    let row_target = existing.map(|s| s.name.clone());
    let row_id = entry.id;
    let text_w = (width - 16.0 - 40.0 - 12.0 - 64.0 - 8.0).max(60.0);
    crate::view::widgets::press::Pressable::new(key, entry.name).build(
        row()
            .size(Size::Fixed(width), Size::Fixed(60.0))
            .radius(RADIUS_MD)
            .then_if(hovered, |el| {
                el.fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
            })
            .align(Align::Center)
            .padding(Edges::xy(8.0, 0.0))
            .gap(12.0)
            .child(
                row()
                    .size(Size::Fixed(40.0), Size::Fixed(40.0))
                    .radius(RADIUS_MD)
                    .fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
                    .border(t().border, 1.0)
                    .center()
                    .child(
                        crate::view::brand_marks::mark_el(entry.id, ICON_XL, fg_body())
                            .unwrap_or_else(|| {
                                El::icon(
                                    crate::icons::svg(crate::icons::AppIcon::Plug),
                                    ICON_XL,
                                    fg_body(),
                                )
                            }),
                    ),
            )
            .child(
                col()
                    .size(Size::Fixed(text_w), Size::Fixed(36.0))
                    .justify(Justify::Center)
                    .gap(0.0)
                    .child(
                        El::text(fit_text(entry.name, 14.0, text_w, false), FS_MD, fg_text())
                            .medium()
                            .size(Size::Fixed(text_w), Size::Fixed(20.0)),
                    )
                    .child(
                        El::text(
                            fit_text(&tr(entry.line), 12.0, text_w, false),
                            FS_SMALL,
                            dim(),
                        )
                        .size(Size::Fixed(text_w), Size::Fixed(16.0)),
                    ),
            )
            .child(action),
        move |s: &mut State| {
            if let Some(name) = &row_target {
                s.mcp_catalog_close();
                s.mcp_form_open(Some(name));
            } else {
                s.mcp_catalog_add(row_id);
            }
        },
    )
}

/// The "Add an MCP server" catalog dialog: search, category chips, catalog rows and custom server.
pub(in crate::view) fn mcp_catalog_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    use crate::view::widgets::{dialog_surface, modal_overlay, scrim};
    let ui = state.settings_ui().mcp();
    if !ui.catalog_open() {
        return None;
    }
    let kp = "";
    let panel_w = (width - 64.0).clamp(420.0, 920.0);
    let panel_h = (height - 64.0).clamp(380.0, 700.0);
    let x = ((width - panel_w) / 2.0).max(0.0);
    let y = ((height - panel_h) / 2.0).max(0.0);
    let inner_w = panel_w - 48.0;
    let header = row()
        .size(Size::Fixed(panel_w), Size::Fixed(64.0))
        .align(Align::Center)
        .padding(Edges {
            left: 24.0,
            top: 0.0,
            right: 18.0,
            bottom: 0.0,
        })
        .gap(8.0)
        .child(
            El::text(tr("settings_a.mcp.add_title"), FS_XL, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(24.0)),
        )
        .child({
            let count = ui.entries().len();
            let label = tr_args("settings_a.mcp.added_count", &[("n", Arg::Usize(count))]);
            let view = ui.catalog_view().to_owned();
            let selected = view == "mine";
            crate::view::widgets::press::Pressable::new(
                format!("{kp}settings.mcp.catalog.added"),
                label.clone(),
            )
            .frame(row())
            .then_if(count > 0, |el| {
                el.size(Size::Fixed(78.0), Size::Fixed(28.0))
                    .radius(RADIUS_MD)
                    .fill(if selected {
                        t().accent
                    } else {
                        Color::TRANSPARENT
                    })
                    .border(t().border, 1.0)
                    .center()
                    .on_press(move |s: &mut State| {
                        let next = if selected { "all" } else { "mine" };
                        s.mcp_catalog_select_view(next);
                    })
                    .child(El::text(label, FS_SMALL, fg_body()).medium().fit_content())
            })
        })
        .child(crate::view::widgets::controls::dialog_close(
            state,
            &format!("{kp}settings.mcp.catalog.close"),
            &tr("settings_a.mcp.close"),
            |s: &mut State| s.mcp_catalog_close(),
        ));
    let custom_w = 152.0;
    let search_w = (inner_w - custom_w - 8.0).max(160.0);
    let search = row()
        .size(Size::Fixed(panel_w), Size::Fixed(52.0))
        .align(Align::Center)
        .padding(Edges::xy(24.0, 0.0))
        .gap(8.0)
        .child(crate::view::settings::fields::search_field(
            state,
            kp,
            SettingsField::McpCatalogSearch,
            "settings_a.mcp.search_servers",
            search_w,
            36.0,
        ))
        .child(
            crate::view::settings::fields::outline_button(
                state,
                &tr("settings_a.mcp.custom_server"),
                &format!("{kp}settings.mcp.catalog.custom"),
                custom_w,
            )
            .on_press(|s: &mut State| {
                s.mcp_catalog_close();
                s.mcp_form_open(None);
            }),
        );
    // Chips: wrap onto another row when the panel is narrow.
    let view = ui.catalog_view().to_owned();
    let category_chips: [(&str, &str); 7] = [
        ("all", "settings_a.mcp.chip_all"),
        ("coding", "settings_a.mcp.cat_coding"),
        ("chat", "settings_a.mcp.cat_chat"),
        ("monitoring", "settings_a.mcp.cat_monitoring"),
        ("docs", "settings_a.mcp.cat_docs"),
        ("more", "settings_a.mcp.cat_more"),
        ("custom", "settings_a.mcp.chip_custom"),
    ];
    let chip_inner = (panel_w - 48.0).max(120.0);
    let mut chip_rows: Vec<Vec<El>> = vec![Vec::new()];
    let mut row_used = 0.0;
    for (id, label_key) in category_chips {
        let label = tr(label_key);
        let w = (crate::view::text::text_width_px(&label, 13.0, true) + 24.0).ceil();
        if row_used > 0.0 && row_used + 6.0 + w > chip_inner {
            chip_rows.push(Vec::new());
            row_used = 0.0;
        }
        row_used += if row_used > 0.0 { 6.0 + w } else { w };
        let target = id.to_owned();
        let Some(last_row) = chip_rows.last_mut() else {
            continue;
        };
        last_row.push(catalog_chip(
            state,
            &format!("{kp}settings.mcp.chip.{id}"),
            &label,
            view == id,
            w,
            move |s: &mut State| s.mcp_catalog_select_view(&target),
        ));
    }
    let chip_rows_n = chip_rows.len() as f32;
    let chips_h = chip_rows_n * 28.0 + (chip_rows_n - 1.0).max(0.0) * 6.0 + 10.0;
    let mut chips = col()
        .size(Size::Fixed(panel_w), Size::Fixed(chips_h))
        .padding(Edges::xy(24.0, 5.0))
        .gap(6.0);
    for chip_row in chip_rows {
        chips = chips.child(
            row()
                .size(Size::Fixed(chip_inner), Size::Fixed(28.0))
                .gap(6.0)
                .align(Align::Center)
                .children(chip_row),
        );
    }
    // List contents.
    let query = state
        .settings_ui()
        .text(SettingsField::McpCatalogSearch)
        .trim()
        .to_lowercase();
    let list_h = panel_h - 64.0 - 52.0 - chips_h - 8.0;
    let col_count = if panel_w >= 700.0 { 2 } else { 1 };
    let gap = 16.0;
    let cell_w = ((inner_w - gap * (col_count - 1) as f32) / col_count as f32).floor();
    let row_h = 60.0;
    let fit_rows = ((list_h - 4.0 - 12.0 - 26.0 + 8.0) / (row_h + 8.0))
        .floor()
        .max(1.0) as usize;
    let mut list = col()
        .size(Size::Fixed(panel_w), Size::Fixed(list_h))
        .padding(Edges {
            left: 24.0,
            top: 4.0,
            right: 24.0,
            bottom: 12.0,
        })
        .gap(8.0)
        .clip();
    let mut rendered = 0usize;
    if view == "mine" {
        list = list.child(
            El::text(
                format!(
                    "{} · {}",
                    tr("settings_a.mcp.added_caption"),
                    ui.entries().len()
                ),
                FS_TINY,
                dim(),
            )
            .semibold()
            .size(Size::Fixed(inner_w), Size::Fixed(18.0)),
        );
        let servers: Vec<_> = ui
            .entries()
            .iter()
            .filter(|server| {
                query.is_empty()
                    || server.name.to_lowercase().contains(&query)
                    || server.target.to_lowercase().contains(&query)
            })
            .take(fit_rows * col_count)
            .collect();
        if servers.is_empty() {
            list = list.child(
                El::text(tr("settings_a.mcp.no_added"), FS_BODY, dim())
                    .size(Size::Fixed(inner_w), Size::Fixed(24.0)),
            );
        } else {
            for chunk in servers.chunks(col_count) {
                let mut row_el = row()
                    .size(Size::Fixed(inner_w), Size::Fixed(row_h))
                    .gap(gap);
                for server in chunk {
                    let name = server.name.clone();
                    let row_name = server.name.clone();
                    let detail = server.target.clone();
                    let key = format!("{kp}settings.mcp.mine.row.{}", server.name);
                    let hovered = crate::view::widgets::is_hovered(state, &key);
                    let text_w = (cell_w - 16.0 - 40.0 - 12.0 - 64.0 - 8.0).max(60.0);
                    row_el = row_el.child(
                        crate::view::widgets::press::Pressable::new(key, name.clone()).build(
                            row()
                                .size(Size::Fixed(cell_w), Size::Fixed(row_h))
                                .radius(RADIUS_MD)
                                .then_if(hovered, |el| {
                                    el.fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
                                })
                                .align(Align::Center)
                                .padding(Edges::xy(8.0, 0.0))
                                .gap(12.0)
                                .child(
                                    row()
                                        .size(Size::Fixed(40.0), Size::Fixed(40.0))
                                        .radius(RADIUS_MD)
                                        .fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
                                        .border(t().border, 1.0)
                                        .center()
                                        .child(
                                            crate::view::brand_marks::mark_el(
                                                &name.to_ascii_lowercase(),
                                                ICON_XL,
                                                fg_body(),
                                            )
                                            .unwrap_or_else(|| {
                                                El::icon(
                                                    crate::icons::svg(crate::icons::AppIcon::Plug),
                                                    ICON_XL,
                                                    fg_body(),
                                                )
                                            }),
                                        ),
                                )
                                .child(
                                    col()
                                        .size(Size::Fixed(text_w), Size::Fixed(38.0))
                                        .justify(Justify::Center)
                                        .gap(0.0)
                                        .child(
                                            El::text(
                                                fit_text(&name, 14.0, text_w, false),
                                                FS_MD,
                                                fg_text(),
                                            )
                                            .medium()
                                            .size(Size::Fixed(text_w), Size::Fixed(20.0)),
                                        )
                                        .child(
                                            El::text(
                                                fit_text(&detail, 12.0, text_w, false),
                                                FS_SMALL,
                                                dim(),
                                            )
                                            .size(Size::Fixed(text_w), Size::Fixed(16.0)),
                                        ),
                                )
                                .child(catalog_pill(
                                    state,
                                    &format!("{kp}settings.mcp.mine.action.{}", server.name),
                                    &tr("settings_a.mcp.manage"),
                                    64.0,
                                    move |s| s.mcp_form_open(Some(&name)),
                                )),
                            move |s: &mut State| s.mcp_form_open(Some(&row_name)),
                        ),
                    );
                }
                list = list.child(row_el);
            }
        }
    } else {
        let entries: Vec<&crate::state::McpCatalogEntry> = crate::state::MCP_CATALOG
            .iter()
            .filter(|entry| {
                (view == "all" || view == "custom" && false || entry.category == view)
                    && (view != "custom")
                    && (query.is_empty()
                        || entry.name.to_lowercase().contains(&query)
                        || entry.line.to_lowercase().contains(&query)
                        || entry.id.contains(&query))
            })
            .collect();
        let caption = if view == "all" {
            tr("settings_a.mcp.caption_servers")
        } else if view == "coding" {
            tr("settings_a.mcp.cat_coding")
        } else if view == "chat" {
            tr("settings_a.mcp.cat_chat")
        } else if view == "monitoring" {
            tr("settings_a.mcp.cat_monitoring")
        } else if view == "docs" {
            tr("settings_a.mcp.cat_docs")
        } else {
            tr("settings_a.mcp.cat_more")
        };
        let show_custom = view == "custom"
            || (view == "all"
                && !query.is_empty()
                && tr("settings_a.mcp.custom_server")
                    .to_lowercase()
                    .contains(&query));
        if view == "custom" {
            list = list.child(
                El::text(
                    format!("{} · 1", tr("settings_a.mcp.chip_custom")),
                    FS_TINY,
                    dim(),
                )
                .semibold()
                .size(Size::Fixed(inner_w), Size::Fixed(18.0)),
            );
            list = list.child(
                crate::view::widgets::press::Pressable::new(
                    format!("{kp}settings.mcp.custom.row"),
                    tr("settings_a.mcp.custom_server"),
                )
                .build(
                    row()
                        .size(Size::Fixed(inner_w), Size::Fixed(row_h))
                        .radius(RADIUS_MD)
                        .align(Align::Center)
                        .padding(Edges::xy(8.0, 0.0))
                        .gap(12.0)
                        .child(
                            row()
                                .size(Size::Fixed(40.0), Size::Fixed(40.0))
                                .radius(RADIUS_MD)
                                .fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
                                .border(t().border, 1.0)
                                .center()
                                .child(El::icon(
                                    crate::icons::svg(crate::icons::AppIcon::Link),
                                    ICON_XL,
                                    fg_body(),
                                )),
                        )
                        .child(
                            col()
                                .size(Size::Grow(1.0), Size::Fixed(36.0))
                                .justify(Justify::Center)
                                .gap(0.0)
                                .child(
                                    El::text(tr("settings_a.mcp.custom_server"), FS_MD, fg_text())
                                        .medium()
                                        .size(Size::Grow(1.0), Size::Fixed(20.0)),
                                )
                                .child(
                                    El::text(tr("settings_a.mcp.custom_line"), FS_SMALL, dim())
                                        .size(Size::Grow(1.0), Size::Fixed(16.0)),
                                ),
                        )
                        .child(catalog_pill(
                            state,
                            &format!("{kp}settings.mcp.custom.add"),
                            &tr("settings_a.mcp.add"),
                            52.0,
                            |s: &mut State| {
                                s.mcp_catalog_close();
                                s.mcp_form_open(None);
                            },
                        )),
                    |s: &mut State| {
                        s.mcp_catalog_close();
                        s.mcp_form_open(None);
                    },
                ),
            );
        } else if entries.is_empty() && !show_custom {
            list = list.child(
                El::text(
                    tr_args(
                        "settings_a.mcp.no_match",
                        &[("query", Arg::Str(query.trim()))],
                    ),
                    FS_MD,
                    dim(),
                )
                .size(Size::Fixed(inner_w), Size::Fixed(48.0)),
            );
        } else {
            list = list.child(
                El::text(
                    format!("{} · {}", caption, entries.len() + usize::from(show_custom)),
                    FS_TINY,
                    dim(),
                )
                .semibold()
                .size(Size::Fixed(inner_w), Size::Fixed(18.0)),
            );
            let max_items = fit_rows * col_count;
            let shown: Vec<_> = entries
                .iter()
                .take(max_items.saturating_sub(usize::from(show_custom)))
                .copied()
                .collect();
            for chunk in shown.chunks(col_count) {
                let mut row_el = row()
                    .size(Size::Fixed(inner_w), Size::Fixed(row_h))
                    .gap(gap);
                for entry in chunk {
                    row_el = row_el.child(catalog_entry_row(
                        state,
                        kp,
                        entry,
                        cell_w,
                        "settings.mcp.catalog",
                    ));
                }
                list = list.child(row_el);
            }
            if show_custom {
                rendered += 1;
                let _ = rendered;
                list = list.child(
                    crate::view::widgets::press::Pressable::new(
                        format!("{kp}settings.mcp.custom.row"),
                        tr("settings_a.mcp.custom_server"),
                    )
                    .build(
                        row()
                            .size(Size::Fixed(inner_w), Size::Fixed(row_h))
                            .radius(RADIUS_MD)
                            .align(Align::Center)
                            .padding(Edges::xy(8.0, 0.0))
                            .gap(12.0)
                            .child(
                                row()
                                    .size(Size::Fixed(40.0), Size::Fixed(40.0))
                                    .radius(RADIUS_MD)
                                    .fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
                                    .border(t().border, 1.0)
                                    .center()
                                    .child(El::icon(
                                        crate::icons::svg(crate::icons::AppIcon::Link),
                                        ICON_XL,
                                        fg_body(),
                                    )),
                            )
                            .child(
                                col()
                                    .size(Size::Grow(1.0), Size::Fixed(36.0))
                                    .justify(Justify::Center)
                                    .gap(4.0)
                                    .child(
                                        El::text(
                                            tr("settings_a.mcp.custom_server"),
                                            FS_MD,
                                            fg_text(),
                                        )
                                        .medium()
                                        .size(Size::Grow(1.0), Size::Fixed(20.0)),
                                    )
                                    .child(
                                        El::text(tr("settings_a.mcp.custom_line"), FS_SMALL, dim())
                                            .size(Size::Grow(1.0), Size::Fixed(16.0)),
                                    ),
                            )
                            .child(catalog_pill(
                                state,
                                &format!("{kp}settings.mcp.custom.add"),
                                &tr("settings_a.mcp.add"),
                                52.0,
                                |s: &mut State| {
                                    s.mcp_catalog_close();
                                    s.mcp_form_open(None);
                                },
                            )),
                        |s: &mut State| {
                            s.mcp_catalog_close();
                            s.mcp_form_open(None);
                        },
                    ),
                );
            }
        }
    }
    let panel = dialog_surface(format!("{kp}settings.mcp.catalog.dialog"))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(x, y)
        .gap(0.0)
        .child(header)
        .child(search)
        .child(chips)
        .child(list);
    let scrim = scrim(
        &format!("{kp}settings.mcp.catalog.scrim"),
        &tr("settings_a.mcp.close"),
        width,
        height,
        140,
        |s: &mut State| s.mcp_catalog_close(),
    );
    Some(modal_overlay(width, height, scrim, panel))
}
