//! The detail pane of the chosen template.

use super::*;
use crate::view::theme::{
    CONTROL_INNER, CONTROL_LARGE, FS_BODY, FS_CAPTION, FS_EMPHASIS, FS_SMALL, FS_TITLE, ICON_LG,
    ICON_MD, LINE_H_BODY, LINE_H_SMALL, LINE_H_TITLE, RADIUS_MD, RADIUS_XS, ROW_DETAIL_H, SPACE_LG,
    SPACE_MD, SPACE_SM, SPACE_XS, edges, fg_text, muted, select_fill,
};
use crate::view::widgets::paragraph;

pub(super) fn section_title(text: &str, w: f32) -> El {
    row()
        .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL))
        .align(Align::Center)
        .child(fixed_label(&tr(text), FS_SMALL, muted(), LINE_H_SMALL))
}

pub(super) fn detail_pane(state: &State, chosen: Option<&'static Template>, w: f32, h: f32) -> El {
    let inner_w = w - 2.0 * PAD;
    let Some(template) = chosen else {
        return col().size(Size::Fixed(w), Size::Fixed(h));
    };
    let title = name(template);
    let by = format!("{} · {}", category_label(template.category), tr("by Lumen"));
    let mut pane = col()
        .size(Size::Fixed(w), Size::Fixed(h))
        .padding(edges(PAD, PAD, PAD, 0.0))
        .gap(SPACE_LG)
        .clip();
    pane = pane.child(
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(56.0))
            .align(Align::Center)
            .gap(SPACE_LG)
            .child(avatar(template.id, &title, 56.0))
            .child(
                col()
                    .size(Size::Fixed(inner_w - 68.0), Size::Fixed(ROW_DETAIL_H))
                    .justify(Justify::Center)
                    .gap(SPACE_XS)
                    .child(fixed_label_semibold(
                        &fit_text(&title, FS_TITLE, inner_w - 68.0, true),
                        FS_TITLE,
                        fg_text(),
                        LINE_H_TITLE,
                    ))
                    .child(
                        row()
                            .size(Size::Fixed(inner_w - 68.0), Size::Fixed(LINE_H_SMALL))
                            .align(Align::Center)
                            .gap(SPACE_XS)
                            .child(fixed_label(
                                &fit_text(&by, FS_SMALL, (inner_w - 68.0 - 18.0).max(40.0), false),
                                FS_SMALL,
                                muted(),
                                LINE_H_SMALL,
                            ))
                            .child(El::icon(
                                icons::svg(AppIcon::CircleCheck),
                                ICON_MD,
                                t().accent,
                            ))
                            .then_if(template.needs_setup(), |row_el| {
                                let label = tr("Needs setup");
                                let label_w = text_width_px(&label, FS_SMALL, false) + 1.0;
                                row_el.child(
                                    row()
                                        .size(
                                            Size::Fixed(label_w + 12.0),
                                            Size::Fixed(LINE_H_SMALL),
                                        )
                                        .fill(select_fill())
                                        .radius(RADIUS_XS)
                                        .center()
                                        .child(
                                            El::text(label, FS_CAPTION, muted()).size(
                                                Size::Fixed(label_w),
                                                Size::Fixed(LINE_H_SMALL),
                                            ),
                                        ),
                                )
                            }),
                    ),
            ),
    );
    pane = pane.child(wrapped(&summary(template), inner_w, FS_EMPHASIS, fg_text()));
    let hovered = is_hovered(state, "bots.templates.use_selected");
    let use_label = tr("Use template…");
    let label_w = text_width_px(&use_label, FS_BODY, true) + 1.0;
    pane = pane.child(
        crate::view::widgets::press::Pressable::new(
            "bots.templates.use_selected",
            use_label.clone(),
        )
        .rest(if hovered {
            crate::theme_tokens::mix(t().text, t().surface, 90.0)
        } else {
            t().text
        })
        .build(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_LARGE))
                .radius(RADIUS_MD)
                .center()
                .child(
                    El::text(use_label, FS_BODY, t().surface)
                        .medium()
                        .size(Size::Fixed(label_w), Size::Fixed(LINE_H_BODY)),
                ),
            |s: &mut State| s.bots_use_selected_template(),
        ),
    );
    // A preview of the bot in its chat.
    let card_w = inner_w - 2.0 * SPACE_LG;
    let mut card_h = 2.0 * SPACE_LG + CONTROL_INNER;
    let preview = preview_lines(template);
    for line in &preview {
        card_h += 8.0 + wrapped_h(line, card_w, FS_BODY);
    }
    let mut chat = col()
        .size(Size::Fixed(inner_w), Size::Fixed(card_h))
        .fill(crate::theme_tokens::mix_alpha(t().text, 4.0, 255))
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_LG, SPACE_LG))
        .gap(SPACE_MD)
        .child(
            row()
                .size(
                    Size::Fixed(inner_w - 2.0 * SPACE_LG),
                    Size::Fixed(CONTROL_INNER),
                )
                .align(Align::Center)
                .gap(SPACE_SM)
                .child(avatar(template.id, &title, 16.0))
                .child(fixed_label_medium(
                    &fit_text(&title, FS_SMALL, 160.0, true),
                    FS_SMALL,
                    fg_text(),
                    LINE_H_SMALL,
                ))
                .child(fixed_label(
                    &tr("in its chat"),
                    FS_SMALL,
                    muted(),
                    LINE_H_SMALL,
                )),
        );
    for line in &preview {
        chat = chat.child(wrapped(line, inner_w - 2.0 * SPACE_LG, FS_BODY, fg_text()));
    }
    pane = pane.child(chat);
    pane = pane.child(section_title("What it does first", inner_w));
    pane = pane.child(wrapped(&first(template), inner_w, FS_BODY, fg_text()));
    pane = pane.child(section_title("Comes with", inner_w));
    for skill in template.skill_assets() {
        pane = pane.child(comes_with(
            AppIcon::Brain,
            skill.name,
            skill.summary_in(lang() == crate::state::Language::Ko),
            "",
            inner_w,
            true,
        ));
    }
    for schedule in template.schedules {
        pane = pane.child(comes_with(
            AppIcon::History,
            schedule.label,
            schedule.cron,
            &tr("Starts off"),
            inner_w,
            false,
        ));
    }
    for event in template.events {
        pane = pane.child(comes_with(
            AppIcon::Sparkles,
            &tr(event.when),
            &tr(event.then),
            &tr("First chat"),
            inner_w,
            false,
        ));
    }
    for service in template.services {
        pane = pane.child(comes_with(
            AppIcon::Plug,
            service.name,
            "",
            &tr("Not connected"),
            inner_w,
            false,
        ));
    }
    pane
}

