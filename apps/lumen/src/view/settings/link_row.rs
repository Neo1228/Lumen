//! A settings row that opens another pane: icon tile, title over a one-line subtitle, the current
//! value and a chevron.

use crate::icons::{self, AppIcon};
use crate::state::{SettingsPane, SettingsSub};
use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_FS_PX, DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::SettingsCols;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{dim, fg_text, muted, over};

/// `color` at an alpha of `a` out of 255.
fn with_alpha(color: Color, a: u8) -> Color {
    Color::rgba(color.r, color.g, color.b, a)
}
use crate::view::widgets::{fixed_label, fixed_label_medium, is_hovered, spacer};

/// Height of a link row: `py-[9px]` around a 20px title and a 17px subtitle plus 2px between.
const LINK_ROW_H: f32 = 57.0;
const TILE: f32 = 32.0;
/// Width of a monospace glyph at the subtitle size.
const MONO_GLYPH_W: f32 = 7.2;

/// Shorten `text` to `max_chars` with an ellipsis in the middle.
fn mid_ellipsis(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars || max_chars < 5 {
        return text.to_owned();
    }
    let keep = max_chars - 1;
    let head = keep.div_ceil(3);
    let tail = keep - head;
    let start: String = chars[..head].iter().collect();
    let end: String = chars[chars.len() - tail..].iter().collect();
    format!("{start}…{end}")
}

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
    let value_w = if value.is_empty() {
        0.0
    } else {
        text_width_px(value, DESC_FS_PX, false) + 1.0
    };
    // Tile, gaps, value and chevron come off the width the text column may use.
    let raw_text_w = cols.content_w
        - TILE
        - 14.0
        - 14.0
        - 16.0
        - if value_w > 0.0 { value_w + 14.0 } else { 0.0 };
    // A pane too narrow for any text keeps the tile and chevron; the button label names the row.
    let narrow = raw_text_w < 48.0;
    let text_w = raw_text_w.max(48.0);
    let title_shown = fit_text(title, TITLE_FS_PX, text_w, true);
    let mut text = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(TITLE_LINE_H_PX + DESC_LINE_H_PX),
        )
        .justify(Justify::Center)
        .child(fixed_label_medium(
            &title_shown,
            TITLE_FS_PX,
            fg_text(),
            TITLE_LINE_H_PX,
        ));
    if !subtitle.is_empty() {
        text = text.child(match kind {
            Subtitle::Mono => {
                let shown = mid_ellipsis(subtitle, (text_w / MONO_GLYPH_W).floor() as usize);
                El::mono(shown, DESC_FS_PX, muted())
                    .size(Size::Fixed(text_w), Size::Fixed(DESC_LINE_H_PX))
            }
            Subtitle::Text => fixed_label(
                &fit_text(subtitle, DESC_FS_PX, text_w, false),
                DESC_FS_PX,
                muted(),
                DESC_LINE_H_PX,
            ),
        });
    }
    let mut item = row()
        .button(key.to_owned(), title.to_owned())
        .size(Size::Grow(1.0), Size::Fixed(LINK_ROW_H))
        .align(Align::Center)
        .gap(14.0)
        .radius(8.0)
        .on_press(move |s: &mut State| match target {
            LinkTarget::Pane(pane) => s.settings_select_pane(pane),
            LinkTarget::Sub(sub) => s.settings_open_sub(sub),
        })
        .child(
            row()
                .size(Size::Fixed(TILE), Size::Fixed(TILE))
                .radius(8.0)
                // `border-border/60 bg-muted/40`.
                .fill(over(with_alpha(t().accent, 102), t().card))
                .border(over(with_alpha(t().border, 153), t().card), 1.0)
                .center()
                .child(El::icon(
                    icon,
                    16.0,
                    if hovered { fg_text() } else { muted() },
                )),
        )
        .child(if narrow { spacer() } else { text });
    if value_w > 0.0 && !narrow {
        item = item.child(fixed_label(value, DESC_FS_PX, muted(), DESC_LINE_H_PX));
    }
    item.child(El::icon(
        icons::svg(AppIcon::ChevronRight),
        16.0,
        if hovered { fg_text() } else { dim() },
    ))
}
