//! Cards over the browser pane: the Design Mode note and the confirmation before deleting
//! browser data.

use crate::view::widgets::fitted_line;
use crate::view::widgets::fixed_label;
use std::cell::RefCell;
use std::sync::Arc;

use lumen_framework::Image;

use crate::state::{BrowserClearKind, DESIGN_NOTE_KEY, DesignPick};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{text_width_px, wrap_to_width};
use crate::view::theme::{
    CONTROL, CONTROL_LARGE, Elevation, FS_BODY, FS_CAPTION, FS_SMALL, LINE_H_BODY, LINE_H_SMALL,
    RADIUS_MD, SPACE_LG, SPACE_MD, SPACE_XL, SPACE_XS, fg_text, muted, over, reading_height,
    reading_line,
};
use crate::view::widgets::DialogScaffold;

/// Widest the note card grows.
const CARD_W: f32 = 420.0;
/// Height of the element picture on the card.
const SHOT_H: f32 = 96.0;
const CONFIRM_W: f32 = crate::view::widgets::frame::DialogWidth::Confirm.px();

/// The decoded element picture, keyed by the PNG it came from.
type ShotCache = Option<(Vec<u8>, Arc<Image>)>;

thread_local! {
    static SHOT: RefCell<ShotCache> = const { RefCell::new(None) };
}

fn decoded(png: &[u8]) -> Option<Arc<Image>> {
    let cached = SHOT.with(|cache| {
        cache
            .borrow()
            .as_ref()
            .filter(|(bytes, _)| bytes.as_slice() == png)
            .map(|(_, image)| Arc::clone(image))
    });
    if cached.is_some() {
        return cached;
    }
    let image = lumen_framework::render::decode_png(png).ok()?;
    SHOT.with(|cache| *cache.borrow_mut() = Some((png.to_vec(), Arc::clone(&image))));
    Some(image)
}

/// A labelled button; `primary` is the filled one that commits.
fn button(state: &State, key: &str, label: &str, primary: bool) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let spec = ButtonSpec::new(key, label)
        .variant(if primary {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        })
        .height(CONTROL)
        .width((text_width_px(label, FS_SMALL, true) + 25.0).ceil())
        .font(FS_SMALL);
    Button::new(spec).build(state)
}

fn line(text: &str, size: f32, color: Color, width: f32) -> El {
    fitted_line(
        text,
        size,
        color,
        width,
        lumen_framework::scale::line_height(size),
    )
}

/// The note card for the picked element, along the bottom of the pane `(x, y, w, h)`.
pub(in crate::view) fn design_card(
    state: &State,
    pick: &DesignPick,
    (x, y, w, h): (f32, f32, f32, f32),
) -> El {
    let card_w = CARD_W.min(w - 24.0).max(200.0);
    let inner = card_w - 2.0 * SPACE_LG;
    let shot = pick.shot.as_deref().and_then(decoded);
    let shot_h = if shot.is_some() { SHOT_H + 8.0 } else { 0.0 };
    let card_h = 2.0 * SPACE_LG
        + LINE_H_BODY
        + SPACE_XS
        + LINE_H_SMALL
        + SPACE_MD
        + shot_h
        + CONTROL_LARGE
        + SPACE_LG
        + CONTROL;
    let input_fill = over(t().wash, t().surface_raised);
    let input = El::text_input(DESIGN_NOTE_KEY, pick.note.clone(), FS_BODY, fg_text())
        .placeholder(tr("shell_ux.design.note"))
        .fill(input_fill)
        .border(over(t().border, t().surface_raised), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_MD, 0.0))
        .size(Size::Fixed(inner), Size::Fixed(CONTROL_LARGE))
        .on_input(|s: &mut State, text: &str| s.browser_design_note(text))
        .on_submit(|s: &mut State, text: &str| {
            s.browser_design_note(text);
            s.browser_design_submit();
        });
    let mut card = col()
        .key("browser.design.card")
        .role("dialog")
        .label(tr("shell_ux.design.title"))
        .size(Size::Fixed(card_w), Size::Fixed(card_h))
        .absolute(x + (w - card_w) / 2.0, (y + h - card_h - 12.0).max(y))
        .fill(t().surface_raised)
        .border(over(t().border, t().surface_raised), 1.0)
        .radius(RADIUS_MD)
        .shadow(Elevation::Dialog.shadow())
        .padding(Edges::all(SPACE_LG))
        .gap(0.0)
        .on_press(|_s: &mut State| {})
        .child(
            El::text(tr("shell_ux.design.title"), FS_BODY, fg_text())
                .semibold()
                .size(Size::Fixed(inner), Size::Fixed(LINE_H_BODY)),
        )
        .child(row().size(Size::Fixed(inner), Size::Fixed(SPACE_XS)))
        .child(line(&pick.selector, FS_CAPTION, muted(), inner))
        .child(row().size(Size::Fixed(inner), Size::Fixed(8.0)));
    if let Some(image) = shot {
        let ratio = image.width() as f32 / (image.height().max(1) as f32);
        let shot_w = (SHOT_H * ratio).min(inner).max(1.0);
        let height = (shot_w / ratio.max(0.01)).min(SHOT_H);
        card = card
            .child(
                row()
                    .size(Size::Fixed(inner), Size::Fixed(SHOT_H))
                    .center()
                    .clip()
                    .child(El::image(image).size(Size::Fixed(shot_w), Size::Fixed(height))),
            )
            .child(row().size(Size::Fixed(inner), Size::Fixed(8.0)));
    }
    card.child(input)
        .child(row().size(Size::Fixed(inner), Size::Fixed(SPACE_LG)))
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(CONTROL))
                .gap(SPACE_MD)
                .justify(Justify::End)
                .child(
                    button(
                        state,
                        "browser.design.cancel",
                        &tr("shell_ux.design.cancel"),
                        false,
                    )
                    .on_press(|s: &mut State| s.browser_design_cancel()),
                )
                .child(
                    button(
                        state,
                        "browser.design.add",
                        &tr("shell_ux.design.add"),
                        true,
                    )
                    .on_press(|s: &mut State| s.browser_design_submit()),
                ),
        )
}

