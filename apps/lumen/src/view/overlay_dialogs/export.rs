//! The export dialog.

use super::*;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_XS};
use crate::view::theme::{
    CONTROL_COMPACT, FS_BODY, FS_CAPTION, FS_SMALL, LINE_H_BODY, LINE_H_SMALL, RADIUS_SM, fg_body,
};
use crate::view::widgets::line_label;

// ---- session export ----------------------------------------------------------------

pub(super) fn export_overlay(state: &State, export: &ExportDialog, width: f32, height: f32) -> El {
    let panel_w = crate::view::widgets::frame::DialogWidth::Form.fit(width);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("overlay.export.title");
    let title = fit_text(&export.title, FS_BODY, inner_w, true);
    let messages = tr_args(
        "a11y_i18n.plural.overlay.export.messages",
        &[("count", Arg::Usize(export.messages))],
    );
    let chars = tr_args(
        "a11y_i18n.plural.overlay.export.characters",
        &[("count", Arg::Usize(export.characters))],
    );
    let path_lines = wrap_path(&export.path, FS_CAPTION, inner_w - 24.0);
    let path_h = (path_lines.len() as f32 * 16.0 + 16.0).min(80.0);
    let note = tr("overlay.export.note");
    let (note_el, note_h) = wrapped_lines(&note, FS_SMALL, muted(), inner_w, LINE_H_SMALL);
    let panel_h = (2.0 * PANEL_PAD
        + 24.0
        + 8.0
        + 20.0
        + 8.0
        + 20.0
        + 8.0
        + 20.0
        + 8.0
        + path_h
        + 8.0
        + note_h
        + 8.0
        + 24.0
        + 12.0
        + BUTTON_H
        + 12.0)
        .min((height - 48.0).max(220.0));
    let mut path_col = col()
        .size(Size::Fixed(inner_w), Size::Fixed(path_h))
        .fill(t().surface)
        .border(over(t().border_raised, t().surface), 1.0)
        .radius(RADIUS_SM)
        .padding(edges(SPACE_MD, SPACE_XS, SPACE_MD, SPACE_XS))
        .gap(0.0);
    for line in path_lines.iter().take(4) {
        path_col = path_col.child(
            El::mono(line.clone(), FS_CAPTION, muted())
                .size(Size::Fixed(inner_w - 24.0), Size::Fixed(LINE_H_SMALL)),
        );
    }
    let panel = dialog_surface("export.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(SPACE_MD)
        .child(title_line(&label, inner_w))
        .child(fixed_label_medium(&title, FS_BODY, fg_text(), LINE_H_BODY))
        .child(fixed_label(&messages, FS_SMALL, muted(), LINE_H_SMALL))
        .child(fixed_label(&chars, FS_SMALL, muted(), LINE_H_SMALL))
        .child(path_col)
        .child(note_el)
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_COMPACT))
                .gap(SPACE_LG)
                .align(Align::Center)
                .child(switch_control(
                    state,
                    "export.redact",
                    &tr("chat_agents.ux.export.redact"),
                    export.redact,
                    |s: &mut State, _| s.export_toggle_redact(),
                ))
                .child(line_label(
                    &fit_text(
                        &tr("chat_agents.ux.export.redact"),
                        FS_SMALL,
                        inner_w - 56.0,
                        false,
                    ),
                    FS_SMALL,
                    fg_body(),
                )),
        )
        .child(spacer())
        .child(footer_row(
            inner_w,
            vec![
                spacer(),
                dialog_button(
                    state,
                    "export.cancel",
                    &tr("overlay.action.cancel"),
                    ButtonTone::Outline,
                    false,
                    |s: &mut State| s.export_cancel(),
                ),
                dialog_button(
                    state,
                    "export.share",
                    &tr("overlay.export.share"),
                    ButtonTone::Outline,
                    false,
                    |s: &mut State| {
                        s.share_active_session();
                    },
                ),
                dialog_button(
                    state,
                    "export.accept",
                    &tr("overlay.export.confirm"),
                    ButtonTone::Primary,
                    false,
                    |s: &mut State| s.export_accept(),
                ),
            ],
        ));
    modal_frame(
        "export.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.export_cancel(),
    )
}
