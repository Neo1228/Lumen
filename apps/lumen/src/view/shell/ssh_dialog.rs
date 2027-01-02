//! "Add SSH host" dialog drawn over the SSH status popover.

use crate::theme_tokens::SPACE_MD;
use lumen_state::{SshField, SshForm, SshFormError};

use crate::state::State;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::shell::dialog_kit::{
    FIELD_BLOCK_H, PAD, button, capped_dialog_error, field, footer, frame, panel_height, stacked,
    title_block,
};

const W: f32 = crate::view::widgets::frame::DialogWidth::Form.px();
const INNER: f32 = W - 2.0 * PAD - 2.0;

fn error_text(error: &SshFormError) -> String {
    tr(match error {
        SshFormError::HostRequired => "terminal_browser.ssh.err_host",
        SshFormError::PortRange => "terminal_browser.ssh.err_port",
        SshFormError::Duplicate => "terminal_browser.ssh.err_duplicate",
        SshFormError::Full => "terminal_browser.ssh.err_full",
    })
}

/// The dialog and its scrim.
pub(in crate::view) fn overlay(state: &State, form: &SshForm, width: f32, height: f32) -> El {
    let title = tr("terminal_browser.ssh.title");
    let (title_el, title_h) = title_block(&title, &tr("terminal_browser.ssh.desc"), INNER);
    let fields_h = 3.0 * FIELD_BLOCK_H + 2.0 * 8.0;
    let fields = col()
        .gap(SPACE_MD)
        .size(Size::Fixed(INNER), Size::Fixed(fields_h))
        .child(field(
            state,
            "ssh.add.host",
            &tr("terminal_browser.ssh.host"),
            &form.host,
            "build.internal",
            INNER,
            |s, text| s.ssh_add_set(SshField::Host, text),
            |s| s.ssh_add_submit(),
        ))
        .child(field(
            state,
            "ssh.add.port",
            &tr("terminal_browser.ssh.port"),
            &form.port,
            "22",
            INNER,
            |s, text| s.ssh_add_set(SshField::Port, text),
            |s| s.ssh_add_submit(),
        ))
        .child(field(
            state,
            "ssh.add.label",
            &tr("terminal_browser.ports.label_optional"),
            &form.label,
            &tr("terminal_browser.ssh.label_hint"),
            INNER,
            |s, text| s.ssh_add_set(SshField::Label, text),
            |s| s.ssh_add_submit(),
        ));
    let mut blocks = vec![title_el, fields];
    let mut heights = vec![title_h, fields_h];
    if let Some(error) = &form.error {
        let (el, h) = capped_dialog_error(&error_text(error), INNER);
        blocks.push(el);
        heights.push(h);
    }
    let (buttons, buttons_h) = footer(
        vec![
            button(
                state,
                "ssh.add.cancel",
                &tr("terminal_browser.ports.cancel"),
                false,
                true,
                |s: &mut State| s.ssh_add_close(),
            ),
            button(
                state,
                "ssh.add.submit",
                &tr("terminal_browser.ssh.add"),
                true,
                !form.host.trim().is_empty(),
                |s: &mut State| s.ssh_add_submit(),
            ),
        ],
        INNER,
    );
    blocks.push(buttons);
    heights.push(buttons_h);
    frame(
        "ssh.add.scrim",
        &title,
        stacked("ssh.add", blocks),
        (W, panel_height(&heights)),
        (width, height),
        |s: &mut State| s.ssh_add_close(),
    )
}
