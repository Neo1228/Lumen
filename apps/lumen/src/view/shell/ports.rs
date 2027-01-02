//! Port details and the SSH port forward form, drawn instead of the Ports list: a centred 340px
//! dialog over the same scrim.

use crate::theme_tokens::SPACE_MD;
use lumen_state::PortView;
use lumen_state::{ForwardError, ForwardField, ForwardForm, PortsDialog};

use crate::state::State;
use crate::view::dialog_scroll::{Fitted, fit_panel};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::dialog_kit::{
    FIELD_BLOCK_H, PAD, button, capped_dialog_error, field, footer, frame, panel_height, stacked,
    title_block,
};
use crate::view::text::fit_text;
use crate::view::theme::{FS_SMALL, LINE_H_SMALL, SPACE_LG, fg_text, muted};
use lumen_i18n::Arg;

/// The dialog width, border included.
pub(in crate::view) const W: f32 = crate::view::widgets::frame::DialogWidth::Confirm.px();
const INNER: f32 = W - 2.0 * PAD - 2.0;
/// Width of the term column of the details list.
const TERM_W: f32 = 88.0;
const TERM_GAP: f32 = SPACE_LG;

/// The dialog and its scrim, centred in the window.
pub(in crate::view) fn overlay(state: &State, dialog: &PortsDialog, width: f32, height: f32) -> El {
    let (panel, panel_h, label) = match dialog {
        PortsDialog::Details(view) => {
            let (panel, h) = details_panel(state, view);
            (panel, h, tr("terminal_browser.ports.act_details"))
        }
        PortsDialog::Forward(form) => {
            let (panel, h) = forward_panel(state, form);
            let key = if form.editing.is_some() {
                "terminal_browser.ports.fwd_edit_title"
            } else {
                "terminal_browser.ports.fwd_title"
            };
            (panel, h, tr(key))
        }
    };
    let Fitted { panel, panel_h, .. } =
        fit_panel(state, "ports.dialog", panel, W, panel_h, height, (1, 1));
    frame(
        "ports.dialog.scrim",
        &label,
        panel,
        (W, panel_h),
        (width, height),
        |s: &mut State| {
            s.ports_dialog_close();
        },
    )
}

