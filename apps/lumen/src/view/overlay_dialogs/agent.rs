//! Agent hook consent and agent command dialogs.

use super::*;
use crate::theme_tokens::{SPACE_LG, SPACE_MD};
use crate::view::theme::{
    CONTROL_COMPACT, FS_SMALL, FS_TITLE, LINE_H_SMALL, RADIUS_SM, divider, yellow,
};

/// Consent for managed agent status hooks: no third-party config is written before this.
pub(super) fn agent_hooks_consent_overlay(state: &State, width: f32, height: f32) -> El {
    let panel_w = crate::view::widgets::frame::DialogWidth::Form.fit(width);
    let inner_w = panel_w - 2.0 * PANEL_PAD;
    let title = tr("overlay.agent_hooks.title");
    let body = tr("overlay.agent_hooks.body");
    let (body_el, body_h) = wrapped_lines(&body, FS_SMALL, muted(), inner_w, LINE_H_SMALL);
    let content_h = 20.0 + DIALOG_GAP + body_h + DIALOG_GAP + 16.0 + BUTTON_H;
    let panel_h = snap4(content_h + 2.0 * PANEL_PAD + 2.0);
    let cancel = dialog_button(
        state,
        "agent_hooks.cancel",
        &tr("overlay.agent_hooks.cancel"),
        ButtonTone::Outline,
        false,
        |s: &mut State| s.agent_status_cancel_consent(),
    );
    let confirm = dialog_button(
        state,
        "agent_hooks.confirm",
        &tr("overlay.agent_hooks.confirm"),
        ButtonTone::Primary,
        true,
        |s: &mut State| s.agent_status_confirm_hooks(),
    );
    let content = col()
        .size(Size::Fixed(inner_w), Size::Grow(1.0))
        .gap(DIALOG_GAP)
        .child(
            El::text(
                fit_text(&title, FS_TITLE, inner_w, true),
                FS_TITLE,
                fg_text(),
            )
            .semibold()
            .key("frame.title")
            .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_COMPACT)),
        )
        .child(body_el)
        .child(spacer())
        .child(
            row()
                .key("frame.footer")
                .size(Size::Fixed(inner_w), Size::Fixed(BUTTON_H))
                .gap(DIALOG_GAP)
                .align(Align::Center)
                .child(spacer())
                .child(cancel)
                .child(confirm),
        );
    let panel = dialog_surface("agent_hooks.dialog")
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .padding(edges(PANEL_PAD, PANEL_PAD, PANEL_PAD, PANEL_PAD))
        .child(content);
    modal_frame(
        "agent_hooks.scrim",
        &title,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.agent_status_cancel_consent(),
    )
}

/// Confirmation of an agent install or update: the exact command, then Run / Cancel. Nothing
/// runs before Run.
pub(super) fn agent_command_overlay(
    state: &State,
    prompt: &crate::state::AgentCommandPrompt,
    width: f32,
    height: f32,
) -> El {
    use crate::state::AgentCommandKind as CommandKind;
    let panel_w = crate::view::widgets::frame::DialogWidth::Form.fit(width);
    let inner_w = panel_w - 2.0 * PANEL_PAD;
    let title = tr_args(
        match prompt.kind {
            CommandKind::Install => "overlay.agent_command.title_install",
            CommandKind::Update => "overlay.agent_command.title_update",
        },
        &[("name", Arg::Str(&prompt.name))],
    );
    let (body_el, body_h) = wrapped_lines(
        &tr("overlay.agent_command.body"),
        FS_SMALL,
        muted(),
        inner_w,
        LINE_H_SMALL,
    );
    // The command, hard-wrapped so every character of it is on screen.
    let command_lines = wrap_mono(&prompt.command, FS_SMALL, inner_w - 24.0);
    let line_h = LINE_H_SMALL;
    let command_h = command_lines.len() as f32 * line_h + 20.0;
    let mut command_col = col()
        .size(Size::Fixed(inner_w - 24.0), Size::Grow(1.0))
        .gap(0.0);
    for line in &command_lines {
        command_col = command_col.child(
            El::mono(line.clone(), FS_SMALL, fg_text())
                .size(Size::Fixed(inner_w - 24.0), Size::Fixed(line_h)),
        );
    }
    let command_box = row()
        .key("agent_command.command")
        .role("text")
        .label(prompt.command.clone())
        .size(Size::Fixed(inner_w), Size::Fixed(command_h))
        .fill(t().surface)
        .border(divider(), 1.0)
        .radius(RADIUS_SM)
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
        .child(command_col);
    let (shell_el, shell_h) = if prompt.via_shell {
        wrapped_lines(
            &tr("overlay.agent_command.via_shell"),
            FS_SMALL,
            yellow(),
            inner_w,
            LINE_H_SMALL,
        )
    } else {
        (col().size(Size::Fixed(inner_w), Size::Fixed(0.0)), 0.0)
    };
    let gaps = if prompt.via_shell { 4.0 } else { 3.0 } * DIALOG_GAP;
    let content_h = 20.0 + body_h + command_h + shell_h + BUTTON_H + gaps;
    let panel_h = snap4(content_h + 2.0 * PANEL_PAD + 2.0).min(height - 32.0);
    let cancel = dialog_button(
        state,
        "agent_command.cancel",
        &tr("overlay.action.cancel"),
        ButtonTone::Outline,
        false,
        |s: &mut State| s.agent_command_cancel(),
    );
    let run = dialog_button(
        state,
        "agent_command.run",
        &tr("overlay.agent_command.run"),
        ButtonTone::Primary,
        true,
        |s: &mut State| s.agent_command_confirm(),
    );
    let mut content = col()
        .size(Size::Fixed(inner_w), Size::Grow(1.0))
        .gap(DIALOG_GAP)
        .child(
            El::text(
                fit_text(&title, FS_TITLE, inner_w, true),
                FS_TITLE,
                fg_text(),
            )
            .semibold()
            .key("frame.title")
            .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_COMPACT)),
        )
        .child(body_el)
        .child(command_box);
    if prompt.via_shell {
        content = content.child(shell_el);
    }
    content = content.child(spacer()).child(
        row()
            .key("frame.footer")
            .size(Size::Fixed(inner_w), Size::Fixed(BUTTON_H))
            .gap(DIALOG_GAP)
            .align(Align::Center)
            .child(spacer())
            .child(cancel)
            .child(run),
    );
    let panel = dialog_surface("agent_command.dialog")
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .padding(edges(PANEL_PAD, PANEL_PAD, PANEL_PAD, PANEL_PAD))
        .child(content);
    modal_frame(
        "agent_command.scrim",
        &tr("overlay.agent_command.dialog"),
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.agent_command_cancel(),
    )
}
