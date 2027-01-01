//! The Search tab of the right inspector: query with case,
//! whole-word and regex toggles, include/exclude glob fields, replace with preview and
//! per-match/per-file/all apply, and streaming results grouped by file with highlighted matches.

use super::fit_path::fit_middle;
use crate::state::{FieldBox, SearchField, SearchPhase, SearchRow};
use crate::theme_tokens::mix_alpha;
use crate::view::field::{FieldLook, key_rects, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::metrics::{
    SEARCH_ACTION_W_PX, SEARCH_LINE_NO_W_PX, SEARCH_TOGGLE_ICON_W_PX,
};
use crate::view::inspector::source_control_field::field_fill;
use crate::view::prelude::*;
use crate::view::text::{fit_mono_head, fit_text, mono_width, text_width_px, text_width_px_weight};
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, FS_CAPTION, FS_SMALL, ICON_MD, ICON_SM, LINE_H_BODY, LINE_H_SMALL,
    RADIUS_MD, RADIUS_SM, RADIUS_XS, SPACE_2XS, SPACE_MD, SPACE_XS, dim, edges, fg_text,
    inspector_surface, muted, over,
};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::{ScrollThumb, is_hovered, scroll_thumb, thumb_len};
use lumen_i18n::Arg;

const FIELD_H: f32 = CONTROL;
const GLOB_H: f32 = CONTROL;
const GLOB_LABEL_H: f32 = LINE_H_SMALL;
const GLOB_GAP: f32 = SPACE_XS;
const FILTERS_GAP: f32 = SPACE_MD;
const TOGGLE_H: f32 = CONTROL_COMPACT;
const SUMMARY_H: f32 = CONTROL_COMPACT;
const FILE_ROW_H: f32 = CONTROL_COMPACT;
const MATCH_ROW_H: f32 = CONTROL_COMPACT;
const PREVIEW_ROW_H: f32 = LINE_H_SMALL;
const PAD_X: f32 = SPACE_MD;
const ROW_INSET: f32 = SPACE_MD;

pub(in crate::view) fn inspector_search_body(state: &State, width: f32, height: f32) -> El {
    let panel = state.search();
    let inner_w = (width - PAD_X * 2.0).max(80.0);
    let replace_h = if panel.replace_open {
        FIELD_H + SPACE_XS + TOGGLE_H + SPACE_MD
    } else {
        0.0
    };
    let filters_h = if panel.filters_open {
        FILTERS_GAP + (GLOB_LABEL_H + GLOB_GAP + GLOB_H) * 2.0 + FILTERS_GAP
    } else {
        0.0
    };
    let top_h = 3.0 * SPACE_MD + FIELD_H + TOGGLE_H + SPACE_XS + filters_h + SUMMARY_H + replace_h;
    let list_h = (height - top_h).max(60.0);
    let mut body = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(inspector_surface())
        .padding(edges(PAD_X, SPACE_MD, PAD_X, 0.0))
        .gap(0.0);
    body = body
        .child(field(state, SearchField::Query, inner_w, FIELD_H))
        .child(spacer_h(SPACE_MD))
        .child(toggles_row(state, inner_w))
        .child(spacer_h(SPACE_XS));
    if panel.filters_open {
        body = body
            .child(spacer_h(FILTERS_GAP))
            .child(glob_field(
                state,
                SearchField::Include,
                tr("editor_files.search.files_to_include"),
                inner_w,
            ))
            .child(spacer_h(FILTERS_GAP))
            .child(glob_field(
                state,
                SearchField::Exclude,
                tr("editor_files.search.files_to_exclude"),
                inner_w,
            ))
            .child(spacer_h(FILTERS_GAP));
    }
    body = body.child(summary_row(state, inner_w));
    if panel.replace_open {
        body = body
            .child(spacer_h(SPACE_MD))
            .child(field(state, SearchField::Replace, inner_w, FIELD_H))
            .child(spacer_h(SPACE_XS))
            .child(replace_row(state, inner_w));
    }
    body = body
        .child(spacer_h(SPACE_MD))
        .child(result_list(state, inner_w, list_h));
    let widths = state.layout_widths();
    let origin = (
        state.panels().viewport.0.max(1.0) - widths.inspector,
        crate::view::app_menu::menu_bar_height(state) + crate::theme_tokens::APP_HEADER_H,
    );
    let keys: [&str; 4] = SearchField::KEYS.map(|(key, _)| key);
    let rects = key_rects(&body, &keys);
    for (key, rect) in keys.into_iter().zip(rects) {
        let Some((x, y, w, h)) = rect else {
            continue;
        };
        state.report_field_box(
            key,
            FieldBox {
                x: origin.0 + x + SPACE_MD,
                y: origin.1 + y + (h - LINE_H_SMALL) / 2.0,
                w: (w - 18.0).max(24.0),
                h: LINE_H_SMALL,
                font: FS_CAPTION,
            },
        );
    }
    body
}

