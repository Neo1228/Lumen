//! Row of recently pasted or dropped image chips under the terminal toolbar: a thumbnail and the
//! file name per chip, newest first; pressing one opens the image.

use crate::theme_tokens::{SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::theme::{ALPHA_SOFT, ICON_SM};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_framework::Image;
use lumen_state::view_jobs::LoadCache;

use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{FS_SMALL, RADIUS_XS, divider, fg_text, muted, over};
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL, CONTROL_COMPACT};
use crate::view::theme::SPACE_2XS;

/// Height of the chip row.
pub(super) const CHIP_ROW_H: f32 = CONTROL;
const CHIP_H: f32 = CONTROL_COMPACT;
const THUMB: f32 = 16.0;
const CHIP_MAX_W: f32 = 150.0;
/// Largest file decoded for a thumbnail.
const MAX_THUMB_FILE: u64 = 4 * 1024 * 1024;
const CACHE: usize = 8;

thread_local! {
    static THUMBS: RefCell<LoadCache<PathBuf, Option<Arc<Image>>>> =
        const { RefCell::new(LoadCache::new(CACHE)) };
}

fn decode_thumbnail(path: &Path) -> Option<Arc<Image>> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_THUMB_FILE {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let decoded = lumen_editor::image_decode::decode_png(&bytes).ok()?;
    Image::new(decoded.width, decoded.height, decoded.rgba)
}

/// The thumbnail of `path`; `None` while it loads or when it cannot be decoded.
fn thumbnail(path: &Path) -> Option<Arc<Image>> {
    let owned = path.to_path_buf();
    THUMBS.with(|cache| {
        cache
            .borrow_mut()
            .get(owned.clone(), move || decode_thumbnail(&owned))
    })
}

/// Height the chip row takes above the grid (zero without chips or when switched off).
pub(super) fn recent_images_row_h(state: &State) -> f32 {
    if state.pane_prefs().terminal_image_previews && !state.terminal_recent_images().is_empty() {
        CHIP_ROW_H
    } else {
        0.0
    }
}

/// The chip row for a card `width` wide.
pub(super) fn terminal_chip_row(state: &State, width: f32, key_prefix: &str) -> El {
    let mut chips = row()
        .key(format!("{key_prefix}terminal.chips"))
        .role("list")
        .label(tr("terminal.chips.label"))
        .size(Size::Grow(1.0), Size::Fixed(CHIP_ROW_H))
        .padding(Edges::xy(SPACE_MD, SPACE_2XS))
        .gap(SPACE_SM)
        .align(Align::Center)
        .clip();
    let mut used = 16.0;
    for (index, chip) in state.terminal_recent_images().iter().enumerate() {
        let name = chip
            .path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let label = if chip.label.is_empty() {
            name
        } else {
            chip.label.clone()
        };
        let text_budget = CHIP_MAX_W - THUMB - 22.0;
        let shown = fit_text(&label, FS_SMALL, text_budget, false);
        let chip_w = THUMB + 8.0 + text_width_px(&shown, FS_SMALL, false) + 12.0;
        if used + chip_w > width {
            break;
        }
        used += chip_w + 6.0;
        let thumb = match thumbnail(&chip.path) {
            Some(image) => El::image(image)
                .size(Size::Fixed(THUMB), Size::Fixed(THUMB))
                .radius(RADIUS_XS),
            None => El::icon(icons::svg(AppIcon::File), ICON_SM, muted())
                .size(Size::Fixed(THUMB), Size::Fixed(THUMB)),
        };
        chips = chips.child(
            crate::view::widgets::press::Pressable::new(
                format!("{key_prefix}terminal.chip.{index}"),
                tr_args(
                    "terminal.chips.open",
                    &[(
                        "path",
                        lumen_i18n::Arg::Str(&chip.path.display().to_string()),
                    )],
                ),
            )
            .rest(fg_u8(ALPHA_SOFT))
            .build(
                row()
                    .size(Size::Fixed(chip_w), Size::Fixed(CHIP_H))
                    .padding(Edges::xy(SPACE_XS, 0.0))
                    .gap(SPACE_XS)
                    .align(Align::Center)
                    .border(over(divider(), crate::theme_tokens::terminal_bg()), 1.0)
                    .radius(RADIUS_XS)
                    .child(thumb)
                    .child(El::text(shown.clone(), FS_SMALL, fg_text()).size(
                        Size::Fixed(text_width_px(&shown, FS_SMALL, false) + 1.0),
                        Size::Fixed(LINE_H_SMALL),
                    )),
                move |s: &mut State| s.terminal_open_recent_image(index),
            )
            .hover_wash(state),
        );
    }
    chips
}
