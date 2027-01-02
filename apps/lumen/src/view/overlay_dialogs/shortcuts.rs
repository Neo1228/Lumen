//! The keyboard shortcuts sheet.

use super::*;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_XS};
use crate::view::theme::{
    ALPHA_HOVER, CONTROL_COMPACT, FS_BODY, FS_CAPTION, FS_SMALL, LINE_H_BODY, LINE_H_SMALL,
    RADIUS_MD, RADIUS_NONE, RADIUS_SM, accent, accent_ink, fg_body, reading_height, reading_line,
};
use crate::view::widgets::line_label_semibold;

// ---- keyboard shortcut sheet -------------------------------------------------------

pub(super) fn shortcuts_overlay(
    state: &State,
    sheet: &ShortcutsSheet,
    width: f32,
    height: f32,
) -> El {
    let panel_w = if width >= 900.0 {
        crate::view::widgets::frame::DialogWidth::Confirm.px()
    } else {
        (width - 24.0).min(crate::view::widgets::frame::DialogWidth::Confirm.px())
    };
    let panel_h = height.max(320.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("overlay.sheet.title");
    let groups = state.shortcuts_sheet_groups();
    let categories = state.shortcuts_sheet_categories();

    let header = row()
        .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_COMPACT))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(title_line(&label, inner_w - 40.0))
        .child(spacer());

    // Search field: a bordered box showing the filter query.
    let search_text = if sheet.query.is_empty() {
        tr("overlay.sheet.search_placeholder")
    } else {
        sheet.query.clone()
    };
    let search_h = CONTROL_LARGE;
    let search = row()
        .key("sheet.search")
        .role("searchbox")
        .label(tr("overlay.sheet.search"))
        .focusable(true)
        .size(Size::Fixed(inner_w), Size::Fixed(search_h))
        .radius(RADIUS_MD)
        .fill(t().surface)
        .border(over(t().border_strong, t().surface), 1.0)
        .padding(edges(SPACE_LG, 0.0, SPACE_LG, 0.0))
        .align(Align::Center)
        .child(
            El::text(
                fit_text(&search_text, FS_BODY, inner_w - 24.0, false),
                FS_BODY,
                if sheet.query.is_empty() {
                    dim()
                } else {
                    fg_text()
                },
            )
            .size(Size::Fixed(inner_w - 24.0), Size::Fixed(LINE_H_BODY)),
        )
        .on_press(|_s: &mut State| {});

    let (chips, chips_h) = category_chips(state, sheet, &categories, inner_w);
    let footer_h = 32.0;
    // Title row, search, chips, list, footer: four 12px gaps and the panel chrome.
    let list_h = (panel_h
        - 2.0 * PANEL_PAD
        - 2.0
        - CONTROL_COMPACT
        - search_h
        - chips_h
        - footer_h
        - 4.0 * DIALOG_GAP)
        .max(80.0);
    let list = shortcut_list(state, sheet, (&groups, &label), (inner_w, list_h));
    let hint = tr("overlay.sheet.hint");
    let footer = row()
        .size(Size::Fixed(inner_w), Size::Fixed(footer_h))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(fixed_label(&hint, FS_CAPTION, dim(), LINE_H_SMALL))
        .child(spacer())
        .child(dialog_button(
            state,
            "sheet.close.footer",
            &tr("overlay.action.close"),
            ButtonTone::Outline,
            false,
            |s: &mut State| s.close_shortcuts_sheet(),
        ));

    let panel = dialog_surface("sheet.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(DIALOG_GAP)
        .radius(RADIUS_NONE)
        .child(header)
        .child(search)
        .child(chips)
        .child(list)
        .child(footer)
        .child(crate::view::widgets::frame::pinned(
            crate::view::widgets::controls::dialog_close(
                state,
                "sheet.close",
                &tr("overlay.sheet.close"),
                |s: &mut State| s.close_shortcuts_sheet(),
            ),
            panel_w,
        ));
    crate::view::widgets::DialogScaffold::new(
        "sheet.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
    )
    .right_sheet()
    .on_scrim(|s: &mut State| s.close_shortcuts_sheet())
    .build()
}

/// The category filters, wrapped onto as many lines as they need, with their height.
fn category_chips(
    state: &State,
    sheet: &ShortcutsSheet,
    categories: &[String],
    inner_w: f32,
) -> (El, f32) {
    // Chips are as wide as their labels and wrap onto further lines.
    let mut chip_lines: Vec<Vec<El>> = vec![Vec::new()];
    let mut used = 0.0_f32;
    for (index, title) in categories.iter().enumerate() {
        let active = sheet.category == index;
        let key = format!("sheet.cat.{index}");
        let title = sheet_text(title);
        let text_w = text_width_px(&title, FS_SMALL, true) + 1.0;
        let chip_w = snap4(text_w + 16.0).min(inner_w);
        if used > 0.0 && used + 4.0 + chip_w > inner_w {
            chip_lines.push(Vec::new());
            used = 0.0;
        }
        used += if used > 0.0 { 4.0 + chip_w } else { chip_w };
        let hovered = state.input().hovered == Some(key.as_str());
        let chip = crate::view::widgets::press::Pressable::new(key, title.clone())
            .rest(if active {
                accent()
            } else if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(chip_w), Size::Fixed(CONTROL_COMPACT))
                    .radius(RADIUS_SM)
                    .center()
                    .child(
                        El::text(
                            title,
                            FS_SMALL,
                            if active { accent_ink() } else { fg_body() },
                        )
                        .medium()
                        .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
                    ),
                move |s: &mut State| s.set_shortcuts_sheet_category(index),
            );
        if let Some(line) = chip_lines.last_mut() {
            line.push(chip);
        }
    }
    let lines = chip_lines.len() as f32;
    let chips_h = lines * 24.0 + (lines - 1.0) * 4.0 + 4.0;
    let chips = col()
        .size(Size::Fixed(inner_w), Size::Fixed(chips_h))
        .gap(SPACE_XS)
        .justify(Justify::Center)
        .children(chip_lines.into_iter().map(|line| {
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_COMPACT))
                .gap(SPACE_XS)
                .children(line)
        }));

    (chips, chips_h)
}

