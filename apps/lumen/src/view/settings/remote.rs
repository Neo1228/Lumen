//! Remote hosts pane: the machines running `lumen remote` that this workspace connects to over
//! SSH. **Connect** opens a remote session through the user's `ssh` (host key verification and
//! ssh_config untouched): workspaces, a new chat or terminal there, the repository's changes and
//! an optional `-L` port forward to the remote companion. The remote file tree is in the sidebar.

use crate::icons::{self, AppIcon};
use crate::state::{DEFAULT_REMOTE_PORT, RemoteSession, RemoteStatus, RemoteTab, SettingsField};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, locked_button, named_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_info_row,
};
use crate::view::theme::{FS_LABEL, FS_TINY, FS_XL};
use crate::view::widgets::controls::{ButtonVariant, DIALOG_PAD, footer_button};
use crate::view::widgets::controls::{IconButtonSpec, icon_button};

/// Most remote folders listed for one host; the rest are counted.
const WORKSPACE_ROWS: usize = 40;
/// Most tailnet devices listed.
const TAILNET_ROWS: usize = 50;

pub(super) fn remote_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let hosts = state.remote_hosts();
    let mut rows = vec![settings_group_marker_desc(
        "Saved hosts",
        "terminal_browser.ssh.hosts_desc",
    )];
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
        // An idle host's status sits under its address; a session has rows of its own.
        let blocked = state.remote_host_blocked(host);
        let address = if state.remote_session(index).is_some() {
            host.ssh_command()
        } else {
            let status = tr(if blocked {
                "fixup.admin.not_allowed"
            } else {
                "Not connected"
            });
            format!("{} \u{b7} {status}", host.ssh_command())
        };
        let icon = |action: &str, verb: &str, icon: AppIcon, press: fn(&mut State, usize)| {
            let key = format!("{kp}remote.{action}.{index}");
            let name = format!("{} {}", tr(verb), host.label);
            icon_button(
                state,
                IconButtonSpec::new(&key, &name, icons::svg(icon)),
                move |s| press(s, index),
            )
        };
        let connect = if blocked {
            // Managed off: the controls say so instead of refusing on press.
            locked_button(
                state,
                &format!("{kp}settings.remote.connect.{index}"),
                "Connect",
            )
        } else {
            named_button(
                state,
                kp,
                &format!("remote.connect.{index}"),
                "Connect",
                format!("{} {}", tr("Connect"), host.label),
                move |s| s.settings_remote_connect(index),
            )
        };
        let row = settings_action_row(
            cols,
            &host.label,
            &address,
            vec![
                connect,
                if blocked {
                    let key = format!("{kp}remote.test.{index}");
                    let name = format!("{} {}", tr("terminal_browser.remote.test"), host.label);
                    icon_button(
                        state,
                        IconButtonSpec::new(&key, &name, icons::svg(AppIcon::Plug)).enabled(false),
                        |_| {},
                    )
                } else {
                    icon(
                        "test",
                        "terminal_browser.remote.test",
                        AppIcon::Plug,
                        |s, at| {
                            s.remote_panel_open(at, RemoteTab::Setup);
                        },
                    )
                },
                icon(
                    "edit",
                    "terminal_browser.ssh.edit",
                    AppIcon::Pencil,
                    |s, at| {
                        s.settings_remote_edit(at);
                    },
                ),
                icon("remove", "Remove", AppIcon::Trash, |s, at| {
                    s.settings_remote_remove(at);
                }),
            ],
        );
        rows.push(if index == 0 {
            anchored(state, kp, "remote-hosts", row)
        } else {
            row
        });
        if let Some(session) = state.remote_session(index) {
            rows.extend(session_rows(state, cols, kp, index, host, session));
        }
    }
    rows.push(anchored(
        state,
        kp,
        "remote-add",
        settings_action_row(
            cols,
            "settings_a.remote.add_host",
            "",
            vec![action_button(
                state,
                kp,
                "remote.add.host",
                "settings_a.remote.add_host",
                |s: &mut State| s.settings_remote_focus_add(),
            )],
        ),
    ));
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
    rows.extend(tailnet_rows(state, cols, kp));
    rows.push(anchored(
        state,
        kp,
        "remote-ssh-keys",
        settings_info_row(
            "settings_a.remote.ssh_keys",
            tr("settings_a.remote.ssh_keys_desc"),
        ),
    ));
    rows
}

