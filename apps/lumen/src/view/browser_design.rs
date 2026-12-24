//! Cards over the browser pane: the Design Mode note and the confirmation before deleting
//! browser data.

use std::cell::RefCell;
use std::sync::Arc;

use lumen_framework::Image;

use crate::state::{BrowserClearKind, DESIGN_NOTE_KEY, DesignPick};
use crate::theme_tokens::mix_alpha;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, fg_text, muted, over};
use crate::view::widgets::{DialogScaffold, is_hovered};

/// Widest the note card grows.
const CARD_W: f32 = 420.0;
/// Height of the element picture on the card.
const SHOT_H: f32 = 96.0;
const CONFIRM_W: f32 = 380.0;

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
    let hovered = is_hovered(state, key);
    let width = (text_width_px(label, FS_SMALL, true) + 25.0).ceil();
    let (fill, ink) = if primary {
        let fill = if hovered {
            mix_alpha(t().primary, 90.0, 255)
        } else {
            t().primary
        };
        (fill, t().primary_foreground)
    } else {
        (if hovered { t().accent } else { t().secondary }, fg_text())
    };
    crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .fill(fill)
        .radius(RADIUS_MD)
        .center()
        .child(
            El::text(label.to_owned(), FS_SMALL, ink)
                .medium()
                .size(Size::Fixed(width - 24.0), Size::Fixed(16.0)),
        )
}

fn line(text: &str, size: f32, color: Color, width: f32) -> El {
    El::text(fit_text(text, size, width, false), size, color)
        .size(Size::Fixed(width), Size::Fixed((size + 6.0).round()))
}

/// The note card for the picked element, along the bottom of the pane `(x, y, w, h)`.
pub(in crate::view) fn design_card(
    state: &State,
    pick: &DesignPick,
    (x, y, w, h): (f32, f32, f32, f32),
) -> El {
    let card_w = CARD_W.min(w - 24.0).max(200.0);
    let inner = card_w - 26.0;
    let shot = pick.shot.as_deref().and_then(decoded);
    let shot_h = if shot.is_some() { SHOT_H + 8.0 } else { 0.0 };
    let card_h = 24.0 + 20.0 + 6.0 + 17.0 + 8.0 + shot_h + 32.0 + 10.0 + 28.0;
    let input_fill = over(t().input, t().card);
    let input = El::text_input(DESIGN_NOTE_KEY, pick.note.clone(), FS_BODY, fg_text())
        .placeholder(tr("shell_ux.design.note"))
        .fill(input_fill)
        .border(over(t().border, t().card), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(8.0, 0.0))
        .size(Size::Fixed(inner), Size::Fixed(32.0))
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
        .fill(t().card)
        .border(over(t().border, t().card), 1.0)
        .radius(RADIUS_MD)
        .shadow(lumen_framework::Shadow::dialog(t().dark))
        .padding(Edges::all(12.0))
        .gap(0.0)
        .on_press(|_s: &mut State| {})
        .child(
            El::text(tr("shell_ux.design.title"), FS_BODY, fg_text())
                .semibold()
                .size(Size::Fixed(inner), Size::Fixed(20.0)),
        )
        .child(row().size(Size::Fixed(inner), Size::Fixed(6.0)))
        .child(line(&pick.selector, FS_TINY, muted(), inner))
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
        .child(row().size(Size::Fixed(inner), Size::Fixed(10.0)))
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(28.0))
                .gap(8.0)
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
    let inner = CONFIRM_W - 40.0;
    let body = wrap_to_width(&tr("shell_ux.browser.clear_body"), FS_SMALL, inner, false);
    let panel_h = 40.0 + 20.0 + 8.0 + body.len() as f32 * 18.0 + 16.0 + 28.0;
    let mut text = col().size(Size::Fixed(inner), Size::Fixed(body.len() as f32 * 18.0));
    for part in body {
        text = text.child(line(&part, FS_SMALL, muted(), inner));
    }
    let panel = col()
        .key("browser.clear.dialog")
        .fill(t().dialog_surface)
        .border(over(t().border, t().dialog_surface), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::all(20.0))
        .gap(0.0)
        .child(
            El::text(tr("shell_ux.browser.clear_title"), FS_BODY, fg_text())
                .semibold()
                .size(Size::Fixed(inner), Size::Fixed(20.0)),
        )
        .child(row().size(Size::Fixed(inner), Size::Fixed(8.0)))
        .child(text)
        .child(row().size(Size::Fixed(inner), Size::Fixed(16.0)))
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(28.0))
                .gap(8.0)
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
