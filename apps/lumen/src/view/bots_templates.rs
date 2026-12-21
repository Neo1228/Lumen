//! The bot templates dialog: search, category chips, the template list and a detail pane with
//! what the template does first and what it comes with.

use crate::icons::{self, AppIcon};
use crate::state::bots::{Category, Template};
use crate::state::{SettingsField, TemplatesUi};
use crate::view::bot_avatar::avatar;
use crate::view::prelude::*;
use crate::view::settings::fields::text_field;
use crate::view::settings::i18n::{lang, tr};
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, RADIUS_MD, SCRIM_ALPHA, control_border, divider, edges, fg_text,
    muted, select_fill,
};
use crate::view::widgets::{
    ScrollThumb, dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, hairline,
    is_hovered, modal_overlay, scrim, scroll_thumb, thumb_len,
};

const PANEL_W: f32 = 1080.0;
const PANEL_MAX_H: f32 = 780.0;
const HEADER_H: f32 = 61.0;
const DETAIL_W: f32 = 400.0;
const PAD: f32 = 24.0;
/// Space above the search field (`pt-3.5`) and below it before the chips.
const LIST_PAD_TOP: f32 = 15.0;
const ROW_H: f32 = 52.0;
const HEAD_H: f32 = 24.0;
const CHIP_H: f32 = 24.0;
const SEARCH_H: f32 = 37.0;
/// Space above the list: padding, search, gap, chips, gap.
/// Space between the chip row and the first list heading.
const CHIPS_GAP: f32 = 15.5;
const LIST_TOP: f32 = LIST_PAD_TOP + SEARCH_H + 8.0 + CHIP_H + CHIPS_GAP;

fn name(template: &Template) -> &'static str {
    if lang() == crate::state::Language::Ko {
        template.name_ko
    } else {
        template.name
    }
}

fn summary(template: &Template) -> &'static str {
    if lang() == crate::state::Language::Ko {
        template.summary_ko
    } else {
        template.summary
    }
}

fn first(template: &Template) -> &'static str {
    if lang() == crate::state::Language::Ko {
        template.first_ko
    } else {
        template.first
    }
}

fn preview_lines(template: &Template) -> &[&'static str; 2] {
    if lang() == crate::state::Language::Ko {
        &template.preview_ko
    } else {
        &template.preview
    }
}

fn category_label(category: Category) -> &'static str {
    if lang() == crate::state::Language::Ko {
        category.label_ko()
    } else {
        category.label()
    }
}

pub(in crate::view) fn bots_templates_overlay(
    state: &State,
    width: f32,
    height: f32,
) -> Option<El> {
    if !state.bots_templates().open {
        return None;
    }
    let panel_w = PANEL_W.min((width - 48.0).max(480.0));
    let panel_h = (height - 48.0).clamp(360.0, PANEL_MAX_H);
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(12.0);
    let body_h = panel_h - HEADER_H - 1.0;
    let detail_w = if panel_w < 760.0 { 0.0 } else { DETAIL_W };
    let list_w = panel_w - detail_w - if detail_w > 0.0 { 1.0 } else { 0.0 };
    let ui = state.bots_templates();
    let matches = state.bots_template_matches();
    let mut body = row().size(Size::Fixed(panel_w), Size::Fixed(body_h));
    body = body.child(list_pane(state, ui, &matches, list_w, body_h));
    if detail_w > 0.0 {
        body = body.child(
            col()
                .size(Size::Fixed(1.0), Size::Fixed(body_h))
                .fill(divider()),
        );
        let chosen = ui
            .selected
            .and_then(lumen_bots_find)
            .or_else(|| matches.first().copied());
        body = body.child(detail_pane(state, chosen, detail_w, body_h));
    }
    let panel = dialog_surface("bots.templates.dialog")
        .role("dialog")
        .label(tr("Bot templates"))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top)
        .child(header(state, panel_w))
        .child(hairline(divider(), 1.0))
        .child(body);
    let scrim_el = scrim(
        "bots.templates.scrim",
        &tr("Close"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.bots_close_templates(),
    );
    Some(modal_overlay(width, height, scrim_el, panel))
}

