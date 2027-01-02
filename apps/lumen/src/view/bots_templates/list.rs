//! The template list: header, category chips and rows.

use super::*;
use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_INNER, FS_BODY, FS_CAPTION, FS_SMALL, FS_TITLE, ICON_SM, LINE_H_BODY,
    LINE_H_SMALL, LINE_H_TITLE, RADIUS_MD, RADIUS_XS, ROW_DETAIL_H, control_border, edges, fg_text,
    muted, reading_height, reading_line, select_fill,
};
use crate::view::widgets::chip::Chip;
use crate::view::widgets::{line_label, line_label_medium};

pub(super) fn header(state: &State, panel_w: f32) -> El {
    let title = tr("Bot templates");
    let close = crate::view::widgets::controls::dialog_close(
        state,
        "bots.templates.close",
        &tr("Close"),
        |s: &mut State| s.bots_close_templates(),
    );
    row()
        .size(Size::Fixed(panel_w), Size::Fixed(HEADER_H))
        .padding(crate::view::widgets::frame::header_pad())
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(
            El::text(title, FS_TITLE, fg_text())
                .semibold()
                .key("frame.title")
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_TITLE)),
        )
        .child(header_button(
            state,
            "bots.templates.link",
            "From a link",
            AppIcon::Link,
            |s| {
                s.bots_link_hint();
            },
        ))
        .child(header_button(
            state,
            "bots.templates.blank",
            "Blank bot",
            AppIcon::Plus,
            |s| {
                s.bots_create("");
            },
        ))
        .child(close)
}

/// Width of a category chip with `label`.
pub(super) fn category_width(label: &str) -> f32 {
    // Border 1, 6px sides, the 12px icon and its 4px gap around the label.
    let text = crate::view::text::text_width_px_weight(
        label,
        FS_SMALL,
        lumen_framework::FontWeight::Medium,
    );
    text.ceil() + 30.0
}

/// The glyph of a category, on its chip and on its list heading.
pub(super) fn category_icon(category: Option<Category>) -> AppIcon {
    match category {
        None => AppIcon::LayoutGrid,
        Some(Category::Coding) => AppIcon::CodeXml,
        Some(Category::Releases) => AppIcon::Rocket,
        Some(Category::Support) => AppIcon::MessagesSquare,
        Some(Category::Planning) => AppIcon::FileText,
        Some(Category::Ops) => AppIcon::Wrench,
        Some(Category::Personal) => AppIcon::UserRound,
    }
}

pub(super) fn category_chip(
    state: &State,
    key: String,
    label: &str,
    icon: AppIcon,
    active: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    Chip::new(label)
        .icon(icons::svg(icon))
        .width(category_width(label))
        .radius(RADIUS_MD)
        .filter(state, &key, active, press)
}

pub(super) fn list_pane(
    state: &State,
    ui: &TemplatesUi,
    matches: &[&'static Template],
    w: f32,
    h: f32,
) -> El {
    let inner_w = w - 2.0 * PAD;
    let mut chip_list: Vec<(f32, El)> = Vec::new();
    let all_label = tr("All");
    chip_list.push((
        category_width(&all_label),
        category_chip(
            state,
            "bots.templates.cat.all".to_owned(),
            &all_label,
            category_icon(None),
            ui.category.is_none(),
            |s| s.bots_set_template_category(None),
        ),
    ));
    for category in Category::ALL {
        let slug = category.slug();
        let label = category_label(category);
        chip_list.push((
            category_width(&label),
            category_chip(
                state,
                format!("bots.templates.cat.{slug}"),
                &label,
                category_icon(Some(category)),
                ui.category == Some(category),
                move |s| s.bots_set_template_category(Some(category)),
            ),
        ));
    }
    let (chips, chips_h) = wrapped_filters(chip_list, inner_w);
    // Rows grouped under category headings, in catalog order.
    let mut rows: Vec<El> = Vec::new();
    let mut content_h = 0.0;
    for category in Category::ALL {
        let group: Vec<&&Template> = matches.iter().filter(|t| t.category == category).collect();
        if group.is_empty() {
            continue;
        }
        rows.push(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(HEAD_H))
                .align(Align::Center)
                .gap(SPACE_MD)
                .child(El::icon(
                    icons::svg(category_icon(Some(category))),
                    ICON_SM,
                    muted(),
                ))
                .child(line_label_medium(
                    &category_label(category),
                    FS_SMALL,
                    muted(),
                )),
        );
        content_h += HEAD_H;
        for template in group {
            content_h += row_height(template, inner_w);
            rows.push(template_row(
                state,
                template,
                ui.selected == Some(template.id),
                inner_w,
            ));
        }
    }
    if rows.is_empty() {
        rows.push(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(ROW_DETAIL_H))
                .align(Align::Center)
                .child(line_label(&tr("No templates match."), FS_BODY, muted())),
        );
        content_h = 40.0;
    }
    let viewport_h = h - LIST_TOP - (chips_h - CHIP_H);
    let max_scroll = (content_h - viewport_h).max(0.0);
    let offset = ui.scroll.clamp(0.0, max_scroll);
    let list = col()
        .size(Size::Fixed(inner_w), Size::Fixed(content_h))
        .children(rows)
        .absolute(0.0, -offset);
    let mut viewport = col()
        .size(Size::Fixed(inner_w), Size::Fixed(viewport_h))
        .clip()
        .child(list);
    if max_scroll > 0.0 {
        let thumb_h = thumb_len(viewport_h, viewport_h, content_h);
        let thumb_y = (viewport_h - thumb_h) * (offset / max_scroll);
        viewport = viewport.child(scroll_thumb(
            ScrollThumb::Sleek,
            inner_w - 4.0,
            0.0,
            viewport_h,
            thumb_h,
            thumb_y,
        ));
    }
    col()
        .size(Size::Fixed(w), Size::Fixed(h))
        .padding(edges(PAD, LIST_PAD_TOP, PAD, 0.0))
        .gap(0.0)
        .child(
            text_field(
                state,
                "",
                SettingsField::BotTemplateSearch,
                "Search templates",
                inner_w,
            )
            .height(Size::Fixed(SEARCH_H)),
        )
        .child(row().size(Size::Fixed(inner_w), Size::Fixed(8.0)))
        .child(chips)
        .child(row().size(Size::Fixed(inner_w), Size::Fixed(CHIPS_GAP)))
        .child(viewport)
}

