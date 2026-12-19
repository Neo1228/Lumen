//! The contextual product tour modal: five steps about Lumen's own surfaces with a keycap
//! footer and a persisted seen flag.

use crate::state::TourStep;
use crate::state::i18n::Arg;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{text_width_px, wrap_to_width};
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_CAPTION, FS_SMALL, RADIUS_MD, SCRIM_ALPHA, divider, edges, fg_body,
    fg_text, muted, over,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_semibold, hairline, modal_overlay, scrim, spacer,
};

const PANEL_W: f32 = 560.0;
const PANEL_PAD: f32 = 24.0;
const BODY_LINE_H: f32 = 20.0;

fn tour_button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let text_w = text_width_px(label, FS_SMALL, true);
    let width = ((text_w + 24.0).max(48.0) / 4.0).ceil() * 4.0;
    let hovered = state.input().hovered == Some(key);
    let (fill, color) = if primary {
        (
            if hovered {
                over(
                    Color::rgba(t().primary.r, t().primary.g, t().primary.b, 230),
                    t().panel_surface,
                )
            } else {
                t().primary
            },
            t().primary_foreground,
        )
    } else if hovered {
        (fg_u8(ALPHA_HOVER), fg_text())
    } else {
        (Color::TRANSPARENT, muted())
    };
    row()
        .button(key, label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(32.0))
        .radius(RADIUS_MD)
        .fill(fill)
        .center()
        .on_press(press)
        .child(
            El::text(label.to_owned(), FS_SMALL, color)
                .medium()
                .size(Size::Fixed(text_w + 1.0), Size::Fixed(16.0)),
        )
}

/// The tour card overlay, when the tour is open.
pub(in crate::view) fn tour_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !state.tour_visible() {
        return None;
    }
    let step = state.tour_step();
    let panel_w = PANEL_W.min((width - 32.0).max(300.0));
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let title = tr("tour.title");
    let step_title = tr(step.title_id());
    let body = tr(step.body_id());
    let lines = wrap_to_width(&body, FS_BODY, inner_w, false);
    let body_h = (lines.len() as f32 * BODY_LINE_H).max(BODY_LINE_H);
    let panel_h = 2.0 + 2.0 * PANEL_PAD + 26.0 + 22.0 + body_h + 1.0 + 4.0 + 45.0 + 6.0 * 8.0;
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let progress = tr_args(
        "tour.step",
        &[
            ("current", Arg::Usize(step.index() + 1)),
            ("total", Arg::Usize(TourStep::ALL.len())),
        ],
    );
    let mut bars = row()
        .size(Size::Grow(1.0), Size::Fixed(4.0))
        .gap(8.0)
        .align(Align::Center);
    let muted_color = muted();
    let done = Color::rgba(
        muted_color.r,
        muted_color.g,
        muted_color.b,
        (f32::from(muted_color.a) * 0.7).round() as u8,
    );
    let upcoming = Color::rgba(
        muted_color.r,
        muted_color.g,
        muted_color.b,
        (f32::from(muted_color.a) * 0.25).round() as u8,
    );
    for candidate in TourStep::ALL {
        let active = candidate == step;
        let past = candidate.index() < step.index();
        let bar_w = if active { 40.0 } else { 24.0 };
        let fill = if active {
            t().foreground
        } else if past {
            done
        } else {
            upcoming
        };
        bars = bars.child(
            row()
                .size(Size::Fixed(bar_w), Size::Fixed(4.0))
                .radius(2.0)
                .fill(fill),
        );
    }
    let mut body_col = col().size(Size::Grow(1.0), Size::Fixed(body_h)).gap(0.0);
    for line in &lines {
        body_col = body_col.child(
            El::text(line.clone(), FS_BODY, fg_body())
                .fit_content()
                .height(Size::Fixed(BODY_LINE_H)),
        );
    }
    let is_last = step.next().is_none();
    let mut buttons = row()
        .size(Size::Grow(1.0), Size::Fixed(32.0))
        .gap(8.0)
        .align(Align::Center)
        .child(tour_button(
            state,
            "tour.skip",
            &tr("tour.skip"),
            false,
            |s: &mut State| s.tour_skip(),
        ))
        .child(spacer());
    if step.previous().is_some() {
        buttons = buttons.child(tour_button(
            state,
            "tour.back",
            &tr("tour.back"),
            false,
            |s: &mut State| s.tour_previous(),
        ));
    }
    buttons = buttons.child(tour_button(
        state,
        "tour.next",
        &if is_last {
            tr("tour.done")
        } else {
            tr("tour.next")
        },
        true,
        |s: &mut State| s.tour_next(),
    ));
    let footer = col()
        .size(Size::Grow(1.0), Size::Fixed(45.0))
        .gap(0.0)
        .child(hairline(divider(), 1.0))
        .child(
            buttons
                .padding(edges(0.0, 12.0, 0.0, 0.0))
                .size(Size::Grow(1.0), Size::Grow(1.0)),
        );
    let panel = dialog_surface("tour.dialog")
        .role("dialog")
        .label(title.clone())
        .padding(Edges::all(PANEL_PAD))
        .gap(8.0)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(26.0))
                .gap(8.0)
                .align(Align::Center)
                .child(fixed_label_semibold(&title, 18.0, fg_text(), 26.0))
                .child(spacer())
                .child(fixed_label(&progress, FS_CAPTION, muted(), 16.0)),
        )
        .child(
            El::text(step_title, 16.0, fg_text())
                .semibold()
                .fit_content()
                .height(Size::Fixed(22.0)),
        )
        .child(body_col)
        .child(spacer())
        .child(hairline(divider(), 1.0))
        .child(bars)
        .child(footer);
    let scrim_el = scrim(
        "tour.scrim",
        &tr("tour.close"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.tour_skip(),
    );
    Some(modal_overlay(
        width,
        height,
        scrim_el,
        panel.absolute(left, top),
    ))
}
