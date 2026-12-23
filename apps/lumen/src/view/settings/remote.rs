//! Remote hosts pane: the machines running `lumen remote` that this workspace connects to over
//! SSH. **Connect** opens a remote session through the user's `ssh` (host key verification and
//! ssh_config untouched): workspaces, a remote file tree, a pty terminal tab, agent prompts on
//! the remote headless state and an optional `-L` port forward to the remote companion.

use crate::state::{DEFAULT_REMOTE_PORT, RemoteEntry, RemoteSession, RemoteStatus, SettingsField};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, named_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_info_row,
};
use crate::view::theme::{FS_LABEL, FS_LG, FS_TINY};

/// Longest remote message text shown in a row.
const MESSAGE_PREVIEW: usize = 420;
/// Most remote file tree rows shown for one host.
const TREE_ROWS: usize = 60;

pub(super) fn remote_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let field_w = if cols.stacked {
        (cols.content_w - 8.0 - 56.0).max(80.0)
    } else {
        214.0 + 40.0
    };
    let hosts = state.remote_hosts();
    let mut rows = vec![
        settings_group_marker_desc(
            "settings_a.remote.account_title",
            "visual_fix.remote.account_desc",
        ),
        anchored(
            state,
            kp,
            "remote-account",
            settings_action_row(
                cols,
                "settings_a.bot_new.host_this",
                "",
                vec![action_button(
                    state,
                    kp,
                    "remote.add.host",
                    "settings_a.remote.add_host",
                    |s: &mut State| s.settings_remote_focus_add(),
                )],
            ),
        ),
        settings_group_marker_desc("Saved hosts", "terminal_browser.ssh.hosts_desc"),
    ];
    if hosts.is_empty() {
        rows.push(anchored(
            state,
            kp,
            "remote-hosts",
            settings_info_row(
                "No saved hosts",
                "Add the address of a machine running lumen remote to open an SSH workspace."
                    .to_owned(),
            ),
        ));
    }
    for (index, host) in hosts.iter().enumerate() {
        let row = settings_action_row(
            cols,
            &host.label,
            &host.ssh_command(),
            vec![
                named_button(
                    state,
                    kp,
                    &format!("remote.edit.{index}"),
                    "terminal_browser.ssh.edit",
                    format!("{} {}", tr("terminal_browser.ssh.edit"), host.label),
                    move |s| s.settings_remote_edit(index),
                ),
                named_button(
                    state,
                    kp,
                    &format!("remote.connect.{index}"),
                    "Connect",
                    format!("{} {}", tr("Connect"), host.label),
                    move |s| s.settings_remote_connect(index),
                ),
                named_button(
                    state,
                    kp,
                    &format!("remote.remove.{index}"),
                    "Remove",
                    format!("{} {}", tr("Remove"), host.label),
                    move |s| s.settings_remote_remove(index),
                ),
            ],
        );
        rows.push(if index == 0 {
            anchored(state, kp, "remote-hosts", row)
        } else {
            row
        });
        if let Some(session) = state.remote_session(index) {
            rows.extend(session_rows(state, cols, kp, index, host, session));
        } else {
            rows.push(settings_info_row("Status", "Not connected".to_owned()));
        }
    }
    rows.push(anchored(
        state,
        kp,
        "remote-ssh-config",
        settings_action_row(
            cols,
            "Import from SSH config",
            "terminal_browser.ssh.import_desc",
            vec![action_button(state, kp, "remote.ssh_sync", "Import", |s| {
                s.settings_remote_import_ssh_config()
            })],
        ),
    ));
    rows.push(settings_group_marker("settings_a.remote.ssh_hosts"));
    rows.push(anchored(
        state,
        kp,
        "remote-ssh-keys",
        settings_info_row(
            "settings_a.remote.ssh_keys",
            tr("settings_a.remote.ssh_keys_desc"),
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "remote-ssh-agent",
        settings_action_row(
            cols,
            "settings_a.remote.ssh_agent",
            &tr("settings_a.remote.ssh_agent_desc"),
            vec![action_button(
                state,
                kp,
                "remote.ssh.signout",
                "settings_a.remote.sign_out_agent",
                |s| s.settings_remote_sign_out_ssh_agent(),
            )],
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "remote-add",
        settings_action_row(
            cols,
            "settings_a.remote.add_ssh_host",
            "",
            vec![action_button(
                state,
                kp,
                "remote.ssh.add",
                "settings_a.remote.add_ssh_host",
                |s| {
                    s.settings_remote_focus_add();
                },
            )],
        ),
    ));
    if hosts.is_empty() {
        rows.push(settings_info_row(
            "settings_a.remote.ssh_hosts",
            tr("settings_a.remote.no_ssh"),
        ));
    }
    rows.extend(prompt_rows(state, cols, kp, field_w));
    rows
}

fn session_rows(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    index: usize,
    host: &crate::state::RemoteHost,
    session: &RemoteSession,
) -> Vec<El> {
    let mut rows = vec![settings_group_marker(&crate::view::i18n::tr_args(
        "korean.settings.remote_session",
        &[
            ("name", crate::state::i18n::Arg::Str(&host.label)),
            ("host", crate::state::i18n::Arg::Str(&host.host)),
        ],
    ))];
    let mut status = tr(session.status.label()).to_string();
    if let Some(error) = &session.error {
        status = format!("{status}: {error}");
    } else if session.status == RemoteStatus::Connected && !session.version.is_empty() {
        status = format!(
            "{status} · lumen {} · {}",
            session.version, session.hostname
        );
        if session.version_differs() {
            status = format!(
                "{status} · {}",
                crate::view::i18n::tr_args(
                    "settings_a.remote.version_differs",
                    &[(
                        "version",
                        crate::state::i18n::Arg::Str(env!("CARGO_PKG_VERSION"))
                    )],
                )
            );
        }
    }
    let status_controls = match session.status {
        RemoteStatus::Connected => vec![
            named_button(
                state,
                kp,
                &format!("remote.terminal.{index}"),
                "Terminal",
                format!("{} {}", tr("Terminal"), host.label),
                move |s| s.settings_remote_terminal(index),
            ),
            named_button(
                state,
                kp,
                &format!("remote.disconnect.{index}"),
                "Disconnect",
                format!("{} {}", tr("Disconnect"), host.label),
                move |s| s.settings_remote_disconnect(index),
            ),
        ],
        RemoteStatus::Failed | RemoteStatus::Disconnected => vec![named_button(
            state,
            kp,
            &format!("remote.reconnect.{index}"),
            "Reconnect",
            format!("{} {}", tr("Reconnect"), host.label),
            move |s| s.settings_remote_reconnect(index),
        )],
        RemoteStatus::Connecting | RemoteStatus::Reconnecting => Vec::new(),
    };
    let status_row = if status_controls.is_empty() {
        settings_info_row("Session", status)
    } else {
        settings_action_row(cols, "Session", &status, status_controls)
    };
    rows.push(status_row.key(format!("{kp}settings.remote.status.{index}")));
    if session.status == RemoteStatus::Connected && session.shell {
        rows.push(forward_row(state, cols, kp, index, session));
        if !session.workspaces.is_empty() {
            rows.push(settings_group_marker(&crate::view::i18n::tr_args(
                "korean.settings.remote_workspaces",
                &[
                    ("name", crate::state::i18n::Arg::Str(&host.label)),
                    ("host", crate::state::i18n::Arg::Str(&host.host)),
                ],
            )));
            for (ws_index, workspace) in session.workspaces.iter().take(20).enumerate() {
                let path = workspace.path.clone();
                let detail = format!(
                    "{}{}",
                    if workspace.active {
                        format!("{} · ", tr("Open"))
                    } else {
                        String::new()
                    },
                    workspace.path
                );
                rows.push(settings_action_row(
                    cols,
                    &workspace.name,
                    &detail,
                    vec![named_button(
                        state,
                        kp,
                        &format!("remote.workspace.open.{index}.{ws_index}"),
                        "Open",
                        format!("{} {}", tr("Open"), workspace.name),
                        move |s| s.settings_remote_open_workspace(index, &path),
                    )],
                ));
            }
        }
    }
    if let Some(workspace) = &session.workspace
        && session.status == RemoteStatus::Connected
    {
        rows.push(settings_group_marker(&crate::view::i18n::tr_args(
            "korean.settings.remote_workspace",
            &[
                ("name", crate::state::i18n::Arg::Str(&host.label)),
                ("host", crate::state::i18n::Arg::Str(&host.host)),
            ],
        )));
        rows.push(settings_action_row(
            cols,
            "Remote workspace",
            workspace,
            vec![named_button(
                state,
                kp,
                &format!("remote.tree.refresh.{index}"),
                "Reload",
                crate::view::i18n::tr_args(
                    "korean.misc.reload",
                    &[(
                        "what",
                        crate::state::i18n::Arg::Str(&tr("Remote workspace")),
                    )],
                ),
                move |s| s.settings_remote_refresh_tree(index),
            )],
        ));
        if session.tree.is_empty() {
            rows.push(settings_info_row(
                "Remote file tree",
                tr("No entries loaded.").to_string(),
            ));
        }
        for (entry_index, entry) in session.tree.iter().take(TREE_ROWS).enumerate() {
            rows.push(tree_row(state, cols, kp, index, entry_index, entry));
        }
    }
    rows
}

fn forward_row(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    index: usize,
    session: &RemoteSession,
) -> El {
    let (description, controls) = match &session.forward_url {
        Some(url) => (
            url.clone(),
            vec![
                named_button(
                    state,
                    kp,
                    &format!("remote.forward.copy.{index}"),
                    "Copy",
                    format!("{} {}", tr("Copy"), tr("SSH forward")),
                    move |s| s.settings_remote_copy_forward_url(index),
                ),
                named_button(
                    state,
                    kp,
                    &format!("remote.forward.stop.{index}"),
                    "Stop",
                    format!("{} {}", tr("Stop"), tr("SSH forward")),
                    move |s| s.settings_remote_stop_forward(index),
                ),
            ],
        ),
        None => (
            "Forward the remote companion port 7341 to a local loopback port with ssh -L."
                .to_owned(),
            vec![named_button(
                state,
                kp,
                &format!("remote.forward.start.{index}"),
                "Forward",
                format!("{} {}", tr("Forward"), tr("SSH forward")),
                move |s| s.settings_remote_start_forward(index),
            )],
        ),
    };
    settings_action_row(cols, "SSH forward", &description, controls)
        .key(format!("{kp}settings.remote.forward.{index}"))
}

fn tree_row(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    index: usize,
    entry_index: usize,
    entry: &RemoteEntry,
) -> El {
    let indent = "  ".repeat(entry.depth.min(6));
    let is_dir = entry.kind == "dir";
    let title = if is_dir {
        format!(
            "{indent}{} {}",
            if entry.expanded { "▾" } else { "▸" },
            entry.name
        )
    } else {
        format!("{indent}{}", entry.name)
    };
    if !is_dir {
        return settings_info_row(&title, entry.path.clone())
            .key(format!("{kp}settings.remote.tree.{index}.{entry_index}"));
    }
    let path = entry.path.clone();
    let label_text = if entry.expanded { "Collapse" } else { "Expand" };
    let controls = vec![named_button(
        state,
        kp,
        &format!("remote.tree.{index}.{entry_index}"),
        label_text,
        format!("{} {}", tr(label_text), entry.name),
        move |s| s.settings_remote_toggle_dir(index, &path),
    )];
    settings_action_row(cols, &title, &entry.path, controls)
        .key(format!("{kp}settings.remote.tree.{index}.{entry_index}"))
}

fn prompt_rows(state: &State, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    let connected: Vec<(usize, &str, &RemoteSession)> = state
        .remote_hosts()
        .iter()
        .enumerate()
        .filter_map(|(index, host)| {
            let session = state.remote_session(index)?;
            (session.status == RemoteStatus::Connected).then_some((
                index,
                host.label.as_str(),
                session,
            ))
        })
        .collect();
    if connected.is_empty() {
        return Vec::new();
    }
    let several = connected.len() > 1;
    let mut controls = vec![text_field(
        state,
        kp,
        SettingsField::RemotePrompt,
        &tr("Ask the remote agent"),
        field_w,
    )];
    if let [(index, ..)] = connected.as_slice() {
        let index = *index;
        controls.push(action_button(
            state,
            kp,
            "remote.prompt.send",
            "Send",
            move |s| s.settings_remote_prompt(index),
        ));
    }
    let mut rows = vec![
        settings_group_marker_desc(
            "Remote agent",
            "Send prompts to the connected remote host and read its replies.",
        ),
        settings_action_row(
            cols,
            "Prompt",
            "Runs on the remote host through lumen remote; only the remote REPL commands are allowed.",
            controls,
        ),
    ];
    // With several hosts, sending and every reply name the host they belong to.
    for (index, label, session) in connected {
        if several {
            rows.push(settings_action_row(
                cols,
                label,
                &session.host,
                vec![named_button(
                    state,
                    kp,
                    &format!("remote.prompt.send.{index}"),
                    "Send",
                    format!("{} {label}", tr("Send")),
                    move |s| s.settings_remote_prompt(index),
                )],
            ));
        }
        if let Some(status) = &session.prompt_status {
            rows.push(settings_info_row(
                "Remote status",
                clip(status, MESSAGE_PREVIEW),
            ));
        }
        for message in session.messages.iter().rev().take(6) {
            let title = crate::view::i18n::tr_args(
                "korean.settings.remote",
                &[("role", crate::state::i18n::Arg::Str(&tr(&message.role)))],
            );
            rows.push(settings_info_row(
                &title,
                clip(&message.text, MESSAGE_PREVIEW),
            ));
        }
    }
    rows
}

fn clip(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max {
        trimmed.to_owned()
    } else {
        let mut out: String = trimmed.chars().take(max).collect();
        out.push('…');
        out
    }
}
/// Add remote host modal opened by the Add host actions.
pub(in crate::view) fn remote_dialog_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    use crate::view::theme::fg_text;
    use crate::view::widgets::{TextButtonTone, dialog_surface, modal_overlay, scrim, text_button};
    if !state.pane_prefs().remote_dialog_open {
        return None;
    }
    let panel_w = 440.0_f32.min(width - 32.0).max(280.0);
    let panel_h = 480.0_f32.min(height - 32.0).max(220.0);
    let x = ((width - panel_w) / 2.0).max(0.0);
    let y = ((height - panel_h) / 2.0).max(0.0);
    let inner_w = panel_w - 40.0;
    let editing = state.remote_hosts_ui().editing().is_some();
    let title = tr(if editing {
        "terminal_browser.ssh.edit_title"
    } else {
        "Add host"
    });
    let submit = tr(if editing { "Save" } else { "Add" });
    let header = row()
        .size(Size::Fixed(panel_w), Size::Fixed(52.0))
        .align(Align::Center)
        .padding(Edges::xy(20.0, 0.0))
        .child(
            El::text(title.clone(), FS_LG, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(22.0)),
        );
    let field_col = |label: &str, field: SettingsField, placeholder: &str, desc: &str| {
        let lines = crate::view::text::wrap_to_width(desc, 11.0, inner_w, false);
        let mut col_el = col()
            .size(Size::Fixed(inner_w), Size::Fixed(72.0))
            .gap(4.0)
            .child(
                El::text(label.to_owned(), FS_LABEL, crate::view::theme::muted())
                    .size(Size::Fixed(inner_w), Size::Fixed(18.0)),
            )
            .child(text_field(
                state,
                "remote.dialog.",
                field,
                placeholder,
                inner_w,
            ));
        if let Some(line) = lines.first() {
            col_el = col_el.child(
                El::text(line.clone(), FS_TINY, crate::view::theme::muted())
                    .size(Size::Fixed(inner_w), Size::Fixed(15.0)),
            );
        }
        col_el
    };
    let body = col()
        .size(Size::Fixed(panel_w), Size::Grow(1.0))
        .padding(Edges::xy(20.0, 0.0))
        .gap(4.0)
        .child(field_col(
            &tr("Label"),
            SettingsField::RemoteLabel,
            &tr("Build machine"),
            &tr("Shown in the list. Empty uses the address."),
        ))
        .child(field_col(
            &tr("Address"),
            SettingsField::RemoteHost,
            "build.internal",
            &tr("terminal_browser.ssh.address_desc"),
        ))
        .child(field_col(
            &tr("Port"),
            SettingsField::RemotePort,
            "22",
            &crate::view::i18n::tr_args(
                "terminal_browser.ssh.port_desc",
                &[(
                    "port",
                    crate::state::i18n::Arg::Str(&DEFAULT_REMOTE_PORT.to_string()),
                )],
            ),
        ))
        .child(field_col(
            &tr("terminal_browser.ssh.identity"),
            SettingsField::RemoteIdentity,
            "~/.ssh/id_ed25519",
            &tr("terminal_browser.ssh.identity_desc"),
        ))
        .child(field_col(
            &tr("terminal_browser.ssh.jump"),
            SettingsField::RemoteJump,
            "user@bastion",
            &tr("terminal_browser.ssh.jump_desc"),
        ));
    let footer = row()
        .size(Size::Fixed(panel_w), Size::Fixed(48.0))
        .align(Align::Center)
        .justify(Justify::End)
        .padding(Edges::xy(20.0, 0.0))
        .gap(8.0)
        .child(text_button(
            state,
            "settings.remote.dialog.cancel",
            &tr("Cancel"),
            TextButtonTone::Outline,
            13.0,
            32.0,
            64.0,
            |s| s.settings_remote_dialog_close(),
        ))
        .child(text_button(
            state,
            "settings.remote.dialog.add",
            &submit,
            TextButtonTone::Primary,
            13.0,
            32.0,
            64.0,
            |s| s.settings_remote_add(),
        ));
    let panel = dialog_surface("remote.dialog")
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(x, y)
        .gap(0.0)
        .child(header)
        .child(body)
        .child(footer);
    let scrim_el = scrim(
        "remote.dialog.scrim",
        &tr("Close"),
        width,
        height,
        140,
        |s: &mut State| s.settings_remote_dialog_close(),
    );
    Some(modal_overlay(width, height, scrim_el, panel))
}
