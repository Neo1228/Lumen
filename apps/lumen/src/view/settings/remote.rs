//! Remote hosts pane: the `lumen remote` servers this machine connects to over SSH. A saved host
//! gives a one-press ssh command for the terminal.

use crate::state::{DEFAULT_REMOTE_PORT, SettingsField};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, named_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_info_row,
};

pub(super) fn remote_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let field_w = if cols.stacked {
        (cols.content_w - 8.0 - 56.0).max(80.0)
    } else {
        214.0 + 40.0
    };
    let hosts = state.remote_hosts();
    let mut rows = vec![settings_group_marker("Saved hosts")];
    if hosts.is_empty() {
        rows.push(anchored(
            state,
            kp,
            "remote-hosts",
            settings_info_row(
                "No saved hosts",
                "Add the address of a machine running lumen remote to connect from the terminal."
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
                    &format!("remote.connect.{index}"),
                    "Connect",
                    format!("{} {}", tr("Connect"), host.label),
                    move |s| s.settings_remote_connect(index),
                ),
                named_button(
                    state,
                    kp,
                    &format!("remote.copy.{index}"),
                    "Copy",
                    format!("{} {}", tr("Copy"), host.label),
                    move |s| s.settings_remote_copy(index),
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
    }
    rows.push(settings_group_marker("Add host"));
    rows.push(anchored(
        state,
        kp,
        "remote-add",
        settings_action_row(
            cols,
            "Label",
            "Shown in the list. Empty uses the address.",
            vec![text_field(
                state,
                kp,
                SettingsField::RemoteLabel,
                "Build machine",
                field_w,
            )],
        ),
    ));
    rows.push(settings_action_row(
        cols,
        "Address",
        "Host name or IP address of the machine running lumen remote.",
        vec![text_field(
            state,
            kp,
            SettingsField::RemoteHost,
            "build.internal",
            field_w,
        )],
    ));
    rows.push(settings_action_row(
        cols,
        "Port",
        &format!("{} {DEFAULT_REMOTE_PORT}.", tr("Empty uses")),
        vec![text_field(
            state,
            kp,
            SettingsField::RemotePort,
            &DEFAULT_REMOTE_PORT.to_string(),
            field_w,
        )],
    ));
    rows.push(settings_action_row(
        cols,
        "Save host",
        "Adds it to the list above.",
        vec![action_button(state, kp, "remote.add", "Add", |s| {
            s.settings_remote_add();
        })],
    ));
    rows
}