fn spacer_h(h: f32) -> El {
    row().size(Size::Grow(1.0), Size::Fixed(h))
}

fn field(state: &State, field: SearchField, width: f32, height: f32) -> El {
    let focused = state.search_focused_field() == Some(field);
    let inner = state.search_field(field);
    let invalid = field == SearchField::Query && state.search().pattern_invalid();
    let committed = inner.text().to_owned();
    let caret = inner.caret().min(committed.len());
    let budget = (width - 18.0).max(24.0);
    let structural = state.search().structural;
    let body = single_line_body(
        state,
        field.key(),
        inner,
        focused,
        &match field {
            SearchField::Query if structural => tr("editor_files.search.structural_placeholder"),
            SearchField::Include => tr("editor_files.search.include_placeholder"),
            SearchField::Exclude => tr("editor_files.search.exclude_placeholder"),
            _ => lumen_i18n::tr_source(field.placeholder()),
        },
        budget,
        FieldLook {
            font: FS_CAPTION,
            color: fg_text(),
            placeholder_color: dim(),
            height: LINE_H_SMALL,
        },
        None,
    );
    row()
        .key(field.key())
        .role("textbox")
        .label(lumen_i18n::tr_source(field.label()))
        .focusable(true)
        .access(
            lumen_framework::AccessInfo::default()
                .with_value(committed)
                .with_selection(caret, caret),
        )
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(field_fill())
        .border(
            if invalid {
                t().danger
            } else if focused {
                t().ring
            } else {
                over(t().border_strong, field_fill())
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .align(Align::Center)
        .on_press(move |s: &mut State| s.search_focus_field(field))
        .child(body)
}

fn glob_field(state: &State, which: SearchField, label: String, width: f32) -> El {
    col()
        .size(
            Size::Fixed(width),
            Size::Fixed(GLOB_LABEL_H + GLOB_GAP + GLOB_H),
        )
        .gap(GLOB_GAP)
        .child(
            El::text(label, FS_CAPTION, muted())
                .fit_content()
                .height(Size::Fixed(GLOB_LABEL_H)),
        )
        .child(field(state, which, width, GLOB_H))
}

const LIST_FILTER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M7 12h10"/><path d="M11 18h2"/></svg>"#;

fn filter_toggle(state: &State, width: f32) -> El {
    let panel = state.search();
    let active = panel.filters_open;
    let has_filters = state.search_has_filters();
    let hovered = is_hovered(state, "search.toggle.filters");
    let fill = if active {
        mix_alpha(t().accent, 24.0, 255)
    } else if hovered {
        t().selected
    } else {
        Color::TRANSPARENT
    };
    crate::view::widgets::press::Pressable::new(
        "search.toggle.filters",
        tr("editor_files.search.toggle_filters"),
    )
    .rest(fill)
    .focusable(true)
    .build(
        row()
            .checked(active || has_filters)
            .size(Size::Fixed(width), Size::Fixed(TOGGLE_H))
            .border(
                if active {
                    over(t().ring, inspector_surface())
                } else {
                    Color::TRANSPARENT
                },
                1.0,
            )
            .radius(RADIUS_SM)
            .center()
            .child(El::icon(
                LIST_FILTER_ICON,
                ICON_MD,
                if active { fg_text() } else { muted() },
            )),
        |s: &mut State| s.search_toggle_filters(),
    )
}

fn toggles_row(state: &State, width: f32) -> El {
    let panel = state.search();
    let replace_w = 70.0;
    let chip_w = ((width - replace_w - TOGGLE_H - 20.0) / 4.0).clamp(30.0, 46.0);
    let mut row_el = row()
        .size(Size::Fixed(width), Size::Fixed(TOGGLE_H))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(match_toggle(
            state,
            "search.toggle.structural",
            "{}",
            &tr("editor_files.search.structural"),
            panel.structural,
            chip_w,
            |s: &mut State| s.search_toggle_structural(),
        ));
    // Case, whole word and regular expression are text matching; a code pattern has none.
    if !panel.structural {
        row_el = row_el
            .child(match_toggle(
                state,
                "search.toggle.case",
                "Aa",
                &tr("inspector.search.match_case"),
                panel.case_sensitive,
                chip_w,
                |s: &mut State| s.search_toggle_case(),
            ))
            .child(match_toggle(
                state,
                "search.toggle.word",
                "ab",
                &tr("inspector.search.match_whole_word"),
                panel.whole_word,
                chip_w,
                |s: &mut State| s.search_toggle_word(),
            ))
            .child(match_toggle(
                state,
                "search.toggle.regex",
                ".*",
                &tr("inspector.search.use_regex"),
                panel.use_regex,
                chip_w,
                |s: &mut State| s.search_toggle_regex(),
            ));
    }
    row_el = row_el
        .child(filter_toggle(state, TOGGLE_H))
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(pill(
            state,
            "search.toggle.replace",
            &tr("inspector.search.replace"),
            &tr("inspector.search.toggle_replace"),
            panel.replace_open,
            replace_w,
            |s: &mut State| s.search_toggle_replace(),
        ));
    row_el
}

fn match_toggle(
    state: &State,
    key: &str,
    text: &str,
    label: &str,
    active: bool,
    width: f32,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    let fill = if active {
        mix_alpha(t().accent, 24.0, 255)
    } else if hovered {
        t().selected
    } else {
        Color::TRANSPARENT
    };
    crate::view::widgets::press::Pressable::new(key, label)
        .rest(fill)
        .focusable(true)
        .build(
            row()
                .checked(active)
                .size(Size::Fixed(width), Size::Fixed(TOGGLE_H))
                .border(
                    if active {
                        over(t().ring, inspector_surface())
                    } else {
                        over(t().border_raised, inspector_surface())
                    },
                    1.0,
                )
                .radius(RADIUS_SM)
                .center()
                .child(
                    El::mono(
                        text.to_owned(),
                        FS_CAPTION,
                        if active { fg_text() } else { muted() },
                    )
                    .size(
                        Size::Fixed(mono_width(text, FS_CAPTION) + 2.0),
                        Size::Fixed(LINE_H_SMALL),
                    ),
                ),
            press,
        )
}

fn pill(
    state: &State,
    key: &str,
    text: &str,
    label: &str,
    active: bool,
    width: f32,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    let shown = fit_text(text, FS_CAPTION, (width - 16.0).max(12.0), true);
    crate::view::widgets::press::Pressable::new(key, label)
        .frame(crate::view::widgets::badge_pill_sized(
            &shown,
            FS_CAPTION,
            true,
            if active { fg_text() } else { muted() },
            if active {
                mix_alpha(t().accent, 20.0, 255)
            } else if hovered {
                t().selected
            } else {
                Color::TRANSPARENT
            },
            Some((over(t().border_raised, inspector_surface()), 1.0)),
            8.0,
            TOGGLE_H,
            RADIUS_SM,
            width,
            None,
        ))
        .checked(active)
        .focusable(true)
        .on_press(press)
}

fn summary_row(state: &State, width: f32) -> El {
    let panel = state.search();
    let summary = panel.summary_line();
    let color = match &panel.phase {
        SearchPhase::Error(_) => t().danger,
        _ if panel.truncated() => t().warning,
        _ => muted(),
    };
    let action_w = if panel.is_running() {
        52.0
    } else if !panel.query().is_empty() {
        40.0
    } else {
        0.0
    };
    let mut line = row()
        .size(Size::Fixed(width), Size::Fixed(SUMMARY_H))
        .align(Align::Center)
        .gap(SPACE_XS);
    line = line.child(
        El::text(
            fit_text(
                &summary,
                FS_CAPTION,
                (width - action_w - 4.0).max(40.0),
                false,
            ),
            FS_CAPTION,
            color,
        )
        .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
    );
    if panel.is_running() {
        line = line.child(
            crate::view::widgets::press::Pressable::new(
                "search.cancel",
                tr("inspector.search.cancel_search"),
            )
            .focusable(true)
            .build(
                row()
                    .size(Size::Fixed(52.0), Size::Fixed(SUMMARY_H))
                    .radius(RADIUS_SM)
                    .center()
                    .child(
                        El::text(tr("inspector.search.cancel"), FS_CAPTION, muted())
                            .medium()
                            .fit_content(),
                    ),
                |s: &mut State| s.search_cancel(),
            ),
        );
    } else if !panel.query().is_empty() {
        let clear = tr("inspector.search.clear");
        let clear_w = (text_width_px(&clear, FS_CAPTION, true) + 16.0).max(40.0);
        line = line.child(
            crate::view::widgets::press::Pressable::new(
                "search.clear",
                tr("inspector.search.clear_search"),
            )
            .focusable(true)
            .build(
                row()
                    .size(Size::Fixed(clear_w), Size::Fixed(SUMMARY_H))
                    .radius(RADIUS_SM)
                    .center()
                    .child(El::text(clear, FS_CAPTION, muted()).medium().fit_content()),
                |s: &mut State| s.search_clear(),
            )
            .hover_wash(state),
        );
    }
    line
}

fn replace_row(state: &State, width: f32) -> El {
    let panel = state.search();
    let chip_w = |text: &str, least: f32| (text_width_px(text, FS_CAPTION, true) + 18.0).max(least);
    let undo_w = if panel.checkpoint_available() {
        chip_w(&tr("inspector.search.undo"), 46.0)
    } else {
        0.0
    };
    let preview_w = chip_w(&tr("inspector.search.preview"), 54.0);
    let all_w = chip_w(&tr("inspector.search.replace_all"), 78.0);
    let gap = 4.0;
    let count = panel.match_count();
    let mut line = row()
        .size(Size::Fixed(width), Size::Fixed(TOGGLE_H))
        .gap(gap)
        .align(Align::Center)
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)));
    line = line.child(pill(
        state,
        "search.preview",
        &tr("inspector.search.preview"),
        &tr("inspector.search.preview_replacements"),
        panel.preview,
        preview_w,
        |s: &mut State| s.search_toggle_preview(),
    ));
    let replace_all = fit_text(
        &tr("inspector.search.replace_all"),
        FS_CAPTION,
        (all_w - 16.0).max(12.0),
        true,
    );
    line = line.child(
        crate::view::widgets::press::Pressable::new(
            "search.replace.all",
            tr("inspector.search.replace_all_matches"),
        )
        .frame(crate::view::widgets::badge_pill_sized(
            &replace_all,
            FS_CAPTION,
            true,
            if count > 0 { t().on_accent } else { dim() },
            if count > 0 { t().accent } else { t().selected },
            None,
            8.0,
            TOGGLE_H,
            RADIUS_SM,
            all_w,
            None,
        ))
        .hover_wash(state)
        .focusable(true)
        .on_press(|s: &mut State| s.search_apply_all()),
    );
    if panel.checkpoint_available() {
        line = line.child(pill(
            state,
            "search.undo",
            &tr("inspector.search.undo"),
            &tr("inspector.search.undo_replacements"),
            false,
            undo_w,
            |s: &mut State| s.search_undo_replace(),
        ));
    }
    line
}

