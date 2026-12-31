//! Full-size image viewer over the window: dim scrim, the picture scaled to fit, a caption with
//! name, dimensions and position, previous/next buttons for a set and a close button.

use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_XL};
use crate::view::theme::ICON_MD;
use std::cell::RefCell;
use std::sync::Arc;

use lumen_framework::Image;

use crate::icons::AppIcon;
use crate::state::State;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::text::text_width_px;
use crate::view::theme::{FS_SMALL, RADIUS_MD, edges};
use crate::view::widgets::{icon_button, is_hovered, modal_overlay, scrim, spacer};
use lumen_i18n::Arg;

/// Scrim darkness behind the picture.
pub(in crate::view) const SCRIM_A: u8 = 200;
/// Margin kept free around the picture.
const MARGIN: f32 = 48.0;
/// Text and icons drawn straight on the scrim. The scrim darkens the window in both themes, so
/// these do not follow the theme's foreground.
pub(in crate::view) const ON_SCRIM: Color = Color::rgb(255, 255, 255); // token-ignore: the scrim is dark in both themes
/// The secondary line (dimensions, position, zoom) on the scrim.
pub(in crate::view) const ON_SCRIM_MUTED: Color = Color::rgb(200, 200, 200); // token-ignore: the scrim is dark in both themes
/// Caption bar height.
const BAR_H: f32 = 36.0;

type Cached = (Arc<[u8]>, Arc<Image>);

thread_local! {
    /// The last decoded lightbox picture, so repaints do not decode again. It holds the source
    /// buffer: the address cannot be reused while it is the key.
    static DECODED: RefCell<Option<Cached>> = const { RefCell::new(None) };
}

fn decode(state: &State, bytes: &Arc<[u8]>) -> Option<Arc<Image>> {
    if let Some((source, image)) = DECODED.with(|cache| cache.borrow().clone())
        && Arc::ptr_eq(&source, bytes)
    {
        return Some(image);
    }
    let image = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        lumen_framework::render::decode_png(bytes).ok()?
    } else {
        let (width, height, rgba) = state.decode_viewer_image(bytes)?;
        Image::new(width, height, rgba)?
    };
    DECODED.with(|cache| *cache.borrow_mut() = Some((Arc::clone(bytes), Arc::clone(&image))));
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
    let avail_h = (height - MARGIN * 2.0 - BAR_H - 8.0).max(80.0);
    let mut stage = col()
        .key("lightbox.stage")
        .role("dialog")
        .label(tr("chat.lightbox.title"))
        .size(Size::Fixed(avail_w), Size::Fixed(avail_h + BAR_H + 8.0))
        .absolute(MARGIN, MARGIN)
        .gap(SPACE_MD)
        .align(Align::Center);
    let Some(view) = view else {
        let stage = unreadable_stage(state, stage, avail_w);
        return Some(modal_overlay(width, height, backdrop, stage));
    };
    let decoded = decode(state, &view.bytes);
    let (iw, ih) = decoded.as_ref().map_or((1.0, 1.0), |image| {
        (image.width() as f32, image.height() as f32)
    });
    // Small pictures stay at their own size; large ones scale down to fit. Zoom multiplies the
    // fitted size; a quarter turn swaps the fitted box before zooming.
    let scale = (avail_w / iw.max(1.0))
        .min(avail_h / ih.max(1.0))
        .clamp(0.01, 1.0);
    let turned = view.quarter_turns % 2 == 1;
    let base_w = (if turned { ih } else { iw } * scale).floor().max(1.0);
    let base_h = (if turned { iw } else { ih } * scale).floor().max(1.0);
    let zoom = view.zoom.clamp(0.25, 8.0);
    let w = (base_w * zoom).floor().max(1.0);
    let h = (base_h * zoom).floor().max(1.0);
    let max_pan_x = ((w - avail_w) / 2.0).max(0.0);
    let max_pan_y = ((h - avail_h) / 2.0).max(0.0);
    let pan_x = view.pan.0.clamp(-max_pan_x, max_pan_x);
    let pan_y = view.pan.1.clamp(-max_pan_y, max_pan_y);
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
            .radius(RADIUS_MD)
            .rotate(f32::from(view.quarter_turns) * std::f32::consts::FRAC_PI_2)
            .absolute(
                ((avail_w - w) / 2.0 + pan_x).floor(),
                ((avail_h - h) / 2.0 + pan_y).floor(),
            ),
        None => El::text(tr("chat.lightbox.unreadable"), FS_SMALL, ON_SCRIM_MUTED)
            .key("lightbox.error")
            .size(Size::Fixed(avail_w.min(360.0)), Size::Fixed(18.0)),
    };
    stage = stage.child(
        row()
            .size(Size::Fixed(avail_w), Size::Fixed(avail_h))
            .clip()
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
    let bar = lightbox_bar(state, &view, (&meta, zoom), avail_w);
    stage = stage.child(bar);
    Some(modal_overlay(width, height, backdrop, stage))
}

