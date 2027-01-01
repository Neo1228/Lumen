//! Panels and pages drawn by plugins: the declarative UI tree, laid out and painted with Lumen's own
//! controls. A plugin supplies data (text, buttons, lists, tables, forms); it never supplies markup,
//! styles or images, so its pages follow the theme, the keyboard rules and the accessibility tree
//! like the rest of the app. Heights are computed from the data, so the page scrolls exactly.

use crate::state::PluginSurface;
use crate::state::plugin_ui::{
    ButtonVariant, Column, Direction, FieldKind, FormField, ListItem, Tone, UiNode, Value, json,
};
use crate::view::theme::ALPHA_HOVER;
use crate::view::theme::{ALPHA_EDGE, ALPHA_FAINT, ALPHA_SOFT, ALPHA_TINT, RADIUS_XS, SPACE_2XL, SPACE_3XL, SPACE_MD, SPACE_LG, SPACE_XS};

use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, mono_width, text_width_px, wrap_to_width};
use crate::view::theme::{FS_BODY, FS_SMALL, FS_CAPTION, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, accent, accent_ink, dim, divider, edges, fg_body, fg_text, green, muted, red, yellow};
use crate::view::widgets::{fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered};
use lumen_i18n::Arg;
use crate::view::theme::{SPACE_SM};
use crate::view::theme::{CONTROL, CONTROL_COMPACT, CONTROL_LARGE, ROW_DETAIL_H};
use crate::view::theme::FS_TITLE;
use crate::view::theme::LINE_H_TITLE;
use crate::view::theme::FS_EMPHASIS;

const GAP_UNIT: f32 = SPACE_SM;
const BUTTON_H: f32 = CONTROL_LARGE;
const ROW_H: f32 = ROW_DETAIL_H;
const TABLE_ROW_H: f32 = CONTROL;
const FIELD_H: f32 = CONTROL_LARGE;
const CODE_LINE_H: f32 = LINE_H_SMALL;

fn tone_color(tone: Tone) -> Color {
    match tone {
        Tone::Neutral => fg_body(),
        Tone::Accent => accent(),
        Tone::Success => green(),
        Tone::Warning => yellow(),
        Tone::Danger => red(),
        Tone::Muted => muted(),
    }
}

/// Body of the open plugin page: the plugin's tree under a one-line caption, or a notice while a
/// command plugin has not drawn anything yet.
pub(super) fn plugin_body(state: &State, width: f32) -> (El, f32) {
    let Some(view) = state.plugin_surface_view() else {
        let note = fixed_label(&tr("plugins.page.empty"), FS_BODY, muted(), LINE_H_BODY);
        return (
            col()
                .size(Size::Fixed(width), Size::Fixed(60.0))
                .padding(Edges::xy(0.0, SPACE_2XL))
                .child(note),
            60.0,
        );
    };
    let caption = fixed_label(&view.plugin_name, FS_SMALL, dim(), LINE_H_SMALL);
    let (content, content_h) = match &view.tree {
        Some(tree) => render(state, tree, width, &view.surface, "0"),
        None => {
            let text = tr_args(
                "plugins.page.waiting",
                &[("plugin", Arg::Str(&view.plugin_name))],
            );
            (
                fixed_label(&text, FS_BODY, muted(), LINE_H_BODY),
                LINE_H_BODY,
            )
        }
    };
    let total = 20.0 + LINE_H_SMALL + 12.0 + content_h + 24.0;
    let body = col()
        .key("plugin.page.body")
        .size(Size::Fixed(width), Size::Fixed(total))
        .padding(edges(0.0, SPACE_2XL, 0.0, SPACE_3XL))
        .gap(SPACE_LG)
        .child(caption)
        .child(content);
    (body, total)
}

