//! The notification setup card.

use super::*;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_XL};
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_SMALL, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, RADIUS_XS, SPACE_XS,
    fg_body, yellow,
};

// ---- notification setup ------------------------------------------------------------

pub(super) fn notifications_overlay(
    state: &State,
    card: &NotificationCard,
    width: f32,
    height: f32,
) -> El {
    let panel_w = (width - 48.0).clamp(320.0, 500.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("overlay.notify.title");
    let status = state.notification_status();
    let enabled = status.enabled;
    let (head, detail, tone) = if !enabled {
        (
            tr("overlay.notify.off"),
            tr("overlay.notify.off_body"),
            muted(),
        )
    } else if !status.desktop_supported || !status.tool_available {
        (
            tr("overlay.notify.unsupported"),
            lumen_i18n::tr_source(status.permission_note),
            yellow(),
        )
    } else if let Some(block) = status.blocked_by
        && block != crate::state::DeliveryBlock::WindowFocused
    {
        (
            tr("overlay.notify.blocked"),
            lumen_i18n::tr_source(block.label()),
            yellow(),
        )
    } else {
        (
            tr("overlay.notify.on"),
            tr("ui_polish.notify_send_test_hint"),
            muted(),
        )
    };
    let (detail_el, detail_h) =
        wrapped_lines(&detail, FS_SMALL, muted(), inner_w - 40.0, LINE_H_SMALL);
    let result_h = if card.result.is_some() { 20.0 } else { 0.0 };
    let result_el = card.result.as_ref().map_or_else(
        || row().size(Size::Fixed(0.0), Size::Fixed(0.0)),
        |result| {
            let shown = fit_text(result, FS_CAPTION, inner_w, false);
            fixed_label(&shown, FS_CAPTION, fg_body(), LINE_H_SMALL)
        },
    );
    let panel_h = 2.0 * PANEL_PAD
        + 24.0
        + 12.0
        + 24.0
        + 4.0
        + detail_h
        + 8.0
        + result_h
        + 12.0
        + 2.0 * BUTTON_H
        + 8.0;
    let card_block = row()
        .size(
            Size::Fixed(inner_w),
            Size::Fixed(LINE_H_BODY + SPACE_XS + detail_h + 2.0 * SPACE_MD),
        )
        .radius(RADIUS_MD)
        .border(over(t().border_raised, t().surface_raised), 1.0)
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
        .align(Align::Start)
        .gap(SPACE_MD)
        .child(
            row()
                .size(Size::Fixed(8.0), Size::Fixed(8.0))
                .radius(RADIUS_XS)
                .fill(tone)
                .absolute(0.0, 6.0),
        )
        .child(
            col()
                .size(
                    Size::Grow(1.0),
                    Size::Fixed(LINE_H_BODY + SPACE_XS + detail_h),
                )
                .padding(edges(SPACE_XL, 0.0, 0.0, 0.0))
                .gap(SPACE_XS)
                .child(fixed_label_medium(&head, FS_BODY, fg_text(), LINE_H_BODY))
                .child(detail_el),
        );
    let toggle_label = if enabled {
        tr("overlay.notify.turn_off")
    } else {
        tr("overlay.notify.turn_on")
    };
    let settings = tr("overlay.notify.open_settings");
    let test = tr("overlay.notify.send_test");
    let close = tr("overlay.action.close");
    let row_one_w = snap4((text_width_px(&toggle_label, FS_SMALL, true) + 24.0).max(52.0))
        + snap4((text_width_px(&test, FS_SMALL, true) + 24.0).max(52.0))
        + 8.0;
    let row_two_w = snap4((text_width_px(&settings, FS_SMALL, true) + 24.0).max(52.0))
        + snap4((text_width_px(&close, FS_SMALL, true) + 24.0).max(52.0))
        + 8.0;
    // One primary action, last: turning notifications on while they are off, then proving they
    // arrive with a test.
    let tone_of = |primary: bool| {
        if primary {
            ButtonTone::Primary
        } else {
            ButtonTone::Outline
        }
    };
    let toggle = dialog_button(
        state,
        "notify.toggle",
        &toggle_label,
        tone_of(!enabled),
        false,
        |s: &mut State| s.notification_toggle(),
    );
    let test_button = dialog_button(
        state,
        "notify.test",
        &test,
        tone_of(enabled),
        false,
        |s: &mut State| s.notification_send_test(),
    );
    let (other, primary) = if enabled {
        (toggle, test_button)
    } else {
        (test_button, toggle)
    };
    let open_settings = dialog_button(
        state,
        "notify.settings",
        &settings,
        ButtonTone::Outline,
        false,
        |s: &mut State| s.notification_open_settings(),
    );
    let close_button = dialog_button(
        state,
        "notify.close",
        &close,
        ButtonTone::Outline,
        false,
        |s: &mut State| s.close_notification_setup(),
    );
    let actions = if row_one_w + 8.0 + row_two_w <= inner_w {
        footer_row(
            inner_w,
            vec![other, open_settings, spacer(), close_button, primary],
        )
    } else {
        col()
            .size(Size::Fixed(inner_w), Size::Fixed(2.0 * BUTTON_H + 8.0))
            .gap(SPACE_MD)
            .child(footer_row(inner_w, vec![other, open_settings]))
            .child(footer_row(inner_w, vec![spacer(), close_button, primary]))
    };
    let panel = dialog_surface("notify.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(SPACE_MD)
        .child(title_line(&label, inner_w))
        .child(card_block)
        .child(result_el)
        .child(spacer())
        .child(actions);
    modal_frame(
        "notify.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.close_notification_setup(),
    )
}