fn details_panel(state: &State, view: &PortView) -> (El, f32) {
    let port = view.port.to_string();
    let title = tr_args(
        "terminal_browser.ports.details_title",
        &[("port", Arg::Str(&port))],
    );
    let description = format!("{} · localhost:{port}", view.process); // i18n-ignore
    let (title_el, title_h) = title_block(&title, &description, INNER);
    let rows: Vec<(String, String)> = vec![
        (
            tr("terminal_browser.ports.d_address"),
            format!("http://localhost:{port}"),
        ),
        (
            tr("terminal_browser.ports.d_bind"),
            format!("{}:{port}", view.address),
        ),
        (
            tr("terminal_browser.ports.d_kind"),
            tr("terminal_browser.ports.d_kind_workspace"),
        ),
        (tr("terminal_browser.ports.d_protocol"), "TCP".to_owned()), // i18n-ignore
        (
            tr("terminal_browser.ports.d_process"),
            if view.process.is_empty() {
                tr("terminal_browser.ports.d_unknown")
            } else {
                view.process.clone()
            },
        ),
        (tr("terminal_browser.ports.d_pid"), view.pid.to_string()),
        (
            tr("terminal_browser.ports.d_workspace"),
            view.workspace.clone(),
        ),
        (
            tr("terminal_browser.ports.d_evidence"),
            tr("terminal_browser.ports.d_evidence_cwd"),
        ),
    ];
    let value_w = INNER - TERM_W - TERM_GAP;
    let mut list = col().gap(SPACE_MD);
    let list_h = 16.0 * rows.len() as f32 + 8.0 * (rows.len() as f32 - 1.0);
    for (term, value) in rows {
        list = list.child(
            row()
                .gap(TERM_GAP)
                .size(Size::Fixed(INNER), Size::Fixed(LINE_H_SMALL))
                .child(
                    El::text(fit_text(&term, FS_SMALL, TERM_W, false), FS_SMALL, muted())
                        .size(Size::Fixed(TERM_W), Size::Fixed(LINE_H_SMALL)),
                )
                .child(
                    El::text(
                        fit_text(&value, FS_SMALL, value_w, false),
                        FS_SMALL,
                        fg_text(),
                    )
                    .size(Size::Fixed(value_w), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    }
    let list = list.size(Size::Fixed(INNER), Size::Fixed(list_h));
    let (buttons, buttons_h) = footer(
        vec![
            button(
                state,
                "ports.dialog.copy",
                &tr("terminal_browser.ports.copy_details"),
                false,
                true,
                |s: &mut State| s.ports_copy_details(),
            ),
            button(
                state,
                "ports.dialog.close",
                &tr("terminal_browser.ports.close"),
                true,
                true,
                |s: &mut State| {
                    s.ports_dialog_close();
                },
            ),
        ],
        INNER,
    );
    let height = panel_height(&[title_h, list_h, buttons_h]);
    (
        stacked("ports.dialog", vec![title_el, list, buttons]),
        height,
    )
}

fn forward_error_text(error: &ForwardError) -> String {
    match error {
        ForwardError::RemotePortRange => tr("terminal_browser.ports.err_remote"),
        ForwardError::LocalPortRange => tr("terminal_browser.ports.err_local"),
        ForwardError::PortInUse(port) => tr_args(
            "terminal_browser.ports.err_in_use",
            &[("port", Arg::Str(&port.to_string()))],
        ),
        ForwardError::Privileged(port) => tr_args(
            "terminal_browser.ports.err_privileged",
            &[("port", Arg::Str(&port.to_string()))],
        ),
        ForwardError::NoHost => tr("terminal_browser.ports.err_no_host"),
        ForwardError::BadHost => tr("terminal_browser.ports.err_host"),
        ForwardError::Failed(message) => message.clone(),
    }
}

fn forward_panel(state: &State, form: &ForwardForm) -> (El, f32) {
    let editing = form.editing.is_some();
    let title = tr(if editing {
        "terminal_browser.ports.fwd_edit_title"
    } else {
        "terminal_browser.ports.fwd_title"
    });
    let mut description = tr(if editing {
        "terminal_browser.ports.fwd_edit_desc"
    } else {
        "terminal_browser.ports.fwd_desc"
    });
    if let Some(host) = state.ports_forward_host() {
        description = format!(
            "{description} {}", // i18n-ignore
            tr_args(
                "terminal_browser.ports.fwd_via",
                &[("host", Arg::Str(&host))]
            )
        );
    }
    let (title_el, title_h) = title_block(&title, &description, INNER);
    let fields = col()
        .gap(SPACE_MD)
        .size(
            Size::Fixed(INNER),
            Size::Fixed(4.0 * FIELD_BLOCK_H + 3.0 * 8.0),
        )
        .child(field(
            state,
            "ports.fwd.remote",
            &tr("terminal_browser.ports.remote_port"),
            &form.remote_port,
            "3000",
            INNER,
            |s, text| s.ports_forward_set(ForwardField::RemotePort, text),
            |s| s.ports_forward_submit(),
        ))
        .child(field(
            state,
            "ports.fwd.local",
            &tr("terminal_browser.ports.local_port"),
            &form.local_port,
            &tr("terminal_browser.ports.same_as_remote"),
            INNER,
            |s, text| s.ports_forward_set(ForwardField::LocalPort, text),
            |s| s.ports_forward_submit(),
        ))
        .child(field(
            state,
            "ports.fwd.host",
            &tr("terminal_browser.ports.remote_host"),
            &form.remote_host,
            "localhost",
            INNER,
            |s, text| s.ports_forward_set(ForwardField::RemoteHost, text),
            |s| s.ports_forward_submit(),
        ))
        .child(field(
            state,
            "ports.fwd.label",
            &tr("terminal_browser.ports.label_optional"),
            &form.label,
            "dev-server",
            INNER,
            |s, text| s.ports_forward_set(ForwardField::Label, text),
            |s| s.ports_forward_submit(),
        ));
    let fields_h = 4.0 * FIELD_BLOCK_H + 3.0 * 8.0;
    let mut blocks = vec![title_el, fields];
    let mut heights = vec![title_h, fields_h];
    // With several saved hosts, the description names the chosen one and this moves on.
    if state.ports_forward_has_choice() {
        let (line, line_h) = footer(
            vec![button(
                state,
                "ports.fwd.change_host",
                &tr("terminal_browser.ports.change_host"),
                false,
                true,
                |s: &mut State| s.ports_forward_next_host(),
            )],
            INNER,
        );
        blocks.push(line);
        heights.push(line_h);
    }
    if let Some(error) = &form.error {
        let (el, h) = capped_dialog_error(&forward_error_text(error), INNER);
        blocks.push(el);
        heights.push(h);
    }
    let (buttons, buttons_h) = footer(
        vec![
            button(
                state,
                "ports.fwd.cancel",
                &tr("terminal_browser.ports.cancel"),
                false,
                true,
                |s: &mut State| {
                    s.ports_dialog_close();
                },
            ),
            button(
                state,
                "ports.fwd.submit",
                &tr(if editing {
                    "terminal_browser.ports.save"
                } else {
                    "terminal_browser.ports.forward_go"
                }),
                true,
                !form.remote_port.is_empty(),
                |s: &mut State| s.ports_forward_submit(),
            ),
        ],
        INNER,
    );
    blocks.push(buttons);
    heights.push(buttons_h);
    (stacked("ports.dialog", blocks), panel_height(&heights))
}