/// Body of the inspector's Plugins tab: a chooser when several panels exist, then the selected
/// panel's tree in a scrolling viewport. The wheel offset lives in the state.
pub(super) fn plugin_dock_body(state: &State, width: f32, height: f32) -> El {
    let panels = state.plugin_dock_panels();
    let mut body = col().size(Size::Fixed(width), Size::Fixed(height));
    let mut used = 0.0;
    if panels.len() > 1 {
        let mut chooser = col()
            .size(Size::Fixed(width), Size::Fixed(0.0))
            .padding(Edges::xy(SPACE_MD, SPACE_XS));
        let mut chooser_h = 8.0;
        for (i, panel) in panels.iter().enumerate() {
            let key = format!("plugin.dock.panel.{i}");
            let hovered = is_hovered(state, &key);
            let surface = panel.surface.clone();
            let label = format!("{}: {}", panel.plugin_name, panel.title);
            chooser = chooser.child(
                crate::view::widgets::press::Pressable::new(key, label.clone())
                    .rest(if panel.selected {
                        crate::theme_tokens::fg_u8(ALPHA_TINT)
                    } else if hovered {
                        crate::theme_tokens::fg_u8(ALPHA_SOFT)
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .checked(panel.selected)
                            .size(Size::Fixed(width - 16.0), Size::Fixed(CONTROL_COMPACT))
                            .padding(Edges::xy(SPACE_MD, 0.0))
                            .radius(RADIUS_SM)
                            .align(Align::Center)
                            .child(fixed_label(
                                &fit_text(&label, FS_SMALL, width - 40.0, false),
                                FS_SMALL,
                                if panel.selected { fg_text() } else { muted() },
                                LINE_H_SMALL,
                            )),
                        move |s: &mut State| s.select_plugin_dock(surface.clone()),
                    ),
            );
            chooser_h += 26.0;
        }
        chooser.style.height = Size::Fixed(chooser_h);
        body = body.child(chooser).child(
            row()
                .size(Size::Fixed(width), Size::Fixed(1.0))
                .fill(divider()),
        );
        used = chooser_h + 1.0;
    }
    let view_h = (height - used).max(40.0);
    let inner_w = (width - 24.0).max(120.0);
    let (content, content_h) = match state.plugin_dock_view() {
        Some(view) => match &view.tree {
            Some(tree) => render(state, tree, inner_w, &view.surface, "0"),
            None => (
                fixed_label(
                    &fit_text(
                        &tr_args(
                            "plugins.page.waiting",
                            &[("plugin", Arg::Str(&view.plugin_name))],
                        ),
                        FS_BODY,
                        inner_w,
                        false,
                    ),
                    FS_BODY,
                    muted(),
                    LINE_H_BODY,
                ),
                LINE_H_BODY,
            ),
        },
        None => (
            fixed_label(
                &fit_text(&tr("plugins.dock.empty"), FS_BODY, inner_w, false),
                FS_BODY,
                muted(),
                LINE_H_BODY,
            ),
            LINE_H_BODY,
        ),
    };
    let total = content_h + 24.0;
    state.report_plugin_dock_extent(total, view_h);
    let max_scroll = (total - view_h).max(0.0);
    let offset = state.plugin_dock_scroll().clamp(0.0, max_scroll);
    let inner = col()
        .key("plugin.dock.body")
        .size(Size::Fixed(width), Size::Fixed(total))
        .padding(edges(SPACE_LG, SPACE_LG, SPACE_LG, SPACE_LG))
        .child(content);
    let mut viewport = col()
        .size(Size::Fixed(width), Size::Fixed(view_h))
        .clip()
        .child(inner.absolute(0.0, -offset));
    if max_scroll > 0.0 {
        let thumb_h = crate::view::widgets::thumb_len(view_h, view_h, total);
        let thumb_y = (view_h - thumb_h) * (offset / max_scroll);
        viewport = viewport.child(crate::view::widgets::scroll_thumb(
            crate::view::widgets::ScrollThumb::Radix,
            width - 12.0,
            0.0,
            view_h,
            thumb_h,
            thumb_y,
        ));
    }
    body.child(viewport)
}

fn gap_px(gap: u8) -> f32 {
    f32::from(gap) * GAP_UNIT
}

/// Lay out one node in `width`; `path` makes element keys unique and stable.
fn render(
    state: &State,
    node: &UiNode,
    width: f32,
    surface: &PluginSurface,
    path: &str,
) -> (El, f32) {
    match node {
        UiNode::Stack {
            direction,
            gap,
            children,
        } => stack(state, *direction, *gap, children, width, surface, path),
        UiNode::Text {
            text,
            tone,
            bold,
            mono,
        } => text_block(text, *tone, *bold, *mono, width),
        UiNode::Heading { text, level } => {
            let (size, line) = match level {
                1 => (FS_TITLE, LINE_H_TITLE),
                2 => (FS_EMPHASIS, LINE_H_BODY),
                _ => (FS_BODY, LINE_H_BODY),
            };
            let shown = fit_text(text, size, width, true);
            (fixed_label_semibold(&shown, size, fg_text(), line), line)
        }
        UiNode::Badge { text, tone } => badge(text, *tone, width),
        UiNode::Button {
            label,
            command,
            variant,
            disabled,
        } => button(
            state, label, command, *variant, *disabled, width, path, surface,
        ),
        UiNode::List { items, empty } => list(state, items, empty, width, path, surface),
        UiNode::Table {
            columns,
            rows,
            empty,
        } => table(columns, rows, empty, width),
        UiNode::KeyValue { items } => key_value(items, width),
        UiNode::Form {
            fields,
            submit_label,
            command,
        } => form(state, fields, submit_label, command, width, surface, path),
        UiNode::Progress { value, label } => progress(*value, label, width),
        UiNode::Code { text } => code(text, width),
        UiNode::Divider => (
            row()
                .size(Size::Fixed(width), Size::Fixed(1.0))
                .fill(divider()),
            1.0,
        ),
    }
}

fn stack(
    state: &State,
    direction: Direction,
    gap: u8,
    children: &[UiNode],
    width: f32,
    surface: &PluginSurface,
    path: &str,
) -> (El, f32) {
    let gap = gap_px(gap);
    if children.is_empty() {
        return (col().size(Size::Fixed(width), Size::Fixed(0.0)), 0.0);
    }
    match direction {
        Direction::Column => {
            let mut el = col().size(Size::Fixed(width), Size::Fixed(0.0)).gap(gap);
            let mut total = 0.0;
            for (i, child) in children.iter().enumerate() {
                let (built, h) = render(state, child, width, surface, &format!("{path}.{i}"));
                total += h + if i > 0 { gap } else { 0.0 };
                el = el.child(built);
            }
            el.style.height = Size::Fixed(total);
            (el, total)
        }
        Direction::Row => {
            let n = children.len() as f32;
            let each = ((width - gap * (n - 1.0)) / n).floor().max(40.0);
            let mut el = row()
                .size(Size::Fixed(width), Size::Fixed(0.0))
                .gap(gap)
                .align(Align::Start);
            let mut tallest = 0.0_f32;
            for (i, child) in children.iter().enumerate() {
                let (built, h) = render(state, child, each, surface, &format!("{path}.{i}"));
                tallest = tallest.max(h);
                el = el.child(built);
            }
            el.style.height = Size::Fixed(tallest);
            (el, tallest)
        }
    }
}

fn text_block(text: &str, tone: Tone, bold: bool, mono: bool, width: f32) -> (El, f32) {
    let color = tone_color(tone);
    let lines = wrap_to_width(text, FS_BODY, width, bold);
    let mut el = col().size(
        Size::Fixed(width),
        Size::Fixed(lines.len() as f32 * LINE_H_BODY),
    );
    for line in &lines {
        let label = if mono {
            El::mono(line.clone(), FS_BODY, color).size(
                Size::Fixed(mono_width(line, FS_BODY) + 1.0),
                Size::Fixed(LINE_H_BODY),
            )
        } else if bold {
            fixed_label_medium(line, FS_BODY, color, LINE_H_BODY)
        } else {
            fixed_label(line, FS_BODY, color, LINE_H_BODY)
        };
        el = el.child(label);
    }
    let h = lines.len() as f32 * LINE_H_BODY;
    (el, h)
}

fn badge(text: &str, tone: Tone, width: f32) -> (El, f32) {
    let shown = fit_text(text, FS_CAPTION, (width - 16.0).max(16.0), false);
    let color = tone_color(tone);
    let el = crate::view::widgets::badge_pill(
        &shown,
        FS_CAPTION,
        false,
        color,
        Color::TRANSPARENT,
        Some((color, 1.0)),
        8.0,
        20.0,
        RADIUS_MD,
        None,
    );
    (el, 20.0)
}

/// Fill, label ink and border of a plugin panel button.
pub(in crate::view) fn button_colors(
    variant: ButtonVariant,
    hovered: bool,
) -> (Color, Color, Color) {
    match variant {
        ButtonVariant::Primary => (accent(), accent_ink(), Color::TRANSPARENT),
        ButtonVariant::Danger => (
            if hovered { red() } else { Color::TRANSPARENT },
            if hovered { t().on_danger } else { red() },
            red(),
        ),
        ButtonVariant::Ghost => (
            Color::TRANSPARENT,
            if hovered { fg_text() } else { muted() },
            Color::TRANSPARENT,
        ),
        ButtonVariant::Secondary => (
            if hovered {
                crate::theme_tokens::fg_u8(ALPHA_TINT)
            } else {
                Color::TRANSPARENT
            },
            fg_text(),
            divider(),
        ),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "a button needs its label, command, look, size, element path and owning surface"
)]
fn button(
    state: &State,
    label: &str,
    command: &str,
    variant: ButtonVariant,
    disabled: bool,
    width: f32,
    path: &str,
    surface: &PluginSurface,
) -> (El, f32) {
    let key = format!("plugin.ui.button.{path}");
    let hovered = is_hovered(state, &key) && !disabled;
    let shown = fit_text(label, FS_BODY, (width - 24.0).max(24.0), false);
    let w = (text_width_px(&shown, FS_BODY, false) + 28.0)
        .ceil()
        .min(width)
        .max(44.0);
    let (fill, ink, border) = button_colors(variant, hovered);
    // A disabled filled button turns neutral: its own ink on a washed accent cannot be read.
    let (fill, ink) = match (disabled, variant) {
        (true, ButtonVariant::Primary) => (crate::theme_tokens::fg_u8(ALPHA_TINT), muted()),
        (true, _) => (fill, dim()),
        (false, _) => (fill, ink),
    };
    let command = command.to_owned();
    let mut el = crate::view::widgets::press::Pressable::new(key, label)
        .frame(row())
        .size(Size::Fixed(w), Size::Fixed(BUTTON_H))
        .fill(fill)
        .border(border, 1.0)
        .radius(RADIUS_MD)
        .center()
        .child(fixed_label_medium(&shown, FS_BODY, ink, LINE_H_BODY));
    if !disabled {
        let surface = surface.clone();
        el = el.on_press(move |s: &mut State| {
            s.plugin_ui_press_on(&surface, &command, Value::Null);
        });
    }
    (el, BUTTON_H)
}

fn list(
    state: &State,
    items: &[ListItem],
    empty: &str,
    width: f32,
    path: &str,
    surface: &PluginSurface,
) -> (El, f32) {
    if items.is_empty() {
        let text = if empty.is_empty() {
            tr("plugins.page.empty")
        } else {
            empty.to_owned()
        };
        return (
            fixed_label(
                &fit_text(&text, FS_BODY, width, false),
                FS_BODY,
                muted(),
                LINE_H_BODY,
            ),
            LINE_H_BODY,
        );
    }
    let mut el = col().size(Size::Fixed(width), Size::Fixed(items.len() as f32 * ROW_H));
    for (i, item) in items.iter().enumerate() {
        let key = format!("plugin.ui.item.{path}.{i}");
        let hovered = item.command.is_some() && is_hovered(state, &key);
        let badge_w = item
            .badge
            .as_ref()
            .map_or(0.0, |b| text_width_px(b, FS_CAPTION, false) + 24.0);
        let text_w = (width - 24.0 - badge_w).max(40.0);
        let mut texts = col()
            .size(Size::Grow(1.0), Size::Fixed(ROW_H - 8.0))
            .justify(Justify::Center)
            .child(fixed_label(
                &fit_text(&item.title, FS_BODY, text_w, false),
                FS_BODY,
                tone_color(item.tone),
                LINE_H_BODY,
            ));
        if !item.subtitle.is_empty() {
            texts = texts.child(fixed_label(
                &fit_text(&item.subtitle, FS_SMALL, text_w, false),
                FS_SMALL,
                muted(),
                LINE_H_SMALL,
            ));
        }
        let mut line = row()
            .size(Size::Fixed(width), Size::Fixed(ROW_H))
            .padding(Edges::xy(0.0, SPACE_XS))
            .gap(SPACE_MD)
            .align(Align::Center)
            .radius(RADIUS_SM)
            .fill(if hovered {
                crate::theme_tokens::fg_u8(ALPHA_SOFT)
            } else {
                Color::TRANSPARENT
            })
            .child(texts);
        if let Some(text) = &item.badge {
            line = line.child(badge(text, item.tone, 160.0).0);
        }
        if let Some(command) = item.command.clone() {
            let id = item.id.clone();
            let surface = surface.clone();
            line = crate::view::widgets::press::Pressable::new(key, item.title.clone())
                .frame(line)
                .on_press(move |s: &mut State| s.plugin_ui_press_on(&surface, &command, json!(id)));
        }
        el = el.child(line);
    }
    let total = items.len() as f32 * ROW_H;
    (el, total)
}

fn table(columns: &[Column], rows: &[Vec<String>], empty: &str, width: f32) -> (El, f32) {
    let col_w = (width / columns.len().max(1) as f32).floor();
    let cell = |text: &str, right: bool, bold: bool, color: Color| {
        let shown = fit_text(text, FS_SMALL, (col_w - 12.0).max(16.0), bold);
        let w = text_width_px(&shown, FS_SMALL, bold);
        let inner = if bold {
            fixed_label_medium(&shown, FS_SMALL, color, LINE_H_SMALL)
        } else {
            fixed_label(&shown, FS_SMALL, color, LINE_H_SMALL)
        };
        row()
            .size(Size::Fixed(col_w), Size::Fixed(TABLE_ROW_H))
            .padding(Edges::xy(0.0, 0.0))
            .align(Align::Center)
            .justify(if right { Justify::End } else { Justify::Start })
            .child(inner.size(Size::Fixed(w + 1.0), Size::Fixed(LINE_H_SMALL)))
    };
    let mut header = row().size(Size::Fixed(width), Size::Fixed(TABLE_ROW_H));
    for column in columns {
        header = header.child(cell(&column.title, column.right, true, muted()));
    }
    let mut el = col()
        .size(Size::Fixed(width), Size::Fixed(0.0))
        .child(header)
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(1.0))
                .fill(divider()),
        );
    let mut total = TABLE_ROW_H + 1.0;
    if rows.is_empty() && !empty.is_empty() {
        el = el.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(TABLE_ROW_H))
                .padding(Edges::xy(0.0, 0.0))
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(empty, FS_SMALL, width - 12.0, false),
                    FS_SMALL,
                    muted(),
                    LINE_H_SMALL,
                )),
        );
        total += TABLE_ROW_H;
    }
    for cells in rows {
        let mut line = row().size(Size::Fixed(width), Size::Fixed(TABLE_ROW_H));
        for (i, text) in cells.iter().enumerate() {
            line = line.child(cell(
                text,
                columns.get(i).is_some_and(|c| c.right),
                false,
                fg_body(),
            ));
        }
        el = el.child(line);
        total += TABLE_ROW_H;
    }
    el.style.height = Size::Fixed(total);
    (el, total)
}

