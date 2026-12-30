//! A settings row that opens another pane: icon tile, title over a one-line subtitle, the current
//! value and a chevron.

use crate::icons::{self, AppIcon};
use crate::state::{SettingsPane, SettingsSub};
use crate::theme_tokens::SPACE_XL_PLUS;
use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_FS_PX, DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::SettingsCols;
use crate::view::text::{fit_mono_head, fit_text_weight, text_width_px_weight, wrap_to_width};
use crate::view::theme::{ICON_LG, RADIUS_LG, RADIUS_MD};
use crate::view::theme::{dim, fg_text, muted, over, wash};

/// `color` at an alpha of `a` out of 255.
fn with_alpha(color: Color, a: u8) -> Color {
    // `/N%` scales the colour's own alpha (the border token is already translucent white).
    let scaled = (f32::from(color.a) * f32::from(a) / 255.0).round() as u8;
    wash(color, scaled)
}

/// The icon tile: `bg-muted/40` under a `border-border/60` hairline.
fn tile_colors() -> (Color, Color) {
    let fill = over(with_alpha(t().secondary, 102), t().card);
    (fill, over(with_alpha(t().border, 153), fill))
}
use crate::view::widgets::{fixed_label, fixed_label_medium, is_hovered, spacer};

/// Height of a link row: `py-[9px]` around a 20px title and a 17px subtitle plus 2px between.
const LINK_ROW_H: f32 = 57.0;
const TILE: f32 = 32.0;
/// How the subtitle is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::view) enum Subtitle {
    /// Prose in the muted small face.
    Text,
    /// A path or command in the monospace face.
    Mono,
}

/// What a link row opens.
#[derive(Clone, Copy)]
pub(in crate::view) enum LinkTarget {
    Pane(SettingsPane),
    Sub(SettingsSub),
}

impl From<SettingsPane> for LinkTarget {
    fn from(pane: SettingsPane) -> Self {
        Self::Pane(pane)
    }
}

impl From<SettingsSub> for LinkTarget {
    fn from(sub: SettingsSub) -> Self {
        Self::Sub(sub)
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "one argument per visible part of the row"
)]
pub(in crate::view) fn link_row(
    state: &State,
    cols: SettingsCols,
    key: &str,
    icon: &'static str,
    title: &str,
    subtitle: &str,
    kind: Subtitle,
    value: &str,
    target: impl Into<LinkTarget>,
) -> El {
    let target = target.into();
    let title = &tr(title);
    // A path is shown as it is; prose goes through the catalogue.
    let subtitle = &if kind == Subtitle::Text {
        tr(subtitle)
    } else {
        subtitle.to_owned()
    };
    let hovered = is_hovered(state, key);
    // Tile, gaps and chevron come off the width the label/value span may use (`gap-3.5`).
    let span_w = (cols.content_w - TILE - 14.0 - 14.0 - 16.0).max(0.0);
    // A pane too narrow for any text keeps the tile and chevron; the button label names the row.
    let narrow = span_w < 48.0;
    // The value keeps at most 45% of the span (`@xs/nav-row:max-w-[45%] truncate`).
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
        // Very narrow rows give the title the full span and drop the value text.
        value_shown.clear();
        text_w = span_w;
    }
    if narrow {
        let item = crate::view::widgets::press::Pressable::new(key.to_owned(), title.to_owned())
            .build(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(LINK_ROW_H))
                    .align(Align::Center)
                    .gap(SPACE_XL_PLUS)
                    .radius(RADIUS_MD)
                    .child(
                        row()
                            .size(Size::Fixed(TILE), Size::Fixed(TILE))
                            .radius(RADIUS_LG)
                            .fill(tile_colors().0)
                            .border(tile_colors().1, 1.0)
                            .center()
                            .child(El::icon(
                                icon,
                                ICON_LG,
                                if hovered { fg_text() } else { muted() },
                            )),
                    )
                    .child(spacer()),
                move |s: &mut State| match target {
                    LinkTarget::Pane(pane) => s.settings_select_pane(pane),
                    LinkTarget::Sub(sub) => s.settings_open_sub(sub),
                },
            );
        return item.child(El::icon(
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
        match kind {
            Subtitle::Mono => {
                // The path stays one line, cut at the tail with the full path in the label.
                let shown = fit_mono_head(subtitle, DESC_FS_PX, text_w);
                text_h += DESC_LINE_H_PX;
                text = text.child(
                    El::mono(shown, DESC_FS_PX, muted())
                        .size(Size::Fixed(text_w), Size::Fixed(DESC_LINE_H_PX)),
                );
            }
            Subtitle::Text => {
                let lines = wrap_to_width(subtitle, DESC_FS_PX, text_w, false);
                let sub_h = DESC_LINE_H_PX * lines.len().max(1) as f32;
                text_h += sub_h;
                let mut sub_col = col().size(Size::Fixed(text_w), Size::Fixed(sub_h));
                for line in &lines {
                    sub_col = sub_col.child(fixed_label(line, DESC_FS_PX, muted(), DESC_LINE_H_PX));
                }
                text = text.child(sub_col);
            }
        }
    }
    text.style.height = Size::Fixed(text_h);
    // `py-3` around the text block; the 57px minimum keeps the one-line rhythm.
    let row_h = LINK_ROW_H.max(text_h + 20.0);
    let mut item = crate::view::widgets::press::Pressable::new(key.to_owned(), title.to_owned())
        .build(
            row()
                .size(Size::Grow(1.0), Size::Fixed(row_h))
                .align(Align::Center)
                .gap(SPACE_XL_PLUS)
                .radius(RADIUS_MD)
                .child(
                    row()
                        .size(Size::Fixed(TILE), Size::Fixed(TILE))
                        .radius(RADIUS_LG)
                        // `border-border/60 bg-muted/40`.
                        .fill(tile_colors().0)
                        .border(tile_colors().1, 1.0)
                        .center()
                        .child(El::icon(
                            icon,
                            ICON_LG,
                            if hovered { fg_text() } else { muted() },
                        )),
                )
                .child(text),
            move |s: &mut State| match target {
                LinkTarget::Pane(pane) => s.settings_select_pane(pane),
                LinkTarget::Sub(sub) => s.settings_open_sub(sub),
            },
        );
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