fn result_list(state: &State, width: f32, height: f32) -> El {
    let rows = state.search_rows();
    let panel = state.search();
    let preview_on = panel.preview && panel.replace_open;
    let total = 8.0 + state.search_content_height();
    state.report_search_extent(total, height);
    let scroll = panel.scroll().clamp(0.0, (total - height).max(0.0));
    let mut list = col().size(Size::Fixed(width), Size::Fixed(height)).clip();
    // A bad pattern is already explained under the field.
    if rows.is_empty() && panel.pattern_invalid() {
        return list;
    }
    if rows.is_empty() {
        let message = match &panel.phase {
            SearchPhase::Running => tr("inspector.search.searching"),
            SearchPhase::Error(error) => {
                tr_args("inspector.search.failed", &[("error", Arg::Str(error))])
            }
            SearchPhase::Cancelled => tr("inspector.search.cancelled"),
            SearchPhase::Done => tr("inspector.search.no_matches"),
            SearchPhase::Idle => tr("inspector.search.idle"),
        };
        let color = if matches!(panel.phase, SearchPhase::Error(_)) {
            t().danger
        } else {
            muted()
        };
        return list.child(
            El::text(
                fit_text(&message, FS_CAPTION, (width - 16.0).max(40.0), false),
                FS_CAPTION,
                color,
            )
            .size(Size::Fixed(width - 16.0), Size::Fixed(LINE_H_BODY))
            .absolute(8.0, 10.0),
        );
    }
    let mut y = 4.0_f32;
    for item in &rows {
        let h = match item {
            SearchRow::File { .. } => FILE_ROW_H,
            SearchRow::Match { m, .. } => {
                MATCH_ROW_H
                    + if preview_on && state.search_preview_for(m).is_some() {
                        PREVIEW_ROW_H
                    } else {
                        0.0
                    }
            }
        };
        if y + h > scroll && y < scroll + height {
            let el = match item {
                SearchRow::File {
                    path,
                    count,
                    collapsed,
                } => file_row(state, path, *count, *collapsed, width),
                SearchRow::Match { path, m } => {
                    let preview = if preview_on {
                        state.search_preview_for(m)
                    } else {
                        None
                    };
                    match_row(
                        state,
                        path,
                        m.line,
                        m.column,
                        &m.line_content,
                        m.display_column,
                        m.display_length,
                        preview,
                        width,
                        h,
                    )
                }
            };
            list = list.child(el.absolute(0.0, y - scroll));
        }
        y += h;
    }
    if total > height {
        let track = (height - 16.0).max(1.0);
        let thumb = thumb_len(track, height, total);
        let travel = (total - height).max(1.0);
        list = list.child(scroll_thumb(
            ScrollThumb::Radix,
            width - 10.0,
            8.0,
            track,
            thumb,
            (track - thumb) * (scroll / travel),
        ));
    }
    list
}