/// The category chips on as many lines as they need, so every category stays in reach.
fn wrapped_filters(chips: Vec<(f32, El)>, width: f32) -> (El, f32) {
    let line = || {
        row()
            .size(Size::Fixed(width), Size::Fixed(CHIP_H))
            .gap(SPACE_XS)
    };
    let mut lines = vec![line()];
    let mut used = 0.0;
    for (chip_w, chip) in chips {
        if used > 0.0 && used + chip_w > width {
            lines.push(line());
            used = 0.0;
        }
        used += chip_w + SPACE_XS;
        if let Some(last) = lines.pop() {
            lines.push(last.child(chip));
        }
    }
    let count = lines.len() as f32;
    let height = count * CHIP_H + (count - 1.0) * SPACE_XS;
    let block = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(SPACE_XS)
        .children(lines);
    (block, height)
}

/// The width left for a row's name and summary beside the avatar and the hover button.
pub(super) fn row_text_width(w: f32) -> f32 {
    let use_w = (text_width_px(&tr("Use"), FS_SMALL, true) + 2.0).ceil();
    w - 16.0 - 32.0 - 12.0 - 16.0 - (use_w + 20.0).max(44.0)
}

/// The summary wrapped to at most two lines, the second cut short if it still does not fit.
pub(super) fn row_summary(template: &'static Template, text_w: f32) -> Vec<String> {
    let lines = wrap_to_width(&summary(template), FS_SMALL, text_w, false);
    let mut shown: Vec<String> = lines.iter().take(2).cloned().collect();
    if let Some(last) = shown.get_mut(1)
        && lines.len() > 2
    {
        *last = fit_text(&lines[1..].join(" "), FS_SMALL, text_w, false);
    }
    shown
}

pub(super) fn row_height(template: &'static Template, w: f32) -> f32 {
    let lines = row_summary(template, row_text_width(w)).len();
    ROW_H - LINE_H_SMALL + reading_height(FS_SMALL, lines)
}

pub(super) fn template_row(
    state: &State,
    template: &'static Template,
    selected: bool,
    w: f32,
) -> El {
    let key = format!("bots.templates.row.{}", template.id);
    let hovered = is_hovered(state, &key);
    let title = name(template);
    let id = template.id;
    let use_label = tr("Use");
    let use_w = (text_width_px(&use_label, FS_SMALL, true) + 2.0).ceil();
    let button_w = (use_w + 20.0).max(44.0);
    let text_w = row_text_width(w);
    let mut title_row = row()
        .size(Size::Fixed(text_w), Size::Fixed(CONTROL_INNER))
        .align(Align::Center)
        .gap(SPACE_MD);
    title_row = title_row.child(line_label_medium(
        &fit_text(&title, FS_BODY, text_w - 90.0, true),
        FS_BODY,
        fg_text(),
    ));
    if template.needs_setup() {
        let label = tr("Needs setup");
        let label_w = text_width_px(&label, FS_SMALL, false) + 1.0;
        title_row = title_row.child(
            row()
                .size(Size::Fixed(label_w + 12.0), Size::Fixed(LINE_H_SMALL))
                .fill(select_fill())
                .radius(RADIUS_XS)
                .center()
                .child(
                    El::text(label, FS_CAPTION, muted())
                        .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    }
    let mut item = crate::view::widgets::press::Pressable::new(key, title.clone())
        .rest(if selected || hovered {
            select_fill()
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(w), Size::Fixed(row_height(template, w)))
                .radius(RADIUS_MD)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .align(Align::Center)
                .gap(SPACE_MD)
                .child(avatar(template.id, &title, 32.0))
                .child({
                    let lines = row_summary(template, text_w);
                    let words_h = LINE_H_BODY + reading_height(FS_SMALL, lines.len());
                    let line_h = reading_line(FS_SMALL, lines.len());
                    let mut text = col()
                        .size(Size::Fixed(text_w), Size::Fixed(words_h))
                        .justify(Justify::Center)
                        .gap(0.0)
                        .child(title_row);
                    for line in &lines {
                        text = text.child(fixed_label(line, FS_SMALL, muted(), line_h));
                    }
                    text
                }),
            move |s: &mut State| s.bots_select_template(id),
        );
    if selected || hovered {
        let use_key = format!("bots.templates.use.{}", template.id);
        item = item.child(
            crate::view::widgets::press::Pressable::new(use_key, use_label.clone())
                .build(
                    row()
                        .size(Size::Fixed(button_w), Size::Fixed(CONTROL_COMPACT))
                        .border(control_border(), 1.0)
                        .radius(RADIUS_MD)
                        .center()
                        .child(
                            El::text(use_label, FS_SMALL, fg_text())
                                .medium()
                                .size(Size::Fixed(use_w), Size::Fixed(LINE_H_SMALL)),
                        ),
                    move |s: &mut State| {
                        s.bots_select_template(id);
                        s.bots_use_selected_template();
                    },
                )
                .hover_wash(state),
        );
    }
    item
}
