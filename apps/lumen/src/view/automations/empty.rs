//! The automations page without an automation: what it is for and the templates to start from.

use crate::icons::{self, AppIcon};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_SMALL, ICON_XL, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, SPACE_LG,
    SPACE_MD, SPACE_XS, divider, fg_text, muted,
};
use crate::view::widgets::{fixed_label, line_label_medium, line_label_semibold};

pub(super) fn empty_line(
    text: &str,
    size: f32,
    bold: bool,
    color: Color,
    h: f32,
    budget: f32,
) -> El {
    let shown = fit_text(text, size, (budget - 2.0).max(16.0), bold);
    let w = text_width_px(&shown, size, bold) + 1.0;
    El::text(shown, size, color)
        .then_if(bold, El::semibold)
        .size(Size::Fixed(w), Size::Fixed(h))
}

pub(super) fn empty_automations(state: &State, width: f32) -> El {
    let budget = (width - 32.0).max(40.0);
    let card_w = ((width - 24.0) / 2.0).floor().max(180.0);
    let templates = [
        (
            "settings_a.automations.tpl.audit_cat",
            "settings_a.automations.tpl.audit",
        ),
        (
            "settings_a.automations.tpl.release_cat",
            "settings_a.automations.tpl.release",
        ),
        (
            "settings_a.automations.tpl.review_cat",
            "settings_a.automations.tpl.review",
        ),
        (
            "settings_a.automations.tpl.queue_cat",
            "settings_a.automations.tpl.queue",
        ),
    ];
    // Each card says what its automation does, on as many lines as the language needs.
    let text_w = card_w - 24.0;
    let described =
        |title: &str| wrap_to_width(&tr(&format!("{title}_desc")), FS_CAPTION, text_w, false);
    let lines = templates
        .iter()
        .map(|(_, title)| described(title).len())
        .max()
        .unwrap_or(1)
        .max(1);
    // The category, the title and the description lines.
    let words_h = SPACE_XS + (2 + lines) as f32 * LINE_H_SMALL;
    let card_h = words_h + 2.0 * SPACE_MD;
    let card = |index: usize, cat: &str, title: &str| {
        let key = format!("automations.template.{index}");
        crate::view::widgets::press::Pressable::new(key, tr(title))
            .rest(t().surface_raised)
            .build(
                row()
                    .size(Size::Fixed(card_w), Size::Fixed(card_h))
                    .padding(Edges::xy(SPACE_LG, SPACE_MD))
                    .radius(RADIUS_MD)
                    .border(divider(), 1.0)
                    .child(
                        described(title).iter().fold(
                            col()
                                .size(Size::Fixed(text_w), Size::Fixed(words_h))
                                .gap(0.0)
                                .child(line_label_semibold(&tr(cat), FS_CAPTION, muted()))
                                .child(row().size(Size::Fixed(text_w), Size::Fixed(SPACE_XS)))
                                .child(line_label_medium(
                                    &fit_text(&tr(title), FS_SMALL, text_w, true),
                                    FS_SMALL,
                                    fg_text(),
                                )),
                            |words, line| {
                                words.child(fixed_label(line, FS_CAPTION, muted(), LINE_H_SMALL))
                            },
                        ),
                    ),
                |s: &mut State| s.automation_editor_open_create(),
            )
            .hover_wash(state)
    };
    let mut rows = col()
        .size(
            Size::Fixed((card_w * 2.0 + 8.0).min(width)),
            Size::Fixed(2.0 * card_h + 8.0),
        )
        .gap(SPACE_MD);
    rows = rows
        .child(
            row()
                .size(
                    Size::Fixed((card_w * 2.0 + 8.0).min(width)),
                    Size::Fixed(card_h),
                )
                .gap(SPACE_MD)
                .child(card(0, templates[0].0, templates[0].1))
                .child(card(1, templates[1].0, templates[1].1)),
        )
        .child(
            row()
                .size(
                    Size::Fixed((card_w * 2.0 + 8.0).min(width)),
                    Size::Fixed(card_h),
                )
                .gap(SPACE_MD)
                .child(card(2, templates[2].0, templates[2].1))
                .child(card(3, templates[3].0, templates[3].1)),
        );
    col()
        .key("automations.empty")
        .size(Size::Fixed(width), Size::Fixed(192.0 + 2.0 * card_h))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(El::icon(icons::svg(AppIcon::CircleDot), ICON_XL, muted()))
        .child(empty_line(
            &tr("automations.empty_title"),
            FS_BODY,
            true,
            fg_text(),
            20.0,
            budget,
        ))
        .child(empty_line(
            &tr("automations.empty_detail"),
            FS_SMALL,
            false,
            muted(),
            LINE_H_BODY,
            budget,
        ))
        .child(row().size(Size::Fixed(width), Size::Fixed(8.0)))
        .child(line_label_semibold(
            &tr("settings_a.automations.template_title"),
            FS_SMALL,
            muted(),
        ))
        .child(rows)
}
