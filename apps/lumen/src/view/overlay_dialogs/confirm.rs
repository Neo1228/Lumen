//! Confirm and rename dialogs.

use super::*;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_SM};
use crate::view::dialog_scroll::scroll_body;
use crate::view::theme::{
    CONTROL_LARGE, FS_BODY, FS_SMALL, FS_TITLE, ICON_LG, ICON_MD, ICON_XL, LINE_H_BODY, RADIUS_MD,
    RADIUS_SM, SPACE_XS, red, yellow,
};
use crate::view::widgets::line_label;

// ---- confirmation ------------------------------------------------------------------

pub(super) fn confirm_checkbox(state: &State, confirm: &ConfirmState) -> El {
    let focused = confirm.focus == ConfirmFocus::DontAsk;
    let hovered = state.input().hovered == Some("confirm.dont_ask");
    let boxed = checkbox(confirm.dont_ask, false);
    crate::view::widgets::press::Pressable::new("confirm.dont_ask", tr("overlay.confirm.dont_ask"))
        .rest(if focused || hovered {
            fg_u8(if t().dark { 20 } else { 12 })
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .role("checkbox")
                .control()
                .checked(confirm.dont_ask)
                .size(
                    Size::Fixed(snap4(
                        16.0 + 8.0
                            + text_width_px(&tr("overlay.confirm.dont_ask"), FS_BODY, false)
                            + 8.0,
                    )),
                    Size::Fixed(24.0),
                )
                .radius(RADIUS_SM)
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(boxed)
                .child(line_label(
                    &tr("overlay.confirm.dont_ask"),
                    FS_BODY,
                    muted(),
                )),
            |s: &mut State| {
                s.confirm_toggle_dont_ask();
                s.confirm_set_focus(ConfirmFocus::DontAsk);
            },
        )
}

/// What deleting would lose: every part is read whole, the headline and each note on its own
/// lines, because this is the text the decision rests on.
pub(super) fn confirm_warning_row(warning: &str, inner_w: f32) -> (El, f32) {
    let (head, note) = warning.split_once(" · ").unwrap_or((warning, ""));
    let room = (inner_w - ICON_LG - 6.0).max(24.0);
    let head = wrap_to_width(head, FS_BODY, room, true)
        .into_iter()
        .map(|line| (line, yellow()));
    let note = if note.is_empty() {
        Vec::new()
    } else {
        wrap_to_width(note, FS_BODY, room, false)
    };
    let lines: Vec<(String, Color)> = head
        .chain(note.into_iter().map(|line| (line, muted())))
        .collect();
    let height = 20.0 * lines.len().max(1) as f32;
    let words = lines.into_iter().fold(
        col().size(Size::Fixed(room), Size::Fixed(height)),
        |words, (line, color)| {
            words.child(
                El::text(line, FS_BODY, color).size(Size::Fixed(room), Size::Fixed(LINE_H_BODY)),
            )
        },
    );
    let block = row()
        .size(Size::Fixed(inner_w), Size::Fixed(height))
        .gap(SPACE_SM)
        .child(El::icon(icons::svg(AppIcon::Folder), ICON_LG, muted()))
        .child(words);
    (block, height)
}

/// A body the decision rests on, whole however long it is: the permission list of a plugin
/// consent, the addresses of a sign-in. A warning sign marks the risky rows (`! ` in the dialog
/// text) and a dot other permissions (`- `).
pub(super) fn consent_body(
    state: &State,
    body: &str,
    width: f32,
    line_h: f32,
    window_h: f32,
) -> (El, f32) {
    const MARK_W: f32 = ICON_XL;
    let mut column = col().gap(0.0);
    let mut height = 0.0_f32;
    for line in body.lines() {
        let (risky, text) = match (line.strip_prefix("! "), line.strip_prefix("- ")) {
            (Some(rest), _) => (Some(true), rest),
            (None, Some(rest)) => (Some(false), rest),
            _ => (None, line),
        };
        let text_w = if risky.is_some() {
            width - MARK_W
        } else {
            width
        };
        let ink = if risky == Some(true) {
            fg_text()
        } else {
            muted()
        };
        let (block, h) = if text.is_empty() {
            (col().size(Size::Fixed(text_w), Size::Fixed(8.0)), 8.0)
        } else {
            wrapped_lines(text, FS_BODY, ink, text_w, line_h)
        };
        let mark = risky.map(|risky| {
            row()
                .size(Size::Fixed(MARK_W), Size::Fixed(line_h))
                .align(Align::Center)
                .child(if risky {
                    El::icon(icons::svg(AppIcon::TriangleAlert), ICON_MD, yellow())
                } else {
                    El::icon(icons::svg(AppIcon::Check), ICON_MD, muted())
                })
        });
        let mut entry = row().size(Size::Fixed(width), Size::Fixed(h));
        if let Some(mark) = mark {
            entry = entry.child(mark);
        }
        column = column.child(entry.child(block));
        height += h;
    }
    let column = column.size(Size::Fixed(width), Size::Fixed(height));
    // Every command is listed in full, so the list scrolls and the buttons stay on screen.
    let view_h = (window_h - CONSENT_CHROME_H).max(80.0).min(height);
    let (viewport, viewport_h, _) = scroll_body(state, "confirm.consent", column, width, view_h);
    (viewport, viewport_h)
}

/// Room the title, warning and buttons of a consent dialog take around its list.
const CONSENT_CHROME_H: f32 = 240.0;

/// Files named in a delete confirmation; a longer list ends with how many more there are.
pub(super) const CONFIRM_FILE_ROWS: usize = 8;

pub(super) fn confirm_file_list(files: &[String], width: f32) -> (El, f32) {
    let line_h = LINE_H_BODY;
    let mut lines: Vec<String> = files
        .iter()
        .take(CONFIRM_FILE_ROWS)
        .map(|file| fit_text(file, FS_SMALL, width, false))
        .collect();
    if files.len() > CONFIRM_FILE_ROWS {
        lines.push(tr_args(
            "git.ignored.more",
            &[("n", Arg::Usize(files.len() - CONFIRM_FILE_ROWS))],
        ));
    }
    let height = lines.len() as f32 * line_h;
    let mut list = col()
        .key("confirm.files")
        .role("list")
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(0.0);
    for line in lines {
        list = list.child(fixed_label(&line, FS_SMALL, yellow(), line_h));
    }
    (list, height)
}

/// The text of a dialog. One that is made of what a stranger wrote scrolls, so the buttons stay on
/// screen however long it is.
fn confirm_body(
    state: &State,
    confirm: &ConfirmState,
    width: f32,
    line_h: f32,
    window_h: f32,
) -> (El, f32) {
    match confirm.kind {
        ConfirmKind::PluginConsent { .. } | ConfirmKind::McpSignInHosts => {
            consent_body(state, &confirm.body, width, line_h, window_h)
        }
        _ => wrapped_lines(&confirm.body, FS_BODY, muted(), width, line_h),
    }
}

pub(super) fn confirm_overlay(
    state: &State,
    confirm: &ConfirmState,
    width: f32,
    height: f32,
) -> El {
    let panel_w = crate::view::widgets::frame::DialogWidth::Confirm.fit(width);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let focus = confirm.focus;
    // Unified dialog typography: 18px semibold title over a 13px description line.
    let title_h = 24.0;
    let desc_line_h = LINE_H_BODY;
    let (body_el, body_h) = confirm_body(state, confirm, inner_w, desc_line_h, height);
    let title_fit = fit_text(&confirm.title, FS_TITLE, inner_w, true);
    let header_h = title_h + SPACE_XS + body_h;
    let mut content = col()
        .size(Size::Fixed(inner_w), Size::Grow(1.0))
        .gap(SPACE_LG)
        .child(
            col()
                .size(Size::Fixed(inner_w), Size::Fixed(header_h))
                .gap(SPACE_XS)
                .child(
                    El::text(title_fit, FS_TITLE, fg_text())
                        .semibold()
                        .key("frame.title")
                        .size(Size::Fixed(inner_w), Size::Fixed(title_h)),
                )
                .child(body_el),
        );
    let mut used_h = 2.0 * PANEL_PAD + header_h;
    if let ConfirmKind::DeleteWorkspaceIgnored { files, .. } = &confirm.kind {
        let (el, h) = confirm_file_list(files, inner_w);
        content = content.child(el);
        used_h += 12.0 + h;
    }
    if let Some(warning) = &confirm.warning {
        // A plugin's warning is a sentence about what it may do, so it is read whole; the other
        // dialogs name a folder, which fits one row.
        if matches!(confirm.kind, ConfirmKind::PluginConsent { .. }) {
            let (el, h) = wrapped_lines(warning, FS_BODY, yellow(), inner_w, desc_line_h);
            content = content.child(el);
            used_h += 12.0 + h;
        } else {
            let (el, h) = confirm_warning_row(warning, inner_w);
            content = content.child(el);
            used_h += 12.0 + h;
        }
    }
    if let Some(input) = &confirm.input {
        let focused = focus == ConfirmFocus::Input;
        let border = if focused {
            over(t().ring, t().surface)
        } else {
            over(t().border_strong, t().surface)
        };
        let shown = fit_text(input.trim(), FS_BODY, inner_w - 24.0, false);
        let text = if shown.is_empty() {
            tr("overlay.confirm.rename_placeholder")
        } else {
            shown
        };
        let color = if input.is_empty() { dim() } else { fg_text() };
        content = content.child(
            row()
                .key("confirm.field")
                .role("textbox")
                .label(tr("overlay.confirm.rename_label"))
                .focusable(true)
                .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_LARGE))
                .radius(RADIUS_MD)
                .fill(t().surface)
                .border(border, 1.0)
                .padding(edges(SPACE_LG, 0.0, SPACE_LG, 0.0))
                .align(Align::Center)
                .on_press(|s: &mut State| s.confirm_set_focus(ConfirmFocus::Input))
                .child(
                    El::text(text, FS_BODY, color)
                        .size(Size::Fixed(inner_w - 24.0), Size::Fixed(LINE_H_BODY)),
                ),
        );
        used_h += SPACE_LG + CONTROL_LARGE;
    }
    if let Some(error) = &confirm.error {
        // A path and the system's reason are read whole.
        let (el, h) = wrapped_lines(error, FS_BODY, red(), inner_w, LINE_H_BODY);
        content = content.child(el);
        used_h += 12.0 + h;
    }
    let cancel_focus = focus == ConfirmFocus::Cancel;
    let confirm_focus = focus == ConfirmFocus::Confirm;
    let tone = if confirm.destructive {
        ButtonTone::Danger
    } else {
        ButtonTone::Primary
    };
    let mut footer_items = vec![];
    if confirm.show_dont_ask {
        footer_items.push(confirm_checkbox(state, confirm));
    }
    footer_items.push(spacer());
    footer_items.push(dialog_button_sized(
        state,
        "confirm.cancel",
        &tr("overlay.action.cancel"),
        ButtonTone::Outline,
        cancel_focus,
        FS_BODY,
        |s: &mut State| s.confirm_cancel(),
    ));
    if let Some(label) = confirm.kind.alt_label() {
        footer_items.push(dialog_button_sized(
            state,
            "confirm.save_all",
            &tr(label),
            ButtonTone::Primary,
            focus == ConfirmFocus::Alt,
            FS_BODY,
            |s: &mut State| s.confirm_alt(),
        ));
    }
    footer_items.push(dialog_button_sized(
        state,
        "confirm.accept",
        &confirm.confirm_label,
        tone,
        confirm_focus,
        FS_BODY,
        |s: &mut State| s.confirm_accept(),
    ));
    let footer_el = footer_row(inner_w, footer_items);
    content = content.child(footer_el);
    used_h += 12.0 + BUTTON_H;
    let panel_h = used_h.min(height - 32.0);
    let panel = dialog_surface("confirm.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(0.0)
        .child(content)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h));
    modal_frame(
        "confirm.scrim",
        &confirm.title,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.confirm_cancel(),
    )
}
