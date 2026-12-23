//! The contextual product tour modal: five steps about Lumen's own surfaces with a keycap
//! footer and a persisted seen flag.

use crate::state::TourStep;
use crate::state::i18n::Arg;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{ALPHA_FAINT, ALPHA_ROW_HOVER, RADIUS_3XL, RADIUS_XXS};
use crate::view::theme::{FS_2XL, ICON_XL, RADIUS_MD, RADIUS_XS};
use crate::view::theme::{FS_BODY, FS_CAPTION, SCRIM_ALPHA, edges, fg_text, muted, over, wash};
use crate::view::widgets::enter::tour_target_ring;
use crate::view::widgets::{dialog_surface, fixed_label, modal_overlay, scrim, spacer};

const BODY_LINE_H: f32 = 20.0;

fn tour_button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    crate::view::widgets::controls::dialog_button(
        state,
        key,
        label,
        if primary {
            crate::view::widgets::controls::ButtonVariant::Primary
        } else {
            crate::view::widgets::controls::ButtonVariant::Ghost
        },
        false,
        press,
    )
}

/// The tour card overlay, when the tour is open: a two-column feature tip with the step list
/// on the left and an illustrative preview on the right.
pub(in crate::view) fn tour_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !state.tour_visible() {
        return None;
    }
    const PANEL: f32 = 900.0;
    const PANEL_H: f32 = 420.0;
    const PAD: f32 = 28.0;
    let step = state.tour_step();
    let panel_w = PANEL.min((width - 32.0).max(300.0));
    let panel_h = PANEL_H.min((height - 48.0).max(260.0));
    let left_w = ((panel_w - 2.0) * 0.5).round();
    let right_w = panel_w - 2.0 - left_w;
    let inner_w = left_w - 2.0 * PAD;
    let title = tr("tour.title");
    let step_title = tr(step.title_id());
    // The catalog writes the primary modifier as `Mod+`; show the platform's key caps.
    let body = if cfg!(target_os = "macos") {
        tr(step.body_id())
            .replace("Mod+Shift+", "\u{2318}\u{21e7}")
            .replace("Mod+", "\u{2318}")
    } else {
        tr(step.body_id()).replace("Mod+", "Ctrl+")
    };
    let lines = wrap_to_width(&body, FS_BODY, inner_w, false);
    let body_h = (lines.len() as f32 * BODY_LINE_H).max(BODY_LINE_H);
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
        .size(Size::Fixed(inner_w), Size::Fixed(4.0))
        .gap(6.0)
        .align(Align::Center);
    let muted_color = muted();
    let done = wash(muted_color, (f32::from(muted_color.a) * 0.7).round() as u8);
    let upcoming = wash(muted_color, (f32::from(muted_color.a) * 0.25).round() as u8);
    for candidate in TourStep::ALL {
        let active = candidate == step;
        let past = candidate.index() < step.index();
        let bar_w = if active { 36.0 } else { 20.0 };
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
                .radius(RADIUS_XXS)
                .fill(fill),
        );
    }
    let mut body_col = col().size(Size::Grow(1.0), Size::Fixed(body_h)).gap(0.0);
    for line in &lines {
        body_col = body_col.child(
            El::text(line.clone(), FS_BODY, muted())
                .fit_content()
                .height(Size::Fixed(BODY_LINE_H)),
        );
    }
    let is_last = step.next().is_none();
    let mut buttons = row()
        .size(Size::Fixed(inner_w), Size::Fixed(32.0))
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
    let left_col = col()
        .size(Size::Fixed(left_w), Size::Fixed(panel_h - 2.0))
        .padding(edges(PAD, PAD, PAD, PAD))
        .gap(10.0)
        .child(bars)
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(16.0))
                .gap(8.0)
                .align(Align::Center)
                .child(fixed_label(&title, FS_CAPTION, muted(), 16.0))
                .child(spacer())
                .child(fixed_label(&progress, FS_CAPTION, muted(), 16.0)),
        )
        .child(
            El::text(
                fit_text(&step_title, 22.0, inner_w, true),
                FS_2XL,
                fg_text(),
            )
            .semibold()
            .size(Size::Fixed(inner_w), Size::Fixed(30.0)),
        )
        .child(body_col)
        .child(spacer())
        .child(buttons);

    // Right illustration: a tinted canvas holding a small product preview card.
    let preview_w = (right_w - 80.0).clamp(180.0, 340.0);
    let preview_h = 220.0_f32.min(panel_h - 96.0).max(140.0);
    let icon_w = 40.0_f32;
    let step_icon = match step {
        TourStep::Workspaces => crate::icons::AppIcon::Workspaces,
        TourStep::Agents => crate::icons::AppIcon::Bot,
        TourStep::Approvals => crate::icons::AppIcon::ShieldQuestion,
        TourStep::Terminal => crate::icons::AppIcon::Terminal,
        TourStep::Browser => crate::icons::AppIcon::Globe,
    };
    // Contextual tour target ring (`::before`): 1 px ring at 72% plus a 1 px 18% glow,
    // inset -2 px around the 40 px icon, pulsing 1.8 s ease-out infinite.
    let ring_base = t().ring;
    let ring_glow = row()
        .key("tour.ring.glow")
        .size(Size::Fixed(46.0), Size::Fixed(46.0))
        .radius(RADIUS_3XL)
        .border(wash(ring_base, 46), 1.0)
        .absolute(-3.0, -3.0)
        .flash(tour_target_ring());
    let ring = row()
        .key("tour.ring")
        .size(Size::Fixed(44.0), Size::Fixed(44.0))
        .radius(RADIUS_3XL)
        .border(wash(ring_base, 184), 1.0)
        .absolute(-2.0, -2.0)
        .flash(tour_target_ring());
    let preview_card = col()
        .size(Size::Fixed(preview_w), Size::Fixed(preview_h))
        .fill(t().dialog_surface)
        .border(over(t().border, t().dialog_surface), 1.0)
        .radius(crate::theme_tokens::RADIUS_LG)
        .padding(edges(16.0, 16.0, 16.0, 16.0))
        .gap(10.0)
        .child(ring_glow)
        .child(ring)
        .child(
            row()
                .size(Size::Fixed(preview_w - 32.0), Size::Fixed(40.0))
                .gap(10.0)
                .align(Align::Center)
                .child(
                    row()
                        .size(Size::Fixed(icon_w), Size::Fixed(icon_w))
                        .radius(RADIUS_MD)
                        .fill(crate::view::theme::accent())
                        .center()
                        .child(El::icon(
                            crate::icons::svg(step_icon),
                            ICON_XL,
                            crate::view::theme::accent_ink(),
                        )),
                )
                .child(
                    El::text(
                        fit_text(&step_title, FS_BODY, preview_w - 92.0, true),
                        FS_BODY,
                        fg_text(),
                    )
                    .semibold()
                    .size(Size::Fixed(preview_w - 92.0), Size::Fixed(20.0)),
                ),
        );
    let bar_rows = 4usize;
    let mut preview = preview_card;
    for index in 0..bar_rows {
        let fraction = [0.92_f32, 0.74, 0.84, 0.56][index];
        preview = preview.child(
            row()
                .size(
                    Size::Fixed(((preview_w - 32.0) * fraction).round()),
                    Size::Fixed(8.0),
                )
                .radius(RADIUS_XS)
                .fill(fg_u8(if index == 0 { 34 } else { 22 })),
        );
    }
    let right_col = row()
        .size(Size::Fixed(right_w), Size::Fixed(panel_h - 2.0))
        .fill(if t().dark {
            fg_u8(ALPHA_FAINT)
        } else {
            fg_u8(ALPHA_ROW_HOVER)
        })
        .center()
        .padding(edges(24.0, 24.0, 24.0, 24.0))
        .child(preview);
    let panel = dialog_surface("tour.dialog")
        .role("dialog")
        .label(title)
        .padding(Edges::all(0.0))
        .gap(0.0)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .child(
            row()
                .size(Size::Fixed(panel_w - 2.0), Size::Fixed(panel_h - 2.0))
                .gap(0.0)
                .child(left_col)
                .child(right_col),
        );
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