/// The visible page of headings and shortcuts, with its scroll thumb.
fn shortcut_list(
    state: &State,
    sheet: &ShortcutsSheet,
    (groups, label): (&[crate::state::ShortcutGroup], &str),
    (inner_w, list_h): (f32, f32),
) -> El {
    let row_h = CONTROL_COMPACT;
    let heading_h = 24.0;
    let visible_rows = ((list_h - 8.0) / row_h).floor().max(1.0) as usize;

    let mut entries: Vec<(bool, String, String)> = Vec::new();
    for group in groups {
        entries.push((true, sheet_text(group.title), String::new()));
        for row in &group.rows {
            let chords = if row.chords.is_empty() {
                tr("overlay.sheet.unassigned")
            } else {
                row.chords.join("  ")
            };
            entries.push((false, sheet_text(row.title), chords));
        }
    }
    let total_entries = entries.len();
    let start = sheet.scroll.min(total_entries.saturating_sub(1));
    let mut list = col()
        .key("sheet.list")
        .role("list")
        .label(label.to_owned())
        .size(Size::Fixed(inner_w), Size::Fixed(list_h))
        .clip()
        .gap(0.0);
    if entries.is_empty() {
        let empty = tr("overlay.sheet.empty");
        list = list.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(48.0))
                .center()
                .child(fixed_label(&empty, FS_SMALL, muted(), LINE_H_SMALL)),
        );
    } else {
        // The scrollbar has its own gutter, so it never touches the key column.
        let row_w = inner_w - 12.0;
        let mut y = 0.0_f32;
        for (offset, (heading, title, chords)) in
            entries.iter().skip(start).take(visible_rows).enumerate()
        {
            // The chords take what they need at the right edge; the name gets the rest and
            // wraps, so two long names are never cut down to the same text.
            let chord_w = text_width_px(chords, FS_CAPTION, false).min(row_w * 0.38) + 1.0;
            let title_w = (row_w - chord_w - 4.0 - 8.0 - 2.0 * 8.0).max(60.0);
            let names = if *heading {
                Vec::new()
            } else {
                wrap_to_width(title, FS_SMALL, title_w, false)
            };
            let h = if *heading {
                heading_h
            } else {
                row_h - LINE_H_SMALL + reading_height(FS_SMALL, names.len())
            };
            let line_h = reading_line(FS_SMALL, names.len());
            if y + h > list_h {
                break;
            }
            let idx = start + offset;
            if *heading {
                let upper = title.to_uppercase();
                let shown = fit_text(&upper, FS_CAPTION, row_w - 8.0, true);
                list = list.child(
                    row()
                        .size(Size::Fixed(row_w), Size::Fixed(heading_h))
                        .padding(edges(SPACE_XS, 0.0, 0.0, 0.0))
                        .align(Align::Center)
                        .child(line_label_semibold(&shown, FS_CAPTION, muted())),
                );
            } else {
                let shown_chords = fit_text(chords, FS_CAPTION, row_w * 0.38, false);
                let chords_color = if *chords == tr("overlay.sheet.unassigned") {
                    dim()
                } else {
                    muted()
                };
                let hovered = state.input().hovered == Some("sheet.row");
                list = list.child(
                    row()
                        .key(format!("sheet.row.{idx}"))
                        .role("listitem")
                        .label(format!("{title}: {chords}"))
                        .size(Size::Fixed(row_w), Size::Fixed(h))
                        .gap(SPACE_MD)
                        .padding(edges(SPACE_XS, 0.0, SPACE_MD, 0.0))
                        .radius(RADIUS_SM)
                        .align(Align::Center)
                        .fill(if hovered {
                            fg_u8(ALPHA_HOVER)
                        } else {
                            Color::TRANSPARENT
                        })
                        .child(names.into_iter().fold(
                            col().size(Size::Fixed(title_w), Size::Fixed(h - 10.0)),
                            |column, line| {
                                column.child(
                                    El::text(line, FS_SMALL, fg_body())
                                        .size(Size::Fixed(title_w), Size::Fixed(line_h)),
                                )
                            },
                        ))
                        .child(spacer())
                        .child(
                            El::text(shown_chords, FS_CAPTION, chords_color)
                                .size(Size::Fixed(chord_w), Size::Fixed(LINE_H_SMALL)),
                        ),
                );
            }
            y += h;
        }
        if total_entries > visible_rows {
            let track_h = list_h - 8.0;
            let thumb_h = thumb_len(track_h, visible_rows as f32, total_entries as f32);
            let travel = (track_h - thumb_h).max(0.0);
            let at = if total_entries > 1 {
                start as f32 / (total_entries - 1) as f32
            } else {
                0.0
            };
            list = list.child(scroll_thumb(
                ScrollThumb::Sleek,
                inner_w - 12.0,
                4.0,
                track_h,
                thumb_h,
                travel * at,
            ));
        }
    }

    list
}