fn lumen_bots_find(id: &'static str) -> Option<&'static Template> {
    crate::state::bots::TEMPLATES
        .iter()
        .find(|template| template.id == id)
}

fn header_button(
    state: &State,
    key: &str,
    label: &str,
    icon: AppIcon,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    let shown = tr(label);
    let text_w = text_width_px(&shown, FS_BODY, true) + 1.0;
    row()
        .button(key, shown.clone())
        .size(Size::Fixed(text_w + 14.0 + 8.0 + 24.0), Size::Fixed(36.0))
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .border(
            control_border(),
            if label == "Blank bot" { 1.0 } else { 0.0 },
        )
        .radius(RADIUS_MD)
        .padding(Edges::xy(12.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .on_press(press)
        .child(El::icon(icons::svg(icon), 15.0, fg_text()))
        .child(
            El::text(shown, FS_BODY, fg_text())
                .medium()
                .size(Size::Fixed(text_w), Size::Fixed(20.0)),
        )
}

fn header(state: &State, panel_w: f32) -> El {
    let title = tr("Bot templates");
    let close = row()
        .button("bots.templates.close", tr("Close"))
        .size(Size::Fixed(32.0), Size::Fixed(32.0))
        .radius(RADIUS_MD)
        .center()
        .on_press(|s: &mut State| s.bots_close_templates())
        .child(El::icon(icons::svg(AppIcon::Close), 16.0, muted()));
    row()
        .size(Size::Fixed(panel_w), Size::Fixed(HEADER_H))
        .padding(edges(PAD, 0.0, 16.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(
            El::text(title, 18.0, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(26.0)),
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
fn chip_width(label: &str) -> f32 {
    // Border 1, `px-2`, a 12px icon and a 4px gap around the label.
    2.0 + 12.0 + 12.0 + 4.0 + text_width_px(label, FS_SMALL, false) + 1.0
}

/// The glyph of a category, on its chip and on its list heading.
fn category_icon(category: Option<Category>) -> AppIcon {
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

fn chip(
    state: &State,
    key: String,
    label: &str,
    icon: AppIcon,
    active: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, &key);
    let text_w = text_width_px(label, FS_SMALL, false) + 1.0;
    row()
        .button(key, label.to_owned())
        .size(Size::Fixed(chip_width(label)), Size::Fixed(CHIP_H))
        .fill(if active {
            select_fill()
        } else if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .border(control_border(), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(6.0, 0.0))
        .align(Align::Center)
        .gap(4.0)
        .on_press(press)
        .child(El::icon(
            icons::svg(icon),
            12.0,
            if active { fg_text() } else { muted() },
        ))
        .child(
            El::text(
                label.to_owned(),
                FS_SMALL,
                if active { fg_text() } else { muted() },
            )
            .size(Size::Fixed(text_w), Size::Fixed(18.0)),
        )
}

fn list_pane(state: &State, ui: &TemplatesUi, matches: &[&'static Template], w: f32, h: f32) -> El {
    let inner_w = w - 2.0 * PAD;
    let mut chip_list: Vec<(f32, El)> = Vec::new();
    let all_label = tr("All");
    chip_list.push((
        chip_width(&all_label),
        chip(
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
            chip_width(label),
            chip(
                state,
                format!("bots.templates.cat.{slug}"),
                label,
                category_icon(Some(category)),
                ui.category == Some(category),
                move |s| s.bots_set_template_category(Some(category)),
            ),
        ));
    }
    // Chips that do not fit whole are left out instead of being cut off.
    let mut chips = row()
        .size(Size::Fixed(inner_w), Size::Fixed(CHIP_H))
        .gap(3.0)
        .clip();
    let mut used = 0.0;
    for (width, el) in chip_list {
        if used + width > inner_w {
            break;
        }
        used += width + 3.0;
        chips = chips.child(el);
    }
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
                .gap(7.0)
                .child(El::icon(
                    icons::svg(category_icon(Some(category))),
                    12.0,
                    muted(),
                ))
                .child(fixed_label_medium(
                    category_label(category),
                    FS_SMALL,
                    muted(),
                    16.0,
                )),
        );
        content_h += HEAD_H;
        for template in group {
            rows.push(template_row(
                state,
                template,
                ui.selected == Some(template.id),
                inner_w,
            ));
            content_h += ROW_H;
        }
    }
    if rows.is_empty() {
        rows.push(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(40.0))
                .align(Align::Center)
                .child(fixed_label(
                    &tr("No templates match."),
                    FS_BODY,
                    muted(),
                    20.0,
                )),
        );
        content_h = 40.0;
    }
    let viewport_h = h - LIST_TOP;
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

fn template_row(state: &State, template: &'static Template, selected: bool, w: f32) -> El {
    let key = format!("bots.templates.row.{}", template.id);
    let hovered = is_hovered(state, &key);
    let title = name(template);
    let id = template.id;
    let text_w = w - 16.0 - 32.0 - 12.0 - 60.0;
    let mut title_row = row()
        .size(Size::Fixed(text_w), Size::Fixed(20.0))
        .align(Align::Center)
        .gap(8.0);
    title_row = title_row.child(fixed_label_medium(
        &fit_text(title, 13.0, text_w - 90.0, true),
        13.0,
        fg_text(),
        18.0,
    ));
    if template.needs_setup() {
        let label = tr("Needs setup");
        let label_w = text_width_px(&label, FS_SMALL, false) + 1.0;
        title_row = title_row.child(
            row()
                .size(Size::Fixed(label_w + 12.0), Size::Fixed(18.0))
                .fill(select_fill())
                .radius(4.0)
                .center()
                .child(
                    El::text(label, 11.0, muted()).size(Size::Fixed(label_w), Size::Fixed(16.0)),
                ),
        );
    }
    let mut item = row()
        .button(key, title.to_owned())
        .size(Size::Fixed(w), Size::Fixed(ROW_H))
        .fill(if selected || hovered {
            select_fill()
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD)
        .padding(Edges::xy(8.0, 0.0))
        .align(Align::Center)
        .gap(10.0)
        .on_press(move |s: &mut State| s.bots_select_template(id))
        .child(avatar(template.id, title, 32.0))
        .child(
            col()
                .size(Size::Fixed(text_w), Size::Fixed(36.0))
                .justify(Justify::Center)
                .gap(1.0)
                .child(title_row)
                .child(fixed_label(
                    &fit_text(summary(template), FS_SMALL, text_w, false),
                    FS_SMALL,
                    muted(),
                    17.0,
                )),
        );
    if selected || hovered {
        let use_key = format!("bots.templates.use.{}", template.id);
        let use_label = tr("Use");
        item = item.child(
            row()
                .button(use_key, use_label.clone())
                .size(Size::Fixed(44.0), Size::Fixed(24.0))
                .border(control_border(), 1.0)
                .radius(RADIUS_MD)
                .center()
                .on_press(move |s: &mut State| {
                    s.bots_select_template(id);
                    s.bots_use_selected_template();
                })
                .child(
                    El::text(use_label, FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Fixed(24.0), Size::Fixed(16.0)),
                ),
        );
    }
    item
}

fn section_title(text: &str, w: f32) -> El {
    row()
        .size(Size::Fixed(w), Size::Fixed(18.0))
        .align(Align::Center)
        .child(fixed_label(&tr(text), FS_SMALL, muted(), 16.0))
}

fn detail_pane(state: &State, chosen: Option<&'static Template>, w: f32, h: f32) -> El {
    let inner_w = w - 2.0 * PAD;
    let Some(template) = chosen else {
        return col().size(Size::Fixed(w), Size::Fixed(h));
    };
    let title = name(template);
    let by = format!("{} · {}", category_label(template.category), tr("by Lumen"));
    let mut pane = col()
        .size(Size::Fixed(w), Size::Fixed(h))
        .padding(edges(PAD, PAD, PAD, 0.0))
        .gap(14.0)
        .clip();
    pane = pane.child(
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(56.0))
            .align(Align::Center)
            .gap(12.0)
            .child(avatar(template.id, title, 56.0))
            .child(
                col()
                    .size(Size::Fixed(inner_w - 68.0), Size::Fixed(42.0))
                    .justify(Justify::Center)
                    .gap(2.0)
                    .child(fixed_label_semibold(
                        &fit_text(title, 18.0, inner_w - 68.0, true),
                        18.0,
                        fg_text(),
                        24.0,
                    ))
                    .child(
                        row()
                            .size(Size::Fixed(inner_w - 68.0), Size::Fixed(18.0))
                            .align(Align::Center)
                            .gap(4.0)
                            .child(fixed_label(
                                &fit_text(&by, FS_LABEL, (inner_w - 68.0 - 18.0).max(40.0), false),
                                FS_LABEL,
                                muted(),
                                18.0,
                            ))
                            .child(El::icon(
                                icons::svg(AppIcon::CircleCheck),
                                14.0,
                                t().primary,
                            ))
                            .then_if(template.needs_setup(), |row_el| {
                                let label = tr("Needs setup");
                                let label_w = text_width_px(&label, FS_SMALL, false) + 1.0;
                                row_el.child(
                                    row()
                                        .size(Size::Fixed(label_w + 12.0), Size::Fixed(18.0))
                                        .fill(select_fill())
                                        .radius(4.0)
                                        .center()
                                        .child(
                                            El::text(label, 11.0, muted())
                                                .size(Size::Fixed(label_w), Size::Fixed(16.0)),
                                        ),
                                )
                            }),
                    ),
            ),
    );
    pane = pane.child(wrapped(summary(template), inner_w, 15.0, fg_text()));
    let hovered = is_hovered(state, "bots.templates.use_selected");
    let use_label = tr("Use template…");
    let label_w = text_width_px(&use_label, FS_BODY, true) + 1.0;
    pane = pane.child(
        row()
            .button("bots.templates.use_selected", use_label.clone())
            .size(Size::Fixed(inner_w), Size::Fixed(38.0))
            .fill(if hovered {
                crate::theme_tokens::mix(t().foreground, t().background, 90.0)
            } else {
                t().foreground
            })
            .radius(RADIUS_MD)
            .center()
            .on_press(|s: &mut State| s.bots_use_selected_template())
            .child(
                El::text(use_label, FS_BODY, t().background)
                    .medium()
                    .size(Size::Fixed(label_w), Size::Fixed(20.0)),
            ),
    );
    // A preview of the bot in its chat.
    let card_w = inner_w - 30.0;
    let mut card_h = 24.0 + 20.0;
    let preview = preview_lines(template);
    for line in preview {
        card_h += 8.0 + wrapped_h(line, card_w, FS_BODY);
    }
    let mut chat = col()
        .size(Size::Fixed(inner_w), Size::Fixed(card_h))
        .fill(crate::theme_tokens::mix_alpha(t().foreground, 4.0, 255))
        .radius(RADIUS_MD)
        .padding(Edges::xy(14.0, 12.0))
        .gap(8.0)
        .child(
            row()
                .size(Size::Fixed(inner_w - 30.0), Size::Fixed(20.0))
                .align(Align::Center)
                .gap(6.0)
                .child(avatar(template.id, title, 16.0))
                .child(fixed_label_medium(
                    &fit_text(title, FS_SMALL, 160.0, true),
                    FS_SMALL,
                    fg_text(),
                    18.0,
                ))
                .child(fixed_label(&tr("in its chat"), FS_SMALL, muted(), 18.0)),
        );
    for line in preview {
        chat = chat.child(wrapped(line, inner_w - 30.0, FS_BODY, fg_text()));
    }
    pane = pane.child(chat);
    pane = pane.child(section_title("What it does first", inner_w));
    pane = pane.child(wrapped(first(template), inner_w, FS_BODY, fg_text()));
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
            event.when,
            event.then,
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
fn wrapped_h(text: &str, w: f32, font: f32) -> f32 {
    (font * 1.45).round() * wrap_to_width(text, font, w, false).len() as f32
}

/// Text wrapped to `w`, one fixed-height line per row.
fn wrapped(text: &str, w: f32, font: f32, color: Color) -> El {
    let lines = wrap_to_width(text, font, w, false);
    let line_h = (font * 1.45).round();
    let mut block = col().size(Size::Fixed(w), Size::Fixed(line_h * lines.len() as f32));
    for line in &lines {
        block = block.child(fixed_label(line, font, color, line_h));
    }
    block
}

fn comes_with(icon: AppIcon, title: &str, detail: &str, tag: &str, w: f32, mono: bool) -> El {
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
        2.0 + wrapped_h(detail, text_w, FS_LABEL)
    };
    let mut text = col()
        .size(Size::Fixed(text_w), Size::Fixed(20.0 + detail_h))
        .gap(2.0);
    let shown = fit_text(title, FS_BODY, text_w, false);
    text = text.child(if mono {
        El::mono(shown.clone(), FS_BODY, fg_text()).size(Size::Fixed(text_w), Size::Fixed(20.0))
    } else {
        fixed_label(&shown, FS_BODY, fg_text(), 20.0)
    });
    if !detail.is_empty() {
        text = text.child(wrapped(detail, text_w, FS_LABEL, muted()));
    }
    let mut item = row()
        .size(Size::Fixed(w), Size::Fixed(20.0 + detail_h + 8.0))
        .gap(12.0)
        .padding(edges(0.0, 4.0, 0.0, 4.0))
        .child(
            col()
                .size(Size::Fixed(16.0), Size::Fixed(20.0))
                .child(El::icon(icons::svg(icon), 16.0, muted())),
        )
        .child(text);
    if !tag.is_empty() {
        item = item.child(fixed_label(tag, FS_SMALL, muted(), 18.0));
    }
    item
}