fn file_row(state: &State, path: &str, count: usize, collapsed: bool, width: f32) -> El {
    let key = format!("search.file.{path}");
    let hovered = is_hovered(state, &key);
    let replace_open = state.search().replace_open;
    let action_w = if replace_open {
        SEARCH_ACTION_W_PX
    } else {
        0.0
    };
    let inner_w = (width - ROW_INSET - action_w).max(40.0);
    let count_text = count.to_string();
    let count_w = text_width_px(&count_text, FS_CAPTION, false) + 2.0;
    let name = fit_middle(
        path,
        FS_SMALL,
        (inner_w - count_w - SEARCH_ACTION_W_PX).max(30.0),
        false,
    );
    let name_w = text_width_px_weight(&name, FS_SMALL, lumen_framework::FontWeight::Medium);
    let path_text = path.to_string();
    let toggle = crate::view::widgets::press::Pressable::new(key, path)
        .rest(if hovered {
            t().fill
        } else {
            Color::TRANSPARENT
        })
        .focusable(true)
        .build(
            row()
                .checked(!collapsed)
                .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_COMPACT))
                .radius(RADIUS_SM)
                .padding(edges(SPACE_XS, 0.0, SPACE_XS, 0.0))
                .gap(SPACE_XS)
                .align(Align::Center)
                .child(
                    row()
                        .size(
                            Size::Fixed(SEARCH_TOGGLE_ICON_W_PX),
                            Size::Fixed(LINE_H_SMALL),
                        )
                        .center()
                        .child(crate::view::widgets::disclosure_chevron(
                            format!("search.file.chev.{path}"),
                            !collapsed,
                            ICON_SM,
                            muted(),
                        )),
                )
                .child(
                    El::text(name, FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Fixed(name_w), Size::Fixed(LINE_H_SMALL)),
                )
                .child(
                    El::text(count_text, FS_CAPTION, muted())
                        .size(Size::Fixed(count_w), Size::Fixed(LINE_H_SMALL)),
                ),
            move |s: &mut State| s.search_toggle_file(&path_text),
        );
    let mut row_el = row()
        .size(Size::Fixed(width), Size::Fixed(FILE_ROW_H))
        .padding(edges(ROW_INSET, 0.0, SPACE_2XS, 0.0))
        .align(Align::Center)
        .gap(SPACE_2XS)
        .child(toggle);
    if replace_open {
        let target = path.to_string();
        row_el = row_el.child(
            crate::view::widgets::press::Pressable::new(
                format!("search.replace.file.{path}"),
                tr("inspector.search.replace_in_file"),
            )
            .focusable(true)
            .build(
                row()
                    .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                    .radius(RADIUS_SM)
                    .center()
                    .child(
                        El::text("↔", FS_SMALL, muted())
                            .size(Size::Fixed(16.0), Size::Fixed(LINE_H_SMALL)),
                    ),
                move |s: &mut State| s.search_apply_file(&target),
            )
            .hover_wash(state),
        );
    }
    row_el
}