/// Height of `text` wrapped to `w` by [`wrapped`].
pub(super) fn wrapped_h(text: &str, w: f32, font: f32) -> f32 {
    lumen_framework::scale::line_height(font) * wrap_to_width(text, font, w, false).len() as f32
}

/// Text wrapped to `w`, one fixed-height line per row.
pub(super) fn wrapped(text: &str, w: f32, font: f32, color: Color) -> El {
    paragraph(
        text,
        font,
        color,
        w,
        lumen_framework::scale::line_height(font),
    )
    .0
}

pub(super) fn comes_with(
    icon: AppIcon,
    title: &str,
    detail: &str,
    tag: &str,
    w: f32,
    mono: bool,
) -> El {
    let text_w = w
        - 28.0
        - if tag.is_empty() {
            0.0
        } else {
            text_width_px(tag, FS_SMALL, false) + 12.0
        };
    let detail_h = if detail.is_empty() {
        0.0
    } else {
        SPACE_XS + wrapped_h(detail, text_w, FS_SMALL)
    };
    let mut text = col()
        .size(Size::Fixed(text_w), Size::Fixed(20.0 + detail_h))
        .gap(SPACE_XS);
    let shown = fit_text(title, FS_BODY, text_w, false);
    text = text.child(if mono {
        El::mono(shown, FS_BODY, fg_text()).size(Size::Fixed(text_w), Size::Fixed(LINE_H_BODY))
    } else {
        fixed_label(&shown, FS_BODY, fg_text(), LINE_H_BODY)
    });
    if !detail.is_empty() {
        text = text.child(wrapped(detail, text_w, FS_SMALL, muted()));
    }
    let mut item = row()
        .size(Size::Fixed(w), Size::Fixed(20.0 + detail_h + 8.0))
        .gap(SPACE_LG)
        .padding(edges(0.0, SPACE_XS, 0.0, SPACE_XS))
        .child(
            col()
                .size(Size::Fixed(16.0), Size::Fixed(CONTROL_INNER))
                .child(El::icon(icons::svg(icon), ICON_LG, muted())),
        )
        .child(text);
    if !tag.is_empty() {
        item = item.child(fixed_label(tag, FS_SMALL, muted(), LINE_H_SMALL));
    }
    item
}