/// Computers of the tailnet that can be saved as hosts.
fn tailnet_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let busy = state.remote_tailnet_busy();
    let found = state.remote_tailnet();
    let description = if busy {
        tr("platform_cli.tailscale.devices.searching")
    } else if let Some(problem) = state.remote_tailnet_problem() {
        problem
    } else if found.is_some_and(|status| status.peers.is_empty()) {
        tr("platform_cli.tailscale.devices.none")
    } else {
        tr("platform_cli.tailscale.devices.desc")
    };
    let mut rows = vec![anchored(
        state,
        kp,
        "remote-tailnet",
        settings_action_row(
            cols,
            "platform_cli.tailscale.devices.title",
            &description,
            vec![action_button(
                state,
                kp,
                "remote.tailnet.find",
                "platform_cli.tailscale.devices.find",
                State::remote_tailnet_find,
            )],
        ),
    )];
    let peers = found.map_or(&[][..], |status| status.peers.as_slice());
    for (index, peer) in peers.iter().take(TAILNET_ROWS).enumerate() {
        let address = peer
            .address(found.is_some_and(|status| status.magic_dns_enabled))
            .unwrap_or_default();
        let presence = tr(if peer.online {
            "platform_cli.tailscale.devices.online"
        } else {
            "platform_cli.tailscale.devices.offline"
        });
        let mut detail = format!("{address} \u{b7} {} \u{b7} {presence}", peer.os);
        if peer.tailscale_ssh {
            detail.push_str(" \u{b7} Tailscale SSH");
        }
        let key = format!("{kp}settings.remote.tailnet.add.{index}");
        let name = format!("{} {}", tr("Add"), peer.name);
        rows.push(settings_action_row(
            cols,
            &peer.name,
            &detail,
            vec![named_button(
                state,
                &key,
                &format!("remote.tailnet.add.{index}"),
                "Add",
                name,
                move |s| s.remote_tailnet_add(index),
            )],
        ));
    }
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
                &format!("remote.chat.{index}"),
                "New session",
                format!("{} {}", tr("New session"), host.label),
                move |s| s.remote_new_chat(index),
            ),
            named_button(
                state,
                kp,
                &format!("remote.search.{index}"),
                "terminal_browser.remote.search",
                format!("{} {}", tr("terminal_browser.remote.search"), host.label),
                move |s| s.remote_panel_open(index, RemoteTab::Files),
            ),
            named_button(
                state,
                kp,
                &format!("remote.changes.{index}"),
                "Changes",
                format!("{} {}", tr("Changes"), host.label),
                move |s| s.remote_panel_open(index, RemoteTab::Changes),
            ),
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
            for (ws_index, workspace) in session.workspaces.iter().take(WORKSPACE_ROWS).enumerate()
            {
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
            if session.workspaces.len() > WORKSPACE_ROWS {
                rows.push(settings_info_row(
                    "Remote workspace",
                    crate::view::i18n::tr_args(
                        "terminal_browser.remote.more",
                        &[(
                            "n",
                            crate::state::i18n::Arg::Usize(
                                session.workspaces.len() - WORKSPACE_ROWS,
                            ),
                        )],
                    ),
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
    let (description, controls) = match session.forward_url() {
        Some(url) => (
            url.to_owned(),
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

/// A question `ssh` asks (passphrase, password, new host key), answered in the window.
fn askpass_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    use crate::view::terminal_browser_parts::dialog_kit::{
        FIELD_BLOCK_H, PAD, button, field, footer, frame, panel_height, stacked,
    };
    use crate::view::theme::{FS_SMALL, fg_text, muted};
    let question = state.askpass_prompt()?;
    let panel_w = 440.0_f32.min(width - 32.0).max(280.0);
    let inner = panel_w - 2.0 * PAD - 2.0;
    let title = crate::view::i18n::tr("terminal_browser.remote.askpass_title");
    // The whole question shows: a host key prompt ends with the fingerprint to compare.
    let lines = crate::view::text::wrap_to_width(&question.prompt, FS_SMALL, inner, false);
    let shown = lines.len().clamp(1, 10);
    let line_h = (FS_SMALL * 1.35).ceil();
    let text_h = 30.0 + line_h * shown as f32;
    let text = col()
        .size(Size::Fixed(inner), Size::Fixed(text_h))
        .gap(4.0)
        .child(
            El::text(title.clone(), FS_XL, fg_text())
                .semibold()
                .size(Size::Fixed(inner), Size::Fixed(26.0)),
        )
        .child(
            El::text(question.prompt.clone(), FS_SMALL, muted())
                .wrap()
                .max_lines(shown as u16)
                .size(Size::Fixed(inner), Size::Fixed(line_h * shown as f32)),
        );
    let input = field(
        state,
        "remote.askpass.input",
        &crate::view::i18n::tr("terminal_browser.remote.askpass_answer"),
        &question.shown(),
        "",
        inner,
        |s, text| s.askpass_set_input(text),
        |s| s.askpass_answer(true),
    );
    let (buttons, buttons_h) = footer(
        vec![
            button(
                state,
                "remote.askpass.cancel",
                &tr("Cancel"),
                false,
                true,
                |s: &mut State| s.askpass_answer(false),
            ),
            button(
                state,
                "remote.askpass.send",
                &tr("Send"),
                true,
                true,
                |s: &mut State| s.askpass_answer(true),
            ),
        ],
        inner,
    );
    let panel_h = panel_height(&[text_h, FIELD_BLOCK_H, buttons_h]);
    Some(frame(
        "remote.askpass.scrim",
        &title,
        stacked("remote.askpass", vec![text, input, buttons]),
        (panel_w, panel_h),
        (width, height),
        |s: &mut State| s.askpass_answer(false),
    ))
}

/// Add remote host modal opened by the Add host actions, or the question `ssh` is asking.
pub(in crate::view) fn remote_dialog_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    use crate::view::theme::fg_text;
    use crate::view::widgets::{dialog_surface, modal_overlay, scrim};
    if let Some(dialog) = askpass_overlay(state, width, height) {
        return Some(dialog);
    }
    if let Some(dialog) = crate::view::terminal_browser_parts::remote_panel::remote_panel_overlay(
        state, width, height,
    ) {
        return Some(dialog);
    }
    if !state.pane_prefs().remote_dialog_open {
        return None;
    }
    let panel_w = 440.0_f32.min(width - 32.0).max(280.0);
    let panel_h = 532.0_f32.min(height - 32.0).max(220.0);
    let x = ((width - panel_w) / 2.0).max(0.0);
    let y = ((height - panel_h) / 2.0).max(0.0);
    let inner_w = panel_w - 2.0 * DIALOG_PAD;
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
        .padding(Edges::xy(DIALOG_PAD, 0.0))
        .child(
            El::text(title.clone(), FS_XL, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(26.0)),
        )
        .child(crate::view::widgets::controls::dialog_close(
            state,
            "settings.remote.dialog.close",
            &tr("Close"),
            |s| s.settings_remote_dialog_close(),
        ));
    let field_col = |label: &str, field: SettingsField, placeholder: &str, desc: &str| {
        let lines = crate::view::text::wrap_to_width(desc, 11.0, inner_w, false);
        let mut col_el = col()
            // Label, field and hint at their own heights, so the next label keeps its gap.
            .size(Size::Fixed(inner_w), Size::Fixed(77.0))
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
        .padding(Edges::xy(DIALOG_PAD, 0.0))
        .gap(7.0)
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
        .size(Size::Fixed(panel_w), Size::Fixed(64.0))
        .align(Align::Center)
        .justify(Justify::End)
        .padding(Edges::xy(DIALOG_PAD, 0.0))
        .gap(8.0)
        .child(footer_button(
            state,
            "settings.remote.dialog.cancel",
            &tr("Cancel"),
            ButtonVariant::Outline,
            true,
            |s| s.settings_remote_dialog_close(),
        ))
        .child(footer_button(
            state,
            "settings.remote.dialog.add",
            &submit,
            ButtonVariant::Primary,
            true,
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
