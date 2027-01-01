//! The chat composer: input field, access/mode selectors, send button and the workspace footer under it.

mod dictation;
mod field;
mod footer;
mod send;

use crate::theme_tokens::HAIRLINE;
pub(super) use send::composer_offers_stop;

use crate::state::DictationPhase;
use crate::theme_tokens::{SPACE_XL, SPACE_2XS, SPACE_MD, SPACE_SM};
use crate::view::composer_chrome;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::theme::{composer_border, composer_fill, edges, wash};
use crate::view::widgets::{is_hovered, spacer};
pub(in crate::view) use dictation::idle_label as dictate_label;
use dictation::{dictation_indicator, mic_button};
use field::{composer_access, composer_field, composer_image_chips};
use footer::workspace_footer;
use send::send_button;
use crate::view::theme::CONTROL_LARGE;

/// Height of the whole composer row for a lane `chat_w` wide in a pane `body_h` tall: the field
/// grows with its text up to the field cap, then scrolls.
pub(super) fn composer_row_height(state: &State, chat_w: f32, body_h: f32) -> f32 {
    if composer_replaced(state) {
        return 0.0;
    }
    state.composer_geometry(chat_w, body_h).row_h()
}

/// A pending approval or question takes the composer's place until the user starts typing,
/// so the chat never shows two inputs.
pub(in crate::view) fn composer_replaced(state: &State) -> bool {
    !state.visible_approvals().is_empty()
        && state.composer().draft.is_empty()
        && state.pending_images().is_empty()
}

/// Selection highlight: the opaque primary wash with inverse foreground text (L-07/L-11).
pub(in crate::view) fn selection_fill() -> Color {
    t().accent
}

/// Foreground for text painted over [`selection_fill`].
pub(in crate::view) fn selection_ink() -> Color {
    t().on_accent
}

/// Composer card: 6px padding and a 1px border around a 32px control row, 8px between selectors.
const CARD_PAD_PX: f32 = SPACE_SM + HAIRLINE;

/// Border 1 and padding 6: the card edge to its controls.
const CARD_BORDER_PAD_PX: f32 = SPACE_SM + HAIRLINE;

const CONTROL_ROW_H_PX: f32 = CONTROL_LARGE;

const CONTROLS_GAP_PX: f32 = SPACE_SM;

const SEND_BTN_PX: f32 = 32.0;

/// Space from the card's right edge to the model pill: the card's own inset, the send slot with
/// its lead, the mic and the context ring, and the gaps between them. The picker popover hangs
/// from here (the draft mark, when it shows, comes on top).
pub(super) const PILL_RIGHT_FROM_CARD: f32 = CARD_PAD_PX
    + (CONTROLS_GAP_PX + SEND_BTN_PX)
    + CONTROLS_GAP_PX
    + composer_chrome::TOOL_PX
    + CONTROLS_GAP_PX
    + composer_chrome::TOOL_PX
    + CONTROLS_GAP_PX;

/// Gap between the attach button and the mode chip.
const LEFT_GAP_PX: f32 = SPACE_2XS;

/// Space from the card's left edge to the mode chip; its menu hangs from here.
pub(super) const MODE_CHIP_LEFT_FROM_CARD: f32 =
    CARD_PAD_PX + composer_chrome::TOOL_PX + LEFT_GAP_PX;

