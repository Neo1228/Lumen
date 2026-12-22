//! A settings navigation row without a leading icon tile (the reference's Editor and diffs row).
//! Geometry matches `SettingsNavigationRow` with no `icon`: title over a small description, the
//! current value at the right, and a chevron.

use crate::icons::{self, AppIcon};
use crate::state::SettingsSub;
use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::SettingsCols;
use crate::view::text::{fit_text_weight, text_width_px_weight, wrap_to_width};
use crate::view::theme::{ICON_LG, RADIUS_MD};
use crate::view::theme::{dim, fg_text, muted};
use crate::view::widgets::{fixed_label, fixed_label_medium, is_hovered};

const LINK_ROW_H: f32 = 57.0;
const TITLE_FS_PX: f32 = 14.0;
const TITLE_LINE_H_PX: f32 = 20.0;
const DESC_FS_PX: f32 = 12.5;
const DESC_LINE_H_PX: f32 = 17.0;

/// A link row with no icon tile: title, description, value and chevron.
pub(in crate::view) fn plain_link_row(
    state: &State,
    cols: SettingsCols,
    key: &str,
    title: &str,
    subtitle: &str,
    value: &str,
    target: SettingsSub,
) -> El {
    let title = &tr(title);
    let subtitle = &tr(subtitle);
    let hovered = is_hovered(state, key);
    // Gap to the chevron and the chevron itself (`gap-3.5`, `size-4`).
    let span_w = (cols.content_w - 14.0 - 16.0).max(0.0);
    let narrow = span_w < 48.0;
    let value_max_w = (span_w * 0.45).floor();
    let value_shown = if value.is_empty() || narrow {
        String::new()
    } else {
        fit_text_weight(
            value,
            DESC_FS_PX,
            value_max_w,
            lumen_framework::FontWeight::Regular,
        )
    };
    let value_w = if value_shown.is_empty() {
        0.0
    } else {
        text_width_px_weight(
            &value_shown,
            DESC_FS_PX,
            lumen_framework::FontWeight::Regular,
        ) + 1.0
    };
    let value_gap = if value_w > 0.0 { 14.0 } else { 0.0 };
    let mut text_w = (span_w - value_w - value_gap).max(0.0);
    let mut value_shown = value_shown;
    if text_w < 120.0 && value_w > 0.0 {
        value_shown.clear();
        text_w = span_w;
    }
    let button = crate::view::widgets::press::Pressable::new(key.to_owned(), title.to_owned())
        .build(
            row()
                .size(Size::Grow(1.0), Size::Fixed(LINK_ROW_H))
                .align(Align::Center)
                .gap(14.0)
                .radius(RADIUS_MD),
            move |s: &mut State| s.settings_open_sub(target),
        );
    if narrow {
        return button.child(El::icon(
            icons::svg(AppIcon::ChevronRight),
            ICON_LG,
            if hovered { fg_text() } else { dim() },
        ));
    }
    let title_lines = wrap_to_width(title, TITLE_FS_PX, text_w, true);
    let title_h = TITLE_LINE_H_PX * title_lines.len().max(1) as f32;
    let mut title_col = col().size(Size::Fixed(text_w), Size::Fixed(title_h));
    for line in &title_lines {
        title_col = title_col.child(fixed_label_medium(
            line,
            TITLE_FS_PX,
            fg_text(),
            TITLE_LINE_H_PX,
        ));
    }
    let mut text_h = title_h;
    let mut text = col()
        .size(Size::Grow(1.0), Size::Fixed(text_h))
        .justify(Justify::Center)
        .child(title_col);
    if !subtitle.is_empty() {
        let lines = wrap_to_width(subtitle, DESC_FS_PX, text_w, false);
        let sub_h = DESC_LINE_H_PX * lines.len().max(1) as f32;
        text_h += sub_h;
        let mut sub_col = col().size(Size::Fixed(text_w), Size::Fixed(sub_h));
        for line in &lines {
            sub_col = sub_col.child(fixed_label(line, DESC_FS_PX, muted(), DESC_LINE_H_PX));
        }
        text = text.child(sub_col);
    }
    text.style.height = Size::Fixed(text_h);
    let row_h = LINK_ROW_H.max(text_h + 20.0);
    let mut item = button.size(Size::Grow(1.0), Size::Fixed(row_h)).child(text);
    if !value_shown.is_empty() {
        item = item.child(fixed_label(
            &value_shown,
            DESC_FS_PX,
            muted(),
            DESC_LINE_H_PX,
        ));
    }
    item.child(El::icon(
        icons::svg(AppIcon::ChevronRight),
        ICON_LG,
        if hovered { fg_text() } else { dim() },
    ))
}