/// What the stage shows when the picture cannot be read.
fn unreadable_stage(state: &State, stage: El, avail_w: f32) -> El {
    let message = tr("chat.lightbox.unreadable");
    let retry_hovered = is_hovered(state, "lightbox.retry");
    let retry_label = tr("chat.retry");
    let retry_w = (text_width_px(&retry_label, FS_SMALL, true) + 1.0).ceil() + 16.0;
    stage
        .justify(Justify::Center)
        .gap(SPACE_LG)
        .child(
            El::text(message, FS_SMALL, ON_SCRIM)
                .key("lightbox.error")
                .size(Size::Fixed(avail_w.min(360.0)), Size::Fixed(18.0)),
        )
        .child(
            crate::view::widgets::press::Pressable::new("lightbox.retry", retry_label.clone())
                .rest(if retry_hovered {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(retry_w), Size::Fixed(28.0))
                        .radius(RADIUS_MD)
                        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                        .align(Align::Center)
                        .border(ON_SCRIM_MUTED, 1.0)
                        .child(
                            El::text(
                                retry_label,
                                FS_SMALL,
                                if retry_hovered {
                                    t().accent_foreground
                                } else {
                                    ON_SCRIM
                                },
                            )
                            .medium()
                            .size(
                                Size::Fixed(text_width_px(&tr("chat.retry"), FS_SMALL, true) + 1.0),
                                Size::Fixed(16.0),
                            ),
                        ),
                    |s: &mut State| s.retry_image_lightbox(),
                ),
        )
}

