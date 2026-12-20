//! Terminal theme library: the bundled colour schemes as swatch cards in Settings > Terminal.
//! A card previews the scheme's background, foreground text and eight ANSI colours; pressing
//! one makes it the terminal's colour scheme, and the first card returns to the named palette.

use lumen_framework::{Align, Color, Edges, El, Size, col, row};
use lumen_terminal::terminal::theme_library::BundledScheme;

use super::rows::{SettingsCols, label_block};
use crate::state::State;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::text::fit_text;
use crate::view::theme::{FS_CAPTION, RADIUS_SM, accent, divider, fg_text, muted, over, t};
use crate::view::widgets::ElExt;

const MIN_CARD_W: f32 = 148.0;
const SWATCH_H: f32 = 44.0;
const CARD_H: f32 = 70.0;
const GAP: f32 = 10.0;
const PAD_Y: f32 = 12.0;

fn rgb(color: (u8, u8, u8)) -> Color {
    Color::rgb(color.0, color.1, color.2)
}

/// One scheme card: swatch on top, name below.
fn scheme_card(scheme: &BundledScheme, selected: bool, key_prefix: &str, card_w: f32) -> El {
    let id = scheme.id;
    let background = rgb(scheme.background);
    let mut dots = row()
        .gap(3.0)
        .align(Align::Center)
        .size(Size::Grow(1.0), Size::Fixed(8.0));
    for index in [1usize, 2, 3, 4, 5, 6, 7] {
        dots = dots.child(
            col()
                .size(Size::Fixed(8.0), Size::Fixed(8.0))
                .radius(2.0)
                .fill(rgb(scheme.normal[index])),
        );
    }
    let swatch = col()
        .size(Size::Fixed(card_w - 2.0), Size::Fixed(SWATCH_H))
        .fill(background)
        .padding(Edges::xy(8.0, 6.0))
        .gap(4.0)
        .child(
            El::mono("Aa ~/lumen", 11.0, rgb(scheme.foreground)) // i18n-ignore
                .size(Size::Grow(1.0), Size::Fixed(16.0)),
        )
        .child(dots);
    let name = fit_text(scheme.label, FS_CAPTION, card_w - 16.0, false);
    col()
        .button(
            format!("{key_prefix}terminal.scheme.{id}"),
            tr_args(
                "settings.terminal.scheme_card",
                &[("name", crate::state::i18n::Arg::Str(scheme.label))],
            ),
        )
        .checked(selected)
        .size(Size::Fixed(card_w), Size::Fixed(CARD_H))
        .border(
            if selected {
                accent()
            } else {
                over(divider(), t().card)
            },
            if selected { 2.0 } else { 1.0 },
        )
        .radius(RADIUS_SM)
        .clip()
        .child(swatch)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CARD_H - SWATCH_H - 2.0))
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .child(
                    El::text(name, FS_CAPTION, if selected { fg_text() } else { muted() })
                        .fit_content(),
                ),
        )
        .on_press(move |s: &mut State| s.set_terminal_scheme(id))
}

/// The card that returns to the named palette.
fn palette_card(selected: bool, key_prefix: &str, card_w: f32) -> El {
    col()
        .button(
            format!("{key_prefix}terminal.scheme.default"),
            tr("settings.terminal.scheme_default_label"),
        )
        .checked(selected)
        .size(Size::Fixed(card_w), Size::Fixed(CARD_H))
        .border(
            if selected {
                accent()
            } else {
                over(divider(), t().card)
            },
            if selected { 2.0 } else { 1.0 },
        )
        .radius(RADIUS_SM)
        .fill(fg_u8(8))
        .center()
        .child(
            El::text(
                tr("settings.terminal.scheme_default"),
                FS_CAPTION,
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
        .gap(10.0)
        .child(label)
        .child(grid)
}