#[expect(
    clippy::too_many_arguments,
    reason = "one row needs the match's line, column and preview"
)]
fn match_row(
    state: &State,
    path: &str,
    line: u32,
    column: u32,
    line_content: &str,
    display_column: u32,
    display_length: u32,
    preview: Option<String>,
    width: f32,
    height: f32,
) -> El {
    let key = format!("search.match.{path}:{line}:{column}");
    let hovered = is_hovered(state, &key);
    let active = state.search_is_active(path, line, column);
    let replace_open = state.search().replace_open;
    let action_w = if replace_open {
        SEARCH_ACTION_W_PX
    } else {
        0.0
    };
    let content_w = (width - ROW_INSET - 34.0 - action_w - 10.0).max(40.0);
    let line_text = format!("{line}");
    let line_w = SEARCH_LINE_NO_W_PX;
    let open_path = path.to_string();
    let label = format!("{path}:{line}");
    let mut match_line = row()
        .size(Size::Fixed(width - ROW_INSET), Size::Fixed(MATCH_ROW_H))
        .padding(edges(SPACE_XS, 0.0, SPACE_2XS, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(
            El::mono(line_text, FS_CAPTION, dim())
                .size(Size::Fixed(line_w), Size::Fixed(LINE_H_SMALL)),
        )
        .child(highlighted_line(
            line_content.trim_start(),
            display_column.saturating_sub(indent_of(line_content)),
            display_length,
            content_w,
        ));
    if replace_open {
        let replace_path = path.to_string();
        match_line = match_line.child(
            crate::view::widgets::press::Pressable::new(
                format!("search.replace.match.{path}:{line}:{column}"),
                tr("inspector.search.replace_match"),
            )
            .focusable(true)
            .build(
                row()
                    .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                    .radius(RADIUS_SM)
                    .center()
                    .child(
                        El::text("↔", FS_SMALL, muted())
                            .size(Size::Fixed(16.0), Size::Fixed(LINE_H_SMALL)),
                    ),
                move |s: &mut State| {
                    s.search_apply_match(&replace_path, line, column);
                },
            )
            .hover_wash(state),
        );
    }
    let mut body = col()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(if active {
            t().selected
        } else if hovered {
            t().fill
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_SM)
        .on_press(move |s: &mut State| s.search_open_match(&open_path, line, column))
        .child(match_line);
    if let Some(preview) = preview {
        body = body.child(preview_line(
            line_content,
            &preview,
            display_column,
            display_length,
            content_w,
            width,
        ));
    }
    body
}

/// Leading white space of a result line, in chars; result rows drop it.
fn indent_of(content: &str) -> u32 {
    u32::try_from(content.chars().take_while(|c| c.is_whitespace()).count()).unwrap_or(u32::MAX)
}

/// The replaced line, under the matched one: the arrow sits in the line number column, the text
/// starts where the code starts.
fn preview_line(
    original: &str,
    preview: &str,
    column: u32,
    length: u32,
    content_w: f32,
    width: f32,
) -> El {
    let arrow = tr_args(
        "inspector.search.preview_arrow",
        &[("preview", Arg::Str(""))],
    );
    let new = preview.trim_start();
    let (start, changed) = replaced_stretch(original, preview, column, length);
    row()
        .size(Size::Fixed(width - ROW_INSET), Size::Fixed(PREVIEW_ROW_H))
        .padding(edges(SPACE_XS, 0.0, SPACE_2XS, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(
            El::mono(arrow.trim().to_owned(), FS_CAPTION, dim())
                .size(Size::Fixed(SEARCH_LINE_NO_W_PX), Size::Fixed(LINE_H_SMALL)),
        )
        .child(highlighted_line(new, start, changed, content_w))
}

/// Where the replacement sits in the trimmed preview line, as a char column and length: it starts
/// where the match did and takes what the rest of the line leaves.
fn replaced_stretch(original: &str, preview: &str, column: u32, length: u32) -> (u32, u32) {
    let chars = |text: &str| u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
    let changed = (chars(preview) + length).saturating_sub(chars(original));
    (column.saturating_sub(indent_of(original)), changed)
}

/// Split the match line into before / match / after segments at the match's char column and length.
fn highlighted_line(content: &str, column: u32, length: u32, max_w: f32) -> El {
    let byte_at = |index: usize| {
        content
            .char_indices()
            .nth(index)
            .map_or(content.len(), |(at, _)| at)
    };
    let start = column.saturating_sub(1) as usize;
    let start_byte = byte_at(start);
    let end_byte = byte_at(start.saturating_add(length as usize));
    let before = content[..start_byte].to_owned();
    let hit = content[start_byte..end_byte].to_owned();
    let after = content[end_byte..].to_owned();
    let mut row_el = row()
        .size(Size::Fixed(max_w), Size::Fixed(LINE_H_SMALL))
        .clip()
        .align(Align::Center)
        .gap(0.0);
    // The three segments share the row: each takes what is left, the cut one ends in `…`.
    let mut left = max_w;
    // A segment needs room for one character; a sliver would spill over the row.
    let glyph = mono_width("0", FS_SMALL).ceil() + 1.0;
    fn segment(text: String, left: &mut f32) -> (String, f32) {
        let shown = fit_mono_head(&text, FS_SMALL, (*left - 1.0).max(0.0));
        let w = (mono_width(&shown, FS_SMALL).ceil() + 1.0).min((*left).max(0.0));
        *left -= w;
        (shown, w)
    }
    if !before.is_empty() && left >= glyph {
        let (shown, w) = segment(before, &mut left);
        row_el = row_el.child(
            El::mono(shown, FS_SMALL, fg_text()).size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL)),
        );
    }
    if !hit.is_empty() && left >= glyph {
        let (shown, w) = segment(hit, &mut left);
        row_el = row_el.child(
            row()
                .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL))
                .fill(mix_alpha(t().warning, 42.0, 255))
                .radius(RADIUS_XS)
                .align(Align::Center)
                .child(
                    El::mono(shown, FS_SMALL, fg_text())
                        .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    }
    if !after.is_empty() && left >= glyph {
        let (shown, w) = segment(after, &mut left);
        row_el = row_el.child(
            El::mono(shown, FS_SMALL, fg_text()).size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL)),
        );
    }
    row_el
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The replacement shares its end with the match: all of it is marked, not only what differs.
    #[test]
    fn the_preview_marks_the_whole_replacement() {
        let old = "    let delay = retry_delay(attempt);";
        let new = "    let delay = backoff_delay(attempt);";
        assert_eq!(replaced_stretch(old, new, 17, 11), (13, 13));
    }
}
