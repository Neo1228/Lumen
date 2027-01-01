//! Image diff panel of Source Control: a changed raster image shown side by side, as an onion
//! skin or with a swipe split, under a caption naming what changed and a mode switch.

use crate::view::theme::ALPHA_ROW_HOVER;
use lumen_editor::image_compare::CompareMode;
use lumen_framework::Image;

use super::viewer::image_tool;
use crate::state::ImageDiff;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{FS_CAPTION, SPACE_MD, SPACE_LG, SPACE_XS, accent, divider, fg_text, muted};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::{hairline, spacer};
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL_COMPACT, CONTROL_LARGE};

const CAPTION_H: f32 = CONTROL_COMPACT;
const TOOLBAR_H: f32 = CONTROL_LARGE;

fn dims(image: Option<&lumen_editor::image_decode::DecodedImage>) -> Option<(u32, u32)> {
    image.map(|decoded| (decoded.width, decoded.height))
}

/// Caption text of one side.
fn side_caption(label: String, size: Option<(u32, u32)>) -> String {
    match size {
        Some((w, h)) => format!("{label} · {w} × {h}"),
        None => label,
    }
}

/// Side-by-side / onion / swipe comparison of a changed raster image.
pub(super) fn image_diff_panel(
    state: &State,
    image_view: &ImageDiff,
    decoded: lumen_editor::image_decode::DecodedImage,
    width: f32,
    height: f32,
) -> El {
    let image_area_h = (height - CAPTION_H - TOOLBAR_H - 2.0).max(40.0);
    let (iw, ih) = (decoded.width as f32, decoded.height as f32);
    let Some(image) = Image::new(decoded.width, decoded.height, decoded.rgba) else {
        return col().size(Size::Grow(1.0), Size::Fixed(height));
    };
    let scale = ((width - 16.0) / iw.max(1.0))
        .min((image_area_h - 16.0) / ih.max(1.0))
        .clamp(0.01, 1.0);
    let (w, h) = ((iw * scale).max(1.0), (ih * scale).max(1.0));
    let x = ((width - w) * 0.5).max(0.0);
    let y = ((image_area_h - h) * 0.5).max(0.0);
    let mode = image_view.mode;

    let before = dims(image_view.before.as_ref());
    let after = dims(image_view.after.as_ref());
    let (kind_label, kind_color) = match (before, after) {
        (None, Some(_)) => (tr("inspector.diff.image_added"), accent()),
        (Some(_), None) => (tr("inspector.diff.image_deleted"), muted()),
        (Some(a), Some(b)) if a != b => (tr("inspector.diff.image_resized"), accent()),
        _ => (tr("inspector.diff.image_modified"), muted()),
    };
    let kind_w = text_width_px(&kind_label, FS_CAPTION, true) + 4.0;
    let caption_label_w = ((width - 24.0 - 74.0 - kind_w) * 0.5 - 8.0).max(18.0);
    let before_caption = fit_text(
        &side_caption(tr("inspector.diff.image_before"), before),
        FS_CAPTION,
        caption_label_w,
        false,
    );
    let after_caption = fit_text(
        &side_caption(tr("inspector.diff.image_after"), after),
        FS_CAPTION,
        caption_label_w,
        false,
    );
    let caption = row()
        .key("diff.image.caption")
        .size(Size::Grow(1.0), Size::Fixed(CAPTION_H))
        .padding(Edges::xy(SPACE_LG, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            El::text(kind_label, FS_CAPTION, kind_color)
                .key("diff.image.kind")
                .medium()
                .fit_content(),
        )
        .child(
            El::text(before_caption, FS_CAPTION, muted())
                .key("diff.image.before")
                .fit_content(),
        )
        .child(El::text("→", FS_CAPTION, muted()).fit_content())
        .child(
            El::text(after_caption, FS_CAPTION, fg_text())
                .key("diff.image.after")
                .fit_content(),
        );

    let mode_button = |label: String, key: &str, active: bool| -> El {
        image_tool(label, key, active).hover_wash(state)
    };
    let mut bar = row()
        .key("diff.image.toolbar")
        .size(Size::Grow(1.0), Size::Fixed(TOOLBAR_H - 1.0))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(
            mode_button(
                tr("inspector.diff.image_side_by_side"),
                "diff.image.mode.side",
                matches!(mode, CompareMode::SideBySide),
            )
            .on_press(|s: &mut State| s.diff_image_set_side_by_side()),
        )
        .child(
            mode_button(
                tr("inspector.diff.image_onion"),
                "diff.image.mode.onion",
                matches!(mode, CompareMode::Onion(_)),
            )
            .on_press(|s: &mut State| s.diff_image_set_onion(128)),
        )
        .child(
            mode_button(
                tr("inspector.diff.image_swipe"),
                "diff.image.mode.swipe",
                matches!(mode, CompareMode::Swipe(_)),
            )
            .on_press(|s: &mut State| s.diff_image_set_swipe(128)),
        )
        .child(spacer());
    let percent = |value: u8| (u32::from(value) * 100 / 255) as usize;
    // The value label sits on whole pixels (a fractional width would push the stepper buttons
    // off the grid) and is dropped when the toolbar has no room for it.
    let mode_w: f32 = bar
        .children
        .iter()
        .map(|child| match child.style.width {
            Size::Fixed(w) => w + 4.0,
            _ => 0.0,
        })
        .sum();
    let value_text = |text: String| -> Option<El> {
        let w = text_width_px(&text, FS_CAPTION, false) + 1.0;
        let steppers = 26.0 * 2.0 + 8.0;
        (mode_w + 20.0 + steppers + w + 8.0 <= width).then(|| {
            El::text(text, FS_CAPTION, fg_text())
                .key("diff.image.value")
                .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL))
        })
    };
    match mode {
        CompareMode::Onion(alpha) => {
            bar = bar
                .child(
                    mode_button("-".into(), "diff.image.onion_less", false)
                        .label(tr("inspector.diff.image_less_after"))
                        .on_press(|s: &mut State| s.diff_image_step_onion(-32)),
                )
                .children(value_text(tr_args(
                    "inspector.diff.image_opacity",
                    &[("percent", Arg::Usize(percent(alpha)))],
                )))
                .child(
                    mode_button("+".into(), "diff.image.onion_more", false)
                        .label(tr("inspector.diff.image_more_after"))
                        .on_press(|s: &mut State| s.diff_image_step_onion(32)),
                );
        }
        CompareMode::Swipe(position) => {
            bar = bar
                .child(
                    mode_button("<".into(), "diff.image.swipe_left", false)
                        .label(tr("inspector.diff.image_swipe_left"))
                        .on_press(|s: &mut State| s.diff_image_step_swipe(-32)),
                )
                .children(value_text(tr_args(
                    "inspector.diff.image_split",
                    &[("percent", Arg::Usize(percent(position)))],
                )))
                .child(
                    mode_button(">".into(), "diff.image.swipe_right", false)
                        .label(tr("inspector.diff.image_swipe_right"))
                        .on_press(|s: &mut State| s.diff_image_step_swipe(32)),
                );
        }
        CompareMode::SideBySide => {}
    }
    let _ = state;
    col()
        .key("diff.image")
        .role("group")
        .label(tr("inspector.diff.image_panel"))
        .size(Size::Grow(1.0), Size::Fixed(height))
        .clip()
        .child(caption)
        .child(hairline(divider(), 1.0))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(image_area_h))
                .fill(fg_u8(ALPHA_ROW_HOVER))
                .clip()
                .child(
                    El::image(image)
                        .key("diff.image.bitmap")
                        .absolute(x, y)
                        .size(Size::Fixed(w), Size::Fixed(h)),
                ),
        )
        .child(hairline(divider(), 1.0))
        .child(bar)
}