/// Name, size and position, then zoom, rotate, fit, step and close.
fn lightbox_bar(
    state: &State,
    view: &crate::state::LightboxView,
    (meta, zoom): (&str, f32),
    avail_w: f32,
) -> El {
    let total = view.position.1;
    // Bar controls: zoom out/percent/in, rotate, fit, then prev/next and close. Size the name and
    // meta columns from what the buttons actually take so the bar never overflows a narrow window.
    let button_count = 5.0 + if total > 1 { 2.0 } else { 0.0 };
    let percent_probe = format!("{}%", (zoom * 100.0).round() as u32);
    let percent_probe_w = (text_width_px(&percent_probe, FS_SMALL, false) + 1.0).ceil();
    let controls_w = button_count * 26.0 + percent_probe_w;
    let inner_bar = (avail_w - 24.0).max(40.0);
    let meta_w = (avail_w * 0.30)
        .floor()
        .min(150.0)
        .min((inner_bar * 0.35).floor());
    // name + spacer + meta + buttons + percent: gaps between all children.
    let gap_count = (button_count + 4.0 - 1.0).max(1.0);
    let name_w = (inner_bar - meta_w - controls_w - gap_count * 8.0 - 8.0)
        .max(0.0)
        .floor();
    let mut bar = row()
        .key("lightbox.bar")
        .size(Size::Fixed(avail_w), Size::Fixed(BAR_H))
        .padding(edges(SPACE_XL, 0.0, SPACE_XL, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            El::text(
                fit_text(&view.name, FS_SMALL, name_w, false),
                FS_SMALL,
                ON_SCRIM,
            )
            .medium()
            .size(Size::Fixed(name_w), Size::Fixed(16.0)),
        )
        .child(spacer())
        .child(
            El::text(
                fit_text(meta, FS_SMALL, meta_w, false),
                FS_SMALL,
                ON_SCRIM_MUTED,
            )
            .size(Size::Fixed(meta_w), Size::Fixed(16.0)),
        );
    // Zoom, rotate and fit controls (`NativeChatMediaViewer` pan-zoom dock): a percent readout
    // between the out and in buttons.
    let percent = format!("{}%", (zoom * 100.0).round() as u32);
    let percent_w = text_width_px(&percent, FS_SMALL, false).ceil() + 1.0;
    bar = bar
        .child(
            icon_button(
                state,
                AppIcon::Minus,
                "lightbox.zoom_out",
                &tr("chat_agents.lightbox.zoom_out"),
                ICON_MD,
                ON_SCRIM,
            )
            .on_press(|s: &mut State| s.zoom_image_lightbox(1.0 / 1.25)),
        )
        .child(
            El::text(percent, FS_SMALL, ON_SCRIM_MUTED)
                .size(Size::Fixed(percent_w), Size::Fixed(16.0)),
        )
        .child(
            icon_button(
                state,
                AppIcon::Plus,
                "lightbox.zoom_in",
                &tr("chat_agents.lightbox.zoom_in"),
                ICON_MD,
                ON_SCRIM,
            )
            .on_press(|s: &mut State| s.zoom_image_lightbox(1.25)),
        )
        .child(
            icon_button(
                state,
                AppIcon::Refresh,
                "lightbox.rotate",
                &tr("chat_agents.lightbox.rotate"),
                ICON_MD,
                ON_SCRIM,
            )
            .on_press(|s: &mut State| s.rotate_image_lightbox(true)),
        )
        .child(
            icon_button(
                state,
                AppIcon::Maximize,
                "lightbox.fit",
                &tr("chat_agents.lightbox.fit"),
                ICON_MD,
                ON_SCRIM,
            )
            .on_press(|s: &mut State| s.fit_image_lightbox()),
        );
    if total > 1 {
        bar = bar
            .child(
                icon_button(
                    state,
                    AppIcon::ChevronLeft,
                    "lightbox.prev",
                    &tr("chat.lightbox.prev"),
                    ICON_MD,
                    ON_SCRIM,
                )
                .on_press(|s: &mut State| s.step_image_lightbox(-1)),
            )
            .child(
                icon_button(
                    state,
                    AppIcon::ChevronRight,
                    "lightbox.next",
                    &tr("chat.lightbox.next"),
                    ICON_MD,
                    ON_SCRIM,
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
            ICON_MD,
            ON_SCRIM,
        )
        .on_press(|s: &mut State| s.close_image_lightbox()),
    );
    bar
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1x1 PNG.
    const PNG_1X1: [u8; 70] = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xfc,
        0xcf, 0xc0, 0x50, 0x0f, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xa9, 0x8c, 0x21, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    #[test]
    fn decode_cache_holds_its_buffer_and_decodes_a_new_one_fresh() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-view", "lightbox-cache");
        let state = State::new_with_data_dir(dir.join("data"));
        let first: Arc<[u8]> = Arc::from(&PNG_1X1[..]);
        let held = Arc::downgrade(&first);
        let image = decode(&state, &first).expect("decodes");
        let again = decode(&state, &first).expect("cached");
        assert!(Arc::ptr_eq(&image, &again));
        drop(first);
        assert!(
            held.upgrade().is_some(),
            "the cache keeps the address taken"
        );

        let second: Arc<[u8]> = Arc::from(&PNG_1X1[..]);
        let fresh = decode(&state, &second).expect("decodes");
        assert!(!Arc::ptr_eq(&image, &fresh));
    }
}
