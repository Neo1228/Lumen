//! The configured MCP servers and their rows.

use super::*;
use crate::view::settings::fields::fill_text;
use crate::view::theme::ICON_SM;
use crate::view::theme::SPACE_2XL;
use crate::view::theme::{SPACE_SM};
use crate::view::theme::{CONTROL_COMPACT, ROW_DETAIL_H};
use crate::view::theme::LINE_H_BODY;
use crate::view::theme::LINE_H_SMALL;

pub(super) fn entry_row(state: &State, kp: &str, cols: SettingsCols, entry: &McpEntry) -> El {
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
        detail = [tr("fixup.admin.not_allowed"), detail].join(" \u{b7} ");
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
        ROW_DETAIL_H,
        LINE_H_BODY + LINE_H_SMALL,
        move |budget| {
            col()
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY + LINE_H_SMALL))
                .justify(Justify::Center)
                .child(
                    El::text(
                        fill_text(&title, TITLE_FS_PX, budget),
                        TITLE_FS_PX,
                        fg_body(),
                    )
                    .size(Size::Grow(1.0), Size::Fixed(TITLE_LINE_H_PX)),
                )
                .child(
                    El::text(fill_text(&detail, FS_SMALL, budget), FS_SMALL, dim())
                        .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                )
        },
        trailing,
    )
}

/// What an HTTP server asks of the user before agents can use it, and the button that does it.
pub(super) fn sign_in_controls(state: &State, kp: &str, entry: &McpEntry) -> Vec<El> {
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
    let slot = |width: f32| row().size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT));
    let word = |text: &str, color: Color| status_word(text, color, status_w);
    let sized = |control: El| slot(button_w).child(control);
    match state.mcp_auth(&entry.name) {
        McpAuth::NotNeeded => vec![slot(status_w), slot(button_w)],
        McpAuth::NeedsKey => vec![word("chat_agents.mcp.needs_key", yellow()), slot(button_w)],
        McpAuth::NeedsSignIn | McpAuth::Unapproved => vec![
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

pub(super) const AUTH_WORDS: [&str; 5] = [
    "chat_agents.mcp.needs_key",
    "chat_agents.mcp.needs_sign_in",
    "chat_agents.mcp.failed",
    "chat_agents.mcp.waiting",
    "chat_agents.mcp.signed_in",
];

pub(super) const AUTH_ACTIONS: [&str; 3] = [
    "chat_agents.mcp.sign_in",
    "chat_agents.mcp.sign_out",
    "settings.cancel",
];

/// Under a server's row: why a stored sign-in is not used, what its tools cost, when they were last used, and a launch that fetches
/// whatever is newest.
pub(super) fn note_lines(state: &State, cols: SettingsCols, name: &str) -> Vec<El> {
    let ui = state.settings_ui().mcp();
    let note = ui.note(name);
    let mut lines = Vec::new();
    if state.mcp_auth(name) == McpAuth::Unapproved {
        lines.push(BlockLine::plain(tr("chat_agents.mcp.unapproved"), yellow()));
    }
    if let Some(stats) = note.and_then(|note| note.stats) {
        let last = stats.last_call.map_or_else(
            || tr("settings_a.mcp.never_called"),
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
    if let Some(package) = note.and_then(|note| note.unpinned.as_ref()) {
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
pub(super) struct BlockLine {
    /// Change marker in the margin. Kept apart from the text, which is shown as the server sent it.
    pub(super) mark: Option<&'static str>,
    pub(super) text: String,
    pub(super) color: Color,
}

impl BlockLine {
    pub(super) fn plain(text: String, color: Color) -> Self {
        Self {
            mark: None,
            text,
            color,
        }
    }
}

/// Wrapped lines, each in its own colour, as one block of the card: no rules between them, and a
/// line keeps its indentation.
pub(super) fn text_block(lines: &[BlockLine], budget: f32) -> El {
    const INDENT_PX: f32 = SPACE_SM;
    const MARK_PX: f32 = ICON_SM;
    const PAD_PX: f32 = SPACE_SM;
    let marked = lines.iter().any(|line| line.mark.is_some());
    let margin = if marked { MARK_PX } else { 0.0 };
    let mut rows = Vec::new();
    for line in lines {
        let body = line.text.trim_start_matches(' ');
        let indent = (line.text.len() - body.len()) as f32 * INDENT_PX;
        let width = (budget - margin - indent).max(80.0);
        let wrapped = wrap_to_width(body, FS_SMALL, width, false);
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
                    El::text(mark, FS_SMALL, line.color)
                        .size(Size::Fixed(MARK_PX), Size::Fixed(DESC_LINE_H_PX)),
                );
            }
            rows.push(
                el.child(
                    El::text(piece, FS_SMALL, line.color)
                        .size(Size::Grow(1.0), Size::Fixed(DESC_LINE_H_PX)),
                ),
            );
        }
    }
    let height = rows.len() as f32 * DESC_LINE_H_PX + 2.0 * PAD_PX;
    col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(Edges::xy(SPACE_2XL, PAD_PX))
        .children(rows)
}

/// Every tool that is off because it changed: what changed, then the button that accepts it.
pub(super) fn change_rows(state: &State, kp: &str, cols: SettingsCols) -> Vec<El> {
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
                    McpDiffKind::Removed => (Some("\u{2212}"), t().danger),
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

pub(super) fn approve_button(state: &State, kp: &str, index: usize, change: &McpToolChange) -> El {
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

pub(in crate::view) fn mcp_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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
        settings_group_marker("settings.yours"),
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
    rows.push(settings_group_marker(""));
    let names = ui.workspace_servers();
    let (status, mut buttons) = match ui.trust() {
        WorkspaceMcpTrust::NoFile => (tr("settings.no_mcp_json_in_this_workspace"), Vec::new()),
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
                fit_text(warning, FS_SMALL, (cols.content_w - 40.0).max(80.0), false),
                FS_SMALL,
                yellow(),
            )
            .size(Size::Grow(1.0), Size::Fixed(ROW_DETAIL_H))
            .padding(Edges::xy(SPACE_2XL, 0.0)),
        );
    }
    rows
}
