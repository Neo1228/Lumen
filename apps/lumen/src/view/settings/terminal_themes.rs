//! Terminal theme library: the bundled colour schemes as swatch cards in Settings > Terminal.
//! A card previews the scheme's background, foreground text and eight ANSI colours; pressing
//! one makes it the terminal's colour scheme, and the first card returns to the named palette.

use crate::view::theme::ALPHA_ROW_HOVER;
use crate::view::theme::RADIUS_XS;
use lumen_framework::{Align, Color, Edges, El, Size, col, row};
use lumen_terminal::terminal::theme_library::BundledScheme;

use super::rows::{SettingsCols, label_block};
use crate::state::State;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::text::fit_text;
use crate::view::theme::{FS_SMALL, RADIUS_SM, SPACE_MD, SPACE_SM, SPACE_XS, accent, divider, fg_text, muted, over, t};
use crate::view::theme::{FS_CAPTION, SPACE_LG};
use crate::view::theme::{LINE_H_SMALL};

const MIN_CARD_W: f32 = 148.0;
const SWATCH_H: f32 = 44.0;
const CARD_H: f32 = 72.0;
const GAP: f32 = SPACE_MD;
const PAD_Y: f32 = SPACE_LG;

fn rgb(color: (u8, u8, u8)) -> Color {
    Color::rgb(color.0, color.1, color.2)
}

/// One scheme card: swatch on top, name below.
fn scheme_card(scheme: &BundledScheme, selected: bool, key_prefix: &str, card_w: f32) -> El {
    let id = scheme.id;
    let background = rgb(scheme.background);
    let mut dots = row()
        .gap(SPACE_XS)
        .align(Align::Center)
        .size(Size::Grow(1.0), Size::Fixed(8.0));
    for index in [1usize, 2, 3, 4, 5, 6, 7] {
        dots = dots.child(
            col()
                .size(Size::Fixed(8.0), Size::Fixed(8.0))
                .radius(RADIUS_XS)
                .fill(rgb(scheme.normal[index])),
        );
    }
    let swatch = col()
        .size(Size::Fixed(card_w - 2.0), Size::Fixed(SWATCH_H))
        .fill(background)
        .padding(Edges::xy(SPACE_MD, SPACE_SM))
        .gap(SPACE_XS)
        .child(
            El::mono("Aa ~/lumen", FS_CAPTION, rgb(scheme.foreground)) // i18n-ignore
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        )
        .child(dots);
    let name = fit_text(scheme.label, FS_SMALL, card_w - 16.0, false);
    crate::view::widgets::press::Pressable::new(
        format!("{key_prefix}terminal.scheme.{id}"),
        tr_args(
            "settings.terminal.scheme_card",
            &[("name", lumen_i18n::Arg::Str(scheme.label))],
        ),
    )
    .frame(col())
    .checked(selected)
    .size(Size::Fixed(card_w), Size::Fixed(CARD_H))
    .border(
        if selected {
            accent()
        } else {
            over(divider(), t().surface_raised)
        },
        if selected { 2.0 } else { 1.0 },
    )
    .radius(RADIUS_SM)
    .clip()
    .child(swatch)
    .child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(CARD_H - SWATCH_H - 2.0))
            .padding(Edges::xy(SPACE_MD, 0.0))
            .align(Align::Center)
            .child(
                El::text(name, FS_SMALL, if selected { fg_text() } else { muted() })
                    .fit_content(),
            ),
    )
    .on_press(move |s: &mut State| s.set_terminal_scheme(id))
}

/// The card that returns to the named palette.
fn palette_card(selected: bool, key_prefix: &str, card_w: f32) -> El {
    crate::view::widgets::press::Pressable::new(
        format!("{key_prefix}terminal.scheme.default"),
        tr("settings.terminal.scheme_default_label"),
    )
    .frame(col())
    .checked(selected)
    .size(Size::Fixed(card_w), Size::Fixed(CARD_H))
    .border(
        if selected {
            accent()
        } else {
            over(divider(), t().surface_raised)
        },
        if selected { 2.0 } else { 1.0 },
    )
    .radius(RADIUS_SM)
    .fill(fg_u8(ALPHA_ROW_HOVER))
    .center()
    .child(
        El::text(
            tr("settings.terminal.scheme_default"),
            FS_SMALL,
            if selected { fg_text() } else { muted() },
        )
        .fit_content(),
    )
    .on_press(|s: &mut State| s.set_terminal_scheme(""))
}

/// The library as one settings row: the title block over wrapped scheme cards.
pub(super) fn terminal_theme_library_row(state: &State, cols: SettingsCols, kp: &str) -> El {
    let width = cols.content_w;
    let (label, label_h) = label_block(
        &tr("settings.terminal.bundled_schemes"),
        &tr("settings.terminal.theme_library_desc"),
        width,
        false,
    );
    let selected = state.terminal_scheme().map(|scheme| scheme.id);
    let per_row = (((width + GAP) / (MIN_CARD_W + GAP)).floor() as usize).max(1);
    let card_w = ((width - GAP * (per_row - 1) as f32) / per_row as f32).floor();
    let mut cards: Vec<El> = vec![palette_card(selected.is_none(), kp, card_w)];
    for scheme in State::bundled_terminal_schemes() {
        cards.push(scheme_card(scheme, selected == Some(scheme.id), kp, card_w));
    }
    let lines = cards.len().div_ceil(per_row);
    let grid_h = lines as f32 * CARD_H + (lines.saturating_sub(1)) as f32 * GAP;
    let mut grid = col()
        .key(format!("{kp}terminal.schemes"))
        .role("group")
        .label(tr("settings.terminal.theme_library"))
        .size(Size::Fixed(width), Size::Fixed(grid_h))
        .gap(GAP);
    let mut cards = cards.into_iter();
    for _ in 0..lines {
        let mut line = row().size(Size::Fixed(width), Size::Fixed(CARD_H)).gap(GAP);
        for card in cards.by_ref().take(per_row) {
            line = line.child(card);
        }
        grid = grid.child(line);
    }
    col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(PAD_Y * 2.0 + label_h + 10.0 + grid_h),
        )
        .padding(Edges::xy(0.0, PAD_Y))
        .gap(SPACE_MD)
        .child(label)
        .child(grid)
}