pub(super) fn composer_row(state: &State, chat_w: f32, body_h: f32) -> El {
    let paint = state.composer_paint(chat_w, body_h);
    let card_h = paint.geometry.card_h();
    let banner_h = paint.geometry.banner_h;
    let field = composer_field(state, &paint);
    // A remote chat's label carries the effort chosen for its host's model.
    let effort = if state.active_remote_chat().is_some() {
        String::new()
    } else {
        lumen_i18n::tr_source(state.settings().effort.label())
    };
    let model_raw = state.model_label();
    // Border 1 and padding 6 on each side.
    let inner_w = chat_w - 2.0 * CARD_BORDER_PAD_PX;
    let dictating = state.dictation_phase() != DictationPhase::Idle;
    let border = if is_hovered(state, "composer") {
        t().ring
    } else {
        composer_border()
    };
    // The editor (48px at least) over the 32px control row, inside the card's 7px edge: 7 + field +
    // 2 + 32 + 7. A usage-limit banner joins the card's top edge inside the border.
    let mut card = col()
        .key("composer")
        .role("multiline")
        .label(tr("chat.composer.aria"))
        // The field is painted here (not `El::text_input`): report its text, caret/selection and
        // placeholder to the bridge.
        .access(composer_access(&paint))
        .focusable(true)
        .size(Size::Fixed(chat_w), Size::Fixed(card_h))
        .fill(composer_fill())
        .border(border, 1.0)
        .radius(crate::theme_tokens::COMPOSER_FIELD_RADIUS)
        .padding(Edges::all(HAIRLINE))
        .gap(0.0)
        .on_press(|s: &mut State| {
            s.click_composer_field();
        });
    if let Some(banner) = composer_chrome::usage_banner(state, chat_w - 2.0) {
        card = card.child(banner);
    }
    if let Some(banner) = composer_chrome::goal_banner(state, chat_w) {
        card = card.child(banner);
    }
    let mut body = col()
        .size(
            Size::Fixed(chat_w - 2.0),
            Size::Fixed(card_h - 2.0 - banner_h),
        )
        .padding(Edges::all(CARD_PAD_PX - 1.0))
        .gap(SPACE_2XS);
    if !state.pending_images().is_empty() {
        // One px inside the body keeps the chip row on the even 8 px step from the card edge.
        body = body.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(crate::state::COMPOSER_CHIPS_H))
                .padding(edges(HAIRLINE, 0.0, HAIRLINE, 0.0))
                .child(composer_image_chips(state, chat_w)),
        );
    }
    let mut controls = row()
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_ROW_H_PX))
        .gap(CONTROLS_GAP_PX)
        .align(Align::Center);
    if dictating {
        let bar_w =
            (inner_w - SEND_BTN_PX - composer_chrome::TOOL_PX - CONTROLS_GAP_PX * 3.0).max(120.0);
        controls = controls
            .child(dictation_indicator(state, bar_w))
            .child(mic_button(state))
            .child(send_button(state));
    } else {
        // Left: attach and the mode chip, 2px apart. Right: model pill, context ring, mic and the
        // draft mark, 6px apart, then Send with 6px more before it.
        let right_fixed = composer_chrome::TOOL_PX * 2.0
            + SEND_BTN_PX
            + CONTROLS_GAP_PX * 3.0
            + CONTROLS_GAP_PX
            + composer_chrome::draft_mark_width(state);
        let base_left = composer_chrome::TOOL_PX + LEFT_GAP_PX;
        let mode_w = composer_chrome::permission_chip_width(state);
        // The mode's word gives way first when the model pill would be squeezed.
        let labelled = mode_w > composer_chrome::TOOL_PX
            && inner_w - base_left - mode_w - right_fixed - CONTROLS_GAP_PX >= 150.0;
        let left_w = base_left
            + if labelled {
                mode_w
            } else {
                composer_chrome::TOOL_PX
            };
        let pill_room = (inner_w - left_w - right_fixed - CONTROLS_GAP_PX).max(60.0);
        let left = row()
            .size(Size::Fixed(left_w), Size::Fixed(CONTROL_ROW_H_PX))
            .gap(LEFT_GAP_PX)
            .align(Align::Center)
            .child(composer_chrome::attach_button(state))
            .child(composer_chrome::permission_chip(state, labelled));
        controls = controls
            .child(left)
            .child(spacer())
            // A remote chat names the model of its host and chooses among them.
            .child(
                if state.active_remote_chat().is_some() || state.has_connection() {
                    composer_chrome::model_pill(state, &model_raw, &effort, pill_room)
                } else {
                    composer_chrome::connect_pill(state, pill_room)
                },
            )
            .child(composer_chrome::context_ring(state))
            .child(mic_button(state));
        if let Some(mark) = composer_chrome::draft_mark(state) {
            controls = controls.child(mark);
        }
        controls = controls.child(
            row()
                .size(
                    Size::Fixed(SEND_BTN_PX + CONTROLS_GAP_PX),
                    Size::Fixed(CONTROL_ROW_H_PX),
                )
                .padding(edges(CONTROLS_GAP_PX, 0.0, 0.0, 0.0))
                .align(Align::Center)
                .child(send_button(state)),
        );
    }
    let mut card = card.child(body.child(field).child(controls));
    if let Some(serial) = state.composer_glow() {
        card = card.child(composer_glow_overlay(
            serial,
            chat_w,
            card_h,
            crate::theme_tokens::COMPOSER_FIELD_RADIUS,
        ));
    }

    col()
        .size(Size::Grow(1.0), Size::Fixed(paint.geometry.row_h()))
        .padding(edges(0.0, SPACE_MD, 0.0, SPACE_XL))
        .align(Align::Center)
        .gap(0.0)
        .child(card)
        .child(workspace_footer(state, chat_w))
}

/// The chat composer glow: a 1px ring and a 16px halo for 2 s ease-out, holding full through the
/// first half and fading to nothing. The overlay's children fade together on the flash clock.
fn composer_glow_overlay(serial: u64, width: f32, height: f32, radius: f32) -> El {
    let ring = t().ring;
    let halo = {
        let fg = t().text_body;
        wash(fg, 89)
    };
    let layer = |inset: f32, border: f32, color: Color| {
        row()
            .size(
                Size::Fixed(width + 2.0 * inset),
                Size::Fixed(height + 2.0 * inset),
            )
            .absolute(-inset - 1.0, -inset - 1.0)
            .border(color, border)
            .radius(radius + inset)
    };
    col()
        .key(format!("composer.glow.{serial}"))
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(-1.0, -1.0)
        .flash(lumen_framework::Flash::composer_glow())
        .child(layer(0.0, 1.0, ring))
        .child(layer(3.0, 3.0, halo.alpha(22)))
        .child(layer(6.0, 4.0, halo.alpha(14)))
        .child(layer(10.0, 5.0, halo.alpha(8)))
}