fn key_value(items: &[(String, String)], width: f32) -> (El, f32) {
    let label_w = (width * 0.35).floor();
    let value_w = (width - label_w - 12.0).max(24.0);
    let mut el = col().size(Size::Fixed(width), Size::Fixed(items.len() as f32 * 28.0));
    for (label, value) in items {
        el = el.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(CONTROL))
                .gap(SPACE_LG)
                .align(Align::Center)
                .child(
                    fixed_label(
                        &fit_text(label, FS_SMALL, label_w, false),
                        FS_SMALL,
                        muted(),
                        LINE_H_SMALL,
                    )
                    .width(Size::Fixed(label_w)),
                )
                .child(fixed_label(
                    &fit_text(value, FS_BODY, value_w, false),
                    FS_BODY,
                    fg_body(),
                    LINE_H_BODY,
                )),
        );
    }
    (el, items.len() as f32 * 28.0)
}

fn progress(value: f64, label: &str, width: f32) -> (El, f32) {
    let bar_h = 6.0;
    let mut el = col()
        .size(Size::Fixed(width), Size::Fixed(0.0))
        .gap(SPACE_XS);
    let mut total = bar_h;
    if !label.is_empty() {
        el = el.child(fixed_label(
            &fit_text(label, FS_SMALL, width, false),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ));
        total += LINE_H_SMALL + 4.0;
    }
    let filled = (width * value.clamp(0.0, 1.0) as f32).floor();
    el = el.child(
        row()
            .size(Size::Fixed(width), Size::Fixed(bar_h))
            .radius(RADIUS_XS)
            .fill(crate::theme_tokens::fg_u8(ALPHA_HOVER))
            .clip_rounded()
            .child(crate::view::widgets::progress_fill(
                &format!("plugin.progress.{label}"),
                width,
                filled,
                bar_h,
                accent(),
            )),
    );
    el.style.height = Size::Fixed(total);
    (el, total)
}

