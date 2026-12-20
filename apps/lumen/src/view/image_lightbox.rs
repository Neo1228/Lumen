//! Full-size image viewer over the window: dim scrim, the picture scaled to fit, a caption with
//! name, dimensions and position, previous/next buttons for a set and a close button.

use std::cell::RefCell;
use std::sync::Arc;

use lumen_framework::Image;

use crate::icons::AppIcon;
use crate::state::State;
use crate::state::i18n::Arg;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{FS_SMALL, RADIUS_MD, edges, fg_text, muted};
use crate::view::widgets::{icon_button, is_hovered, modal_overlay, scrim, spacer};

/// Scrim darkness behind the picture.
const SCRIM_A: u8 = 200;
/// Margin kept free around the picture.
const MARGIN: f32 = 48.0;
/// Caption bar height.
const BAR_H: f32 = 36.0;

type Cached = (usize, usize, Arc<Image>);

thread_local! {
    /// The last decoded lightbox picture, keyed by its byte buffer so repaints do not decode again.
    static DECODED: RefCell<Option<Cached>> = const { RefCell::new(None) };
}

fn decode(state: &State, bytes: &Arc<Vec<u8>>) -> Option<Arc<Image>> {
    let key = (Arc::as_ptr(bytes) as usize, bytes.len());
    if let Some((ptr, len, image)) = DECODED.with(|cache| cache.borrow().clone())
        && (ptr, len) == key
    {
        return Some(image);
    }
    let image = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        lumen_framework::render::decode_png(bytes).ok()?
    } else {
        let (width, height, rgba) = state.decode_viewer_image(bytes)?;
        Image::new(width, height, rgba)?
    };
    DECODED.with(|cache| *cache.borrow_mut() = Some((key.0, key.1, Arc::clone(&image))));
    Some(image)
}

/// The lightbox overlay, or `None` while closed.
pub(in crate::view) fn image_lightbox_overlay(
    state: &State,
    width: f32,
    height: f32,
) -> Option<El> {
    if !state.image_lightbox_open() {
        return None;
    }
    let view = state.image_lightbox();
    let close = |s: &mut State| s.close_image_lightbox();
    let backdrop = scrim(
        "lightbox.scrim",
        &tr("chat.lightbox.close"),
        width,
        height,
        SCRIM_A,
        close,
    );
    let avail_w = (width - MARGIN * 2.0).max(80.0);
    let avail_h = (height - MARGIN * 2.0 - BAR_H).max(80.0);
    let mut stage = col()
        .key("lightbox.stage")
        .role("dialog")
        .label(tr("chat.lightbox.title"))
        .size(Size::Fixed(avail_w), Size::Fixed(avail_h + BAR_H))
        .absolute(MARGIN, MARGIN)
        .gap(8.0)
        .align(Align::Center);
    let Some(view) = view else {
        let message = tr("chat.lightbox.unreadable");
        let retry_hovered = is_hovered(state, "lightbox.retry");
        let retry_label = tr("chat.retry");
        let retry_w =
            (crate::view::text::text_width_px(&retry_label, FS_SMALL, true) + 1.0).ceil() + 16.0;
        stage = stage
            .justify(Justify::Center)
            .gap(10.0)
            .child(
                El::text(message, FS_SMALL, fg_text())
                    .key("lightbox.error")
                    .size(Size::Fixed(avail_w.min(360.0)), Size::Fixed(18.0)),
            )
            .child(
                row()
                    .button("lightbox.retry", retry_label.clone())
                    .size(Size::Fixed(retry_w), Size::Fixed(28.0))
                    .radius(RADIUS_MD)
                    .padding(edges(8.0, 0.0, 8.0, 0.0))
                    .align(Align::Center)
                    .border(muted(), 1.0)
                    .fill(if retry_hovered {
                        t().accent
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(|s: &mut State| s.retry_image_lightbox())
                    .child(
                        El::text(
                            retry_label,
                            FS_SMALL,
                            if retry_hovered {
                                t().accent_foreground
                            } else {
                                fg_text()
                            },
                        )
                        .medium()
                        .size(
                            Size::Fixed(
                                crate::view::text::text_width_px(&tr("chat.retry"), FS_SMALL, true)
                                    + 1.0,
                            ),
                            Size::Fixed(16.0),
                        ),
                    ),
            );
        return Some(modal_overlay(width, height, backdrop, stage));
    };
    let decoded = decode(state, &view.bytes);
    let (iw, ih) = decoded.as_ref().map_or((1.0, 1.0), |image| {
        (image.width() as f32, image.height() as f32)
    });
    // Small pictures stay at their own size; large ones scale down to fit.
    let scale = (avail_w / iw.max(1.0))
        .min(avail_h / ih.max(1.0))
        .clamp(0.01, 1.0);
    let (w, h) = ((iw * scale).floor().max(1.0), (ih * scale).floor().max(1.0));
    let picture = match decoded {
        Some(image) => El::image(image)
            .key("lightbox.image")
            .enter(crate::view::widgets::enter::media_stage(&format!(
                "lightbox.image.{}.{}",
                view.name, view.position.0
            )))
            .role("image")
            .label(view.name.clone())
            .size(Size::Fixed(w), Size::Fixed(h))
            .radius(RADIUS_MD),
        None => El::text(tr("chat.lightbox.unreadable"), FS_SMALL, muted())
            .key("lightbox.error")
            .size(Size::Fixed(avail_w.min(360.0)), Size::Fixed(18.0)),
    };
    stage = stage.child(
        row()
            .size(Size::Fixed(avail_w), Size::Fixed(avail_h))
            .center()
            .child(picture),
    );
    let (at, total) = view.position;
    let mut meta = format!("{} × {}", iw as u32, ih as u32);
    if total > 1 {
        meta = format!(
            "{}  ·  {}",
            tr_args(
                "chat.lightbox.position",
                &[("n", Arg::Usize(at + 1)), ("total", Arg::Usize(total))]
            ),
            meta
        );
    }
    let name_w = (avail_w * 0.5).floor();
    let mut bar = row()
        .key("lightbox.bar")
        .size(Size::Fixed(avail_w), Size::Fixed(BAR_H))
        .padding(edges(12.0, 0.0, 12.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(
            El::text(
                fit_text(&view.name, FS_SMALL, name_w, false),
                FS_SMALL,
                fg_text(),
            )
            .medium()
            .size(Size::Fixed(name_w), Size::Fixed(16.0)),
        )
        .child(spacer())
        .child(
            El::text(meta, FS_SMALL, muted())
                .size(Size::Fixed((avail_w * 0.3).floor()), Size::Fixed(16.0)),
        );
    if total > 1 {
        bar = bar
            .child(
                icon_button(
                    state,
                    AppIcon::ChevronLeft,
                    "lightbox.prev",
                    &tr("chat.lightbox.prev"),
                    14.0,
                    fg_text(),
                )
                .on_press(|s: &mut State| s.step_image_lightbox(-1)),
            )
            .child(
                icon_button(
                    state,
                    AppIcon::ChevronRight,
                    "lightbox.next",
                    &tr("chat.lightbox.next"),
                    14.0,
                    fg_text(),
                )
                .on_press(|s: &mut State| s.step_image_lightbox(1)),
            );
    }
    bar = bar.child(
        icon_button(
            state,
            AppIcon::Close,
            "lightbox.close",
            &tr("chat.lightbox.close"),
            14.0,
            fg_text(),
        )
        .on_press(|s: &mut State| s.close_image_lightbox()),
    );
    stage = stage.child(bar);
    Some(modal_overlay(width, height, backdrop, stage))
}