/// "Delete cookies / storage / cache?" over the whole window.
pub(in crate::view) fn clear_confirm(
    state: &State,
    kind: BrowserClearKind,
    width: f32,
    height: f32,
) -> El {
    let action = tr(match kind {
        BrowserClearKind::Cookies => "browser.clear_cookies",
        BrowserClearKind::Storage => "browser.clear_storage",
        _ => "browser.clear_cache",
    });
    let inner = CONFIRM_W - 2.0 * crate::view::theme::SPACE_3XL;
    let body = wrap_to_width(&tr("shell_ux.browser.clear_body"), FS_SMALL, inner, false);
    let body_h = reading_height(FS_SMALL, body.len());
    let panel_h = 2.0 * crate::view::theme::SPACE_3XL
        + crate::view::theme::LINE_H_TITLE
        + SPACE_MD
        + body_h
        + SPACE_XL
        + CONTROL;
    let mut text = col().size(Size::Fixed(inner), Size::Fixed(body_h));
    let line_h = reading_line(FS_SMALL, body.len());
    for part in body {
        text = text.child(fixed_label(&part, FS_SMALL, muted(), line_h));
    }
    let panel = crate::view::widgets::dialog_surface("browser.clear.dialog")
        .padding(Edges::all(crate::view::theme::SPACE_3XL))
        .gap(0.0)
        .child(
            El::text(
                tr("shell_ux.browser.clear_title"),
                crate::view::theme::FS_TITLE,
                fg_text(),
            )
            .semibold()
            .key("frame.title")
            .size(
                Size::Fixed(inner),
                Size::Fixed(crate::view::theme::LINE_H_TITLE),
            ),
        )
        .child(row().size(Size::Fixed(inner), Size::Fixed(8.0)))
        .child(text)
        .child(row().size(Size::Fixed(inner), Size::Fixed(SPACE_XL)))
        .child(
            row()
                .key("frame.footer")
                .size(Size::Fixed(inner), Size::Fixed(CONTROL))
                .gap(SPACE_MD)
                .justify(Justify::End)
                .child(
                    button(
                        state,
                        "browser.clear.cancel",
                        &tr("shell_ux.design.cancel"),
                        false,
                    )
                    .on_press(|s: &mut State| s.browser_cancel_clear()),
                )
                .child(
                    button(state, "browser.clear.confirm", &action, true)
                        .on_press(|s: &mut State| s.browser_confirm_clear()),
                ),
        );
    DialogScaffold::new(
        "browser.clear.scrim",
        &tr("shell_ux.browser.clear_title"),
        panel,
        CONFIRM_W,
        panel_h,
        width,
        height,
    )
    .on_scrim(|s: &mut State| s.browser_cancel_clear())
    .build()
}