fn code(text: &str, width: f32) -> (El, f32) {
    let inner_w = (width - 24.0).max(40.0);
    let mut lines: Vec<String> = Vec::new();
    for logical in text.lines() {
        lines.extend(lumen_core::textfield::code::wrap_code_line(
            logical,
            ((inner_w / mono_width("0", FS_SMALL).max(1.0)).floor() as usize).max(8),
        ));
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    let h = lines.len() as f32 * CODE_LINE_H + 16.0;
    let mut el = col()
        .size(Size::Fixed(width), Size::Fixed(h))
        .padding(Edges::xy(SPACE_LG, SPACE_MD))
        .radius(RADIUS_MD)
        .fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
        .border(divider(), 1.0);
    for line in &lines {
        el = el.child(El::mono(line.clone(), FS_SMALL, fg_body()).size(
            Size::Fixed(mono_width(line, FS_SMALL) + 1.0),
            Size::Fixed(CODE_LINE_H),
        ));
    }
    (el, h)
}

fn form(
    state: &State,
    fields: &[FormField],
    submit_label: &str,
    command: &str,
    width: f32,
    surface: &PluginSurface,
    path: &str,
) -> (El, f32) {
    let mut el = col()
        .size(Size::Fixed(width), Size::Fixed(0.0))
        .gap(SPACE_MD);
    let mut total = 0.0;
    for (i, field) in fields.iter().enumerate() {
        let key = format!("plugin.ui.field.{path}.{i}");
        let value = state.plugin_form_value(surface, &field.key, field.default.as_ref());
        let label = fixed_label(
            &fit_text(&field.label, FS_SMALL, width, false),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        );
        let (control, control_h) = field_control(state, field, value, width, &key, surface);
        el = el.child(
            col()
                .size(
                    Size::Fixed(width),
                    Size::Fixed(LINE_H_SMALL + 4.0 + control_h),
                )
                .gap(SPACE_XS)
                .child(label)
                .child(control),
        );
        total += LINE_H_SMALL + 4.0 + control_h + if i > 0 { 10.0 } else { 0.0 };
    }
    let fields_owned: Vec<FormField> = fields.to_vec();
    let command = command.to_owned();
    let submit_surface = surface.clone();
    let key = format!("plugin.ui.submit.{path}");
    let hovered = is_hovered(state, &key);
    let shown = fit_text(submit_label, FS_BODY, width - 24.0, false);
    let w = (text_width_px(&shown, FS_BODY, false) + 28.0)
        .ceil()
        .min(width)
        .max(64.0);
    let submit = crate::view::widgets::press::Pressable::new(key, submit_label)
        .rest(if hovered {
            crate::theme_tokens::fg_u8(ALPHA_EDGE)
        } else {
            accent()
        })
        .build(
            row()
                .size(Size::Fixed(w), Size::Fixed(BUTTON_H))
                .radius(RADIUS_MD)
                .center()
                .child(fixed_label_medium(
                    &shown,
                    FS_BODY,
                    if hovered { fg_text() } else { accent_ink() },
                    LINE_H_BODY,
                )),
            move |s: &mut State| {
                s.plugin_form_submit_on(&submit_surface, &fields_owned, &command);
            },
        );
    el = el.child(submit);
    total += BUTTON_H + 10.0;
    el.style.height = Size::Fixed(total);
    (el, total)
}

/// What pressing a form control does to the state.
type PressHandler = Box<dyn Fn(&mut State)>;

fn field_control(
    state: &State,
    field: &FormField,
    value: Option<Value>,
    width: f32,
    key: &str,
    surface: &PluginSurface,
) -> (El, f32) {
    let hovered = is_hovered(state, key);
    let (shown, press): (String, PressHandler) = match &field.kind {
        FieldKind::Checkbox => {
            let on = value.as_ref().and_then(Value::as_bool).unwrap_or(false);
            let (surface, name) = (surface.clone(), field.key.clone());
            (
                if on {
                    tr("plugins.detail.on")
                } else {
                    tr("plugins.detail.off")
                },
                Box::new(move |s: &mut State| s.plugin_form_set(&surface, &name, json!(!on))),
            )
        }
        FieldKind::Select(options) => {
            let at = options
                .iter()
                .position(|(v, _)| value.as_ref().and_then(Value::as_str) == Some(v.as_str()));
            let label = at
                .and_then(|i| options.get(i))
                .map_or_else(String::new, |(_, label)| label.clone());
            let next = options
                .get((at.map_or(0, |i| i + 1)) % options.len().max(1))
                .map(|(v, _)| v.clone())
                .unwrap_or_default();
            let (surface, name) = (surface.clone(), field.key.clone());
            (
                label,
                Box::new(move |s: &mut State| s.plugin_form_set(&surface, &name, json!(next))),
            )
        }
        FieldKind::Text { .. } | FieldKind::Number => {
            let editing = state
                .plugin_form_editing()
                .filter(|(name, _)| *name == field.key);
            if let Some((_, text_field)) = editing {
                return editing_control(state, field, text_field.clone(), width, key);
            }
            let current = match &value {
                Some(Value::String(text)) => text.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            };
            let (surface, name, text) = (surface.clone(), field.key.clone(), current.clone());
            (
                current,
                Box::new(move |s: &mut State| s.begin_plugin_form_edit(&surface, &name, &text)),
            )
        }
    };
    let display = if shown.is_empty() {
        field.placeholder.clone()
    } else {
        shown.clone()
    };
    let color = if shown.is_empty() { dim() } else { fg_text() };
    let el = crate::view::widgets::press::Pressable::new(key.to_owned(), field.label.clone())
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(FIELD_H))
                .padding(Edges::xy(SPACE_MD, 0.0))
                .radius(RADIUS_MD)
                .border(if hovered { muted() } else { divider() }, 1.0)
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&display, FS_BODY, width - 24.0, false),
                    FS_BODY,
                    color,
                    LINE_H_BODY,
                )),
            move |s: &mut State| press(s),
        );
    (el, FIELD_H)
}

/// A text or number field while it is being typed into: the shared field widget with caret,
/// selection and IME underline; Enter commits and Escape cancels (see `plugin_page_key`).
fn editing_control(
    state: &State,
    field: &FormField,
    text_field: lumen_core::textfield::TextField,
    width: f32,
    key: &str,
) -> (El, f32) {
    use crate::view::field::{FieldLook, single_line_body};
    let body = single_line_body(
        state,
        "plugin.field.edit",
        &text_field,
        true,
        &field.placeholder,
        (width - 22.0).max(24.0),
        FieldLook {
            font: FS_BODY,
            color: fg_text(),
            placeholder_color: dim(),
            height: LINE_H_BODY,
        },
        None,
    );
    let el = crate::view::widgets::press::Pressable::new(key.to_owned(), field.label.clone())
        .frame(row())
        .role("text")
        .size(Size::Fixed(width), Size::Fixed(FIELD_H))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .radius(RADIUS_MD)
        .border(accent(), 1.0)
        .align(Align::Center)
        .child(body);
    (el, FIELD_H)
}
