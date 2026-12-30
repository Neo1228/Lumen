//! The read and edit code rows of the viewer, with gutter, diagnostics and scroll marks.

use super::*;
use crate::theme_tokens::SPACE_XL_PLUS;
use crate::view::theme::{SPACE_LG, SPACE_MD, SPACE_SM, TARGET_MIN, code_line_h};

/// Most scrollbar markers drawn for one file (search hits and diagnostics).
pub(super) const MAX_SCROLL_MARKS: usize = 200;

/// The gutter dot of a breakpoint: filled for a plain one, a smaller inner dot when it has a
/// condition or hit count, a ring for a log point, a faint ring while the adapter has not placed it.
/// A source line is document text, not a control: a click on it is dispatched by its key.
fn text_line(row: El, key: String, line_index: usize) -> El {
    row.key(key).role("paragraph").label(tr_args(
        "inspector.tabs.line",
        &[("n", Arg::Usize(line_index + 1))],
    ))
}

/// The fold control of a line: a full pointer target that overlaps the gutter.
fn fold_chevron(line_index: usize, glyph: &'static str, label: String, row_h: f32) -> El {
    crate::view::widgets::press::Pressable::new(format!("fold.{line_index}"), label).build(
        row()
            .size(Size::Fixed(TARGET_MIN), Size::Fixed(TARGET_MIN))
            .absolute(0.0, ((row_h - TARGET_MIN) * 0.5).floor())
            .align(Align::Center)
            .child(
                El::text(glyph, FS_TINY, muted())
                    .size(Size::Fixed(12.0), Size::Fixed(LINE_H_SMALL)),
            ),
        move |s: &mut State| s.toggle_fold(line_index),
    )
}

pub(super) fn breakpoint_marker(mark: crate::state::BpMark, row_h: f32) -> El {
    use crate::state::BpMark;
    let dot = row()
        .size(Size::Fixed(8.0), Size::Fixed(8.0))
        .radius(RADIUS_XS)
        .absolute(32.0, ((row_h - 8.0) * 0.5).floor());
    match mark {
        BpMark::Plain => dot.fill(t().destructive),
        BpMark::Conditional => dot.fill(t().destructive).border(t().warning_text, 1.5),
        BpMark::Log => dot.border(t().destructive, 1.5),
        BpMark::Unverified => dot.border(muted(), 1.0),
    }
}

/// Height of the Debug panel while it is open.
pub(super) fn debug_height(state: &State) -> f32 {
    if state.debug_panel_open() {
        DEBUG_PANEL_H
    } else {
        0.0
    }
}

/// What decides a source line's tint.
#[derive(Clone, Copy)]
pub(super) struct LineFlags {
    pub(super) has_match: bool,
    pub(super) current_match: bool,
    pub(super) selected_line: bool,
    pub(super) diff_line: bool,
}

/// The row shell of one source line: search-match, selected-line and diff tints.
pub(super) fn viewer_line_row(flags: LineFlags, line: &str, row_h: f32) -> El {
    let LineFlags {
        has_match,
        current_match,
        selected_line,
        diff_line,
    } = flags;
    let line_row = row()
        .size(Size::Grow(1.0), Size::Fixed(row_h))
        .radius(RADIUS_XS)
        .padding(Edges::xy(SPACE_LG, 0.0))
        .gap(0.0)
        .align(Align::Center);
    if current_match {
        line_row
            .fill(fg_u8(ALPHA_PRESSED))
            .border(fg_u8(ALPHA_FADED), 1.0)
    } else if has_match || selected_line {
        line_row.fill(fg_u8(ALPHA_SOFT))
    } else if diff_line && line.starts_with('+') && !line.starts_with("+++") {
        line_row.fill(t().diff_added_background)
    } else if diff_line && line.starts_with('-') && !line.starts_with("---") {
        line_row.fill(t().diff_removed_background)
    } else if diff_line && line.starts_with("@@") {
        line_row.fill(crate::theme_tokens::mix_alpha(t().callout_note, 12.0, 255))
    } else {
        line_row
    }
}

/// The indent guide lines of one source line.
pub(super) fn with_indent_guides(
    mut line_row: El,
    lines: &[String],
    line_index: usize,
    unit: usize,
    font_size: f32,
    row_h: f32,
) -> El {
    let line = lines.get(line_index).map_or("", String::as_str);
    for col in crate::state::indent_guides(lines, line_index, unit) {
        // A blank line has no text to measure: space widths stand in.
        let mut upto: String = line.chars().take(col).collect();
        let short = col - upto.chars().count();
        upto.extend(std::iter::repeat_n(' ', short));
        line_row = line_row.child(
            row()
                .size(Size::Fixed(1.0), Size::Fixed(row_h))
                .fill(divider())
                .absolute(40.0 + mono_width(&upto, font_size), 0.0),
        );
    }
    line_row
}

/// The dot in front of a line with a diagnostic.
pub(super) fn with_gutter_dot(
    line_row: El,
    decor: &crate::state::EditorDecor,
    line_index: usize,
    row_h: f32,
) -> El {
    let Some((_, severity)) = decor.gutter.iter().find(|(line, _)| *line == line_index) else {
        return line_row;
    };
    line_row.child(
        row()
            .size(Size::Fixed(6.0), Size::Fixed(6.0))
            .radius(RADIUS_CHIP)
            .fill(severity_color(*severity))
            .absolute(0.0, ((row_h - 6.0) * 0.5).floor()),
    )
}

/// The line number in the gutter column.
pub(super) fn gutter_number(number: String) -> El {
    El::mono(number, FS_CAPTION, dim()).size(Size::Fixed(40.0), Size::Fixed(LINE_H_SMALL))
}

/// Source view: numbered, wrapped, syntax-tinted rows for the visible window only.
pub(in crate::view::inspector) fn viewer_code_body(state: &State, width: f32, body_h: f32) -> El {
    let Some(viewer) = state.inspector().viewer else {
        return col().size(Size::Grow(1.0), Size::Fixed(body_h));
    };
    let lang = file_lang(&viewer.path);
    // The minimap takes the right edge; everything else lays out in what is left.
    let minimap_w = if state.minimap_visible(width) {
        super::super::viewer_minimap::MINIMAP_W
    } else {
        0.0
    };
    let width = width - minimap_w;
    let prefs = state.settings_ui().prefs();
    let font_size = prefs.editor_font_size();
    let row_h = prefs.editor_row_height(font_size);
    let text_h = code_line_h(font_size, row_h);
    let code_type = |mut el: El| {
        let mut el2 = el.ligatures(prefs.editor_ligatures_enabled()).weight(
            lumen_framework::FontWeight::from_value(prefs.editor_font_weight()),
        );
        if let Some(family) = prefs.editor_font_family() {
            el2 = el2.font_family(family);
        }
        el = el2;
        el
    };
    let wrap = prefs.word_wrap();
    let max_chars = if wrap {
        let measured = (((width - 24.0 - 40.0) / (font_size * 0.605)).max(16.0)) as usize;
        // Keep the default 13px width on the shared helper's exact integer boundary.
        if (font_size - 13.0).abs() < 0.01 {
            max_chars_for(width)
        } else {
            measured
        }
    } else {
        1_000_000
    };
    let editing = state.inspector().edit_mode && state.inspector().editor.is_some();
    let folds: std::collections::HashMap<usize, usize> = state.editor_folds().into_iter().collect();
    let fold_end = |line: usize| folds.get(&line).copied();
    // Lines that open an indentation block: a chevron in the gutter folds or unfolds them.
    let foldable: Vec<usize> = state
        .editor_fold_ranges()
        .into_iter()
        .map(|(first, _)| first)
        .collect();
    let marks = state.editor_marks();
    let (show_numbers, relative_numbers) = if editing {
        state.editor_number_mode()
    } else {
        (true, false)
    };
    // A buffer ending in a line break has one more (empty) row for the caret to sit on.
    let extra_row = editing
        && state
            .inspector()
            .editor
            .is_some_and(|editor| editor.text.is_empty() || editor.text.ends_with('\n'));
    let view_h = (body_h - 16.0).max(40.0);
    let show_footer = viewer.truncated;
    // Row counts come from the cached index: building a frame never walks the whole file.
    let total_rows = state.viewer_total_rows(max_chars, extra_row);
    let footer_h = if show_footer { 28.0 } else { 0.0 };
    let total_h = total_rows as f32 * row_h + footer_h;
    state.report_viewer_extent(&viewer.path, total_h, view_h);
    let max_scroll = (total_h - view_h).max(0.0);
    let scroll_top = state.scroll().viewer_scroll.clamp(0.0, max_scroll);
    let sticky_symbol = state.viewer_sticky_symbol();
    let window_h = (view_h - if sticky_symbol.is_some() { row_h } else { 0.0 }).max(row_h);
    let mut children: Vec<El> = Vec::new();
    let breakpoint_marks: Vec<(usize, crate::state::BpMark)> = if editing {
        state.editor_breakpoint_marks()
    } else {
        Vec::new()
    };
    let stopped_line = if editing {
        state.editor_debug_line()
    } else {
        None
    };
    let mut caret_anchor: Option<(f32, f32)> = None;
    let mut text = EditorText::default();
    if viewer.lines.is_empty() && !extra_row {
        children.push(
            El::text(tr("inspector.viewer.empty_file"), FS_LABEL, muted())
                .size(Size::Grow(1.0), Size::Fixed(26.0))
                .padding(Edges::xy(SPACE_XL_PLUS, 0.0)),
        );
    } else {
        let first_visible = (scroll_top / row_h).ceil().max(0.0) as usize;
        let last_visible = (((scroll_top + window_h) / row_h).floor().max(0.0) as usize)
            .min(total_rows.saturating_sub(1));
        if let Some(sticky) = sticky_symbol.as_ref() {
            children.push(
                row()
                    .key("viewer.sticky")
                    .role("status")
                    .label(tr_args(
                        "inspector.viewer.enclosing",
                        &[
                            ("kind", Arg::Str(sticky.kind.label())),
                            ("name", Arg::Str(&sticky.name)),
                        ],
                    ))
                    .size(Size::Grow(1.0), Size::Fixed(row_h))
                    .fill(sidebar_surface())
                    .border(divider(), 1.0)
                    .radius(RADIUS_XS)
                    .padding(Edges::xy(SPACE_LG, 0.0))
                    .gap(SPACE_SM)
                    .align(Align::Center)
                    .child(
                        El::mono(sticky.kind.glyph(), FS_CAPTION, accent())
                            .size(Size::Fixed(16.0), Size::Fixed(LINE_H_SMALL)),
                    )
                    .child(
                        El::mono(shorten(&sticky.name, 36), FS_SMALL, fg_text())
                            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                    )
                    .child(
                        El::mono(
                            tr_args(
                                "inspector.viewer.line_n",
                                &[("n", Arg::Usize(sticky.line + 1))],
                            ),
                            FS_TINY,
                            muted(),
                        )
                        .size(Size::Fixed(52.0), Size::Fixed(LINE_H_SMALL)),
                    ),
            );
        }
        let line_at = |index: usize| viewer.lines.get(index).map_or("", String::as_str);
        let line_total = viewer.lines.len() + usize::from(extra_row);
        // The lines on screen as (line, wrapped rows, first row), found from the row index.
        let mut visible: Vec<(usize, usize, usize)> = Vec::new();
        let (mut line_index, mut row_index) = state.viewer_line_at_row(first_visible);
        let mut scratch = Vec::new();
        while line_index < line_total && row_index <= last_visible {
            if let Some(last) = fold_end(line_index) {
                visible.push((line_index, 1, row_index));
                row_index += 1;
                line_index = last + 1;
                continue;
            }
            let count = if wrap {
                wrap_code_line_count_with(line_at(line_index), max_chars, &mut scratch).max(1)
            } else {
                1
            };
            visible.push((line_index, count, row_index));
            row_index += count;
            line_index += 1;
        }
        // Lines on screen, for the decorations the editor draws on them.
        let decor = match (editing, visible.first(), visible.last()) {
            (true, Some(first), Some(last)) => state.editor_decor(first.0..last.0 + 1),
            (true, _, _) => state.editor_decor(0..1),
            _ => Default::default(),
        };
        let syntax = crate::state::Syntax::of(&viewer.path);
        let guide_unit = crate::state::indent_unit(&viewer.lines);
        // Comments and strings opened above the window: scanned once, forward only.
        let mut carry = crate::state::Carry::default();
        let mut scanned = 0usize;
        for (line_index, _count, row_index) in visible {
            let line = line_at(line_index);
            while scanned < line_index {
                carry = syntax.advance(carry, line_at(scanned));
                scanned += 1;
            }
            let mut chunk_carry = carry;
            if let Some(last) = fold_end(line_index) {
                if row_index < first_visible || row_index > last_visible {
                    continue;
                }
                let placeholder = fold_placeholder(last - line_index + 1, line);
                let number = if show_numbers {
                    format!("{:>4}", line_index + 1)
                } else {
                    String::new()
                };
                let flags = LineFlags {
                    has_match: viewer.search_matches.contains(&line_index),
                    current_match: false,
                    selected_line: viewer.selected_line == Some(line_index),
                    diff_line: viewer.path.starts_with("git diff")
                        || viewer.path.starts_with("diff "),
                };
                let line_row = text_line(
                    viewer_line_row(flags, &placeholder, row_h),
                    format!("foldline.{line_index}"),
                    line_index,
                );
                let unfold = tr_args(
                    "a11y_i18n.plural.inspector.viewer.unfold_lines",
                    &[("n", Arg::Usize(last - line_index + 1))],
                );
                children.push(
                    line_row
                        .child(
                            El::mono(number, FS_CAPTION, dim())
                                .size(Size::Fixed(40.0), Size::Fixed(LINE_H_SMALL)),
                        )
                        .child(code_type(El::mono(placeholder, font_size, muted())))
                        .child(fold_chevron(line_index, "▸", unfold, row_h)),
                );
                continue;
            }
            let mut chunk_start = 0usize;
            let chunks = if wrap {
                wrap_code_line(line, max_chars)
            } else {
                vec![line.to_owned()]
            };
            let chunk_count = chunks.len();
            for (chunk_index, chunk) in chunks.into_iter().enumerate() {
                let chunk_chars = chunk.chars().count();
                let chunk_range = (chunk_start, chunk_start + chunk_chars);
                chunk_start += chunk_chars;
                let global_row = row_index + chunk_index;
                let row_carry = chunk_carry;
                chunk_carry = syntax.advance(chunk_carry, &chunk);
                if global_row < first_visible || global_row > last_visible {
                    continue;
                }
                let number = if chunk_index == 0 && show_numbers {
                    match (relative_numbers, marks.as_ref()) {
                        (true, Some(marks)) if marks.caret.0 != line_index => {
                            format!("{:>4}", marks.caret.0.abs_diff(line_index))
                        }
                        _ => format!("{:>4}", line_index + 1),
                    }
                } else {
                    String::new()
                };
                let flags = LineFlags {
                    has_match: viewer.search_matches.contains(&line_index),
                    current_match: viewer.search_matches.get(viewer.search_index)
                        == Some(&line_index),
                    selected_line: viewer.selected_line == Some(line_index),
                    diff_line: viewer.path.starts_with("git diff")
                        || viewer.path.starts_with("diff "),
                };
                let breakpoint_here = if editing && chunk_index == 0 {
                    breakpoint_marks
                        .iter()
                        .find(|(line, _)| *line == line_index)
                        .map(|(_, mark)| *mark)
                } else {
                    None
                };
                let stopped_here = stopped_line == Some(line_index);
                let mut line_row = viewer_line_row(flags, line, row_h);
                if stopped_here {
                    line_row = line_row.fill(t().warning_text.alpha(46));
                }
                if let Some(mark) = breakpoint_here {
                    line_row = line_row.child(breakpoint_marker(mark, row_h));
                }
                if chunk_index == 0 {
                    line_row = with_indent_guides(
                        line_row,
                        &viewer.lines,
                        line_index,
                        guide_unit,
                        font_size,
                        row_h,
                    );
                }
                if editing {
                    // Clicks place the caret: the key carries the row's line and character range.
                    let key = format!("edit.{line_index}.{}.{}", chunk_range.0, chunk_range.1);
                    let last = chunk_index + 1 == chunk_count;
                    // The code starts after the row's padding and the 40 px gutter.
                    let x = SPACE_LG + 40.0;
                    text.push(&key, line_index, chunk_range, &chunk, last, x);
                    line_row = text_line(line_row, key, line_index);
                } else if chunk_index == 0 {
                    let key = format!("viewline.{line_index}");
                    line_row = text_line(line_row, key, line_index);
                }
                let last_chunk = chunk_index + 1 == chunk_count;
                if let Some(marks) = marks.as_ref() {
                    line_row = editor_row_marks(
                        line_row,
                        RowGeom {
                            chunk: &chunk,
                            chunk_range,
                            last_chunk,
                            line_index,
                            line_chars: line.chars().count(),
                            font_size,
                        },
                        marks,
                        &decor,
                    );
                    if marks.caret.0 == line_index
                        && marks.caret.1 >= chunk_range.0
                        && (marks.caret.1 < chunk_range.1
                            || (last_chunk && marks.caret.1 <= chunk_range.1))
                    {
                        let upto: String =
                            chunk.chars().take(marks.caret.1 - chunk_range.0).collect();
                        let y = 8.0 + global_row as f32 * row_h - scroll_top + row_h;
                        caret_anchor = Some((50.0 + mono_width(&upto, font_size), y));
                    }
                }
                if chunk_index == 0 {
                    line_row = with_gutter_dot(line_row, &decor, line_index, row_h);
                }
                // Only the first wrapped row carries the line's gutter key: continuation rows
                // stay a plain spacer so one line never produces duplicate accessibility keys.
                let gutter = if chunk_index == 0 {
                    crate::view::widgets::press::Pressable::new(
                        format!("edit.gutter.{line_index}"),
                        tr_args(
                            "inspector.viewer.toggle_breakpoint",
                            &[("n", Arg::Usize(line_index + 1))],
                        ),
                    )
                    .frame(row().key(format!("edit.gutter.{line_index}")))
                    .on_press(move |s: &mut State| s.toggle_breakpoint(line_index))
                    .size(Size::Fixed(40.0), Size::Fixed(row_h))
                    .align(Align::Center)
                    .child(gutter_number(number))
                } else {
                    El::mono(String::new(), FS_CAPTION, dim())
                        .size(Size::Fixed(40.0), Size::Fixed(row_h))
                };
                // Inline blame: who last changed this line, after its text.
                if last_chunk && let Some(note) = state.inline_blame(line_index) {
                    let left = 46.0 + mono_width(&chunk, font_size) + 24.0;
                    let room = (width - left - 20.0).max(0.0);
                    if room >= 80.0 {
                        let shown = fit_text(&note, FS_CAPTION, room, false);
                        let shown_w = text_width_px(&shown, FS_CAPTION, false) + 1.0;
                        line_row = line_row.child(
                            El::text(shown, FS_CAPTION, dim())
                                .key(format!("viewer.blame.{line_index}"))
                                .absolute(left, (row_h - LINE_H_SMALL) * 0.5)
                                .size(Size::Fixed(shown_w), Size::Fixed(LINE_H_SMALL)),
                        );
                    }
                }
                let mut line_row = line_row.child(gutter).child(editor_line_code(
                    state,
                    editing,
                    line_index,
                    (&chunk, chunk_range, last_chunk),
                    (lang, row_carry),
                    font_size,
                    text_h,
                ));
                // Last, so its target wins over the gutter it overlaps.
                if chunk_index == 0
                    && foldable.contains(&line_index)
                    && !folds.iter().any(|(f, _)| *f == line_index)
                {
                    let label = tr_args(
                        "inspector.viewer.fold_line",
                        &[("n", Arg::Usize(line_index + 1))],
                    );
                    line_row = line_row.child(fold_chevron(line_index, "▾", label, row_h));
                }
                children.push(line_row);
            }
        }
    }
    if show_footer && scroll_top + view_h >= total_rows as f32 * row_h - 0.5 {
        let message = if viewer.is_binary {
            tr_args(
                "inspector.viewer.preview_truncated_hex",
                &[("size", Arg::Str(&format_bytes(viewer.size)))],
            )
        } else {
            tr_args(
                "a11y_i18n.plural.inspector.viewer.preview_truncated_lines",
                &[
                    ("lines", Arg::Str(&viewer.lines.len().to_string())),
                    ("size", Arg::Str(&format_bytes(viewer.size))),
                ],
            )
        };
        children.push(
            El::text(
                fit_text(&message, FS_CAPTION, (width - 28.0).max(80.0), false),
                FS_CAPTION,
                muted(),
            )
            .size(Size::Grow(1.0), Size::Fixed(28.0))
            .padding(Edges::xy(SPACE_XL_PLUS, 0.0)),
        );
    }
    let mut overlays: Vec<El> = Vec::new();
    // Scrollbar markers in the same 12px lane: search hits and diagnostics, without a minimap.
    let mark_y = |line: usize| -> f32 {
        if total_rows == 0 {
            return 8.0;
        }
        let row = state
            .viewer_row_for_line(line)
            .min(total_rows.saturating_sub(1));
        8.0 + (view_h - 4.0) * (row as f32 / total_rows as f32)
    };
    let marks_at = marks;
    let mut marks: Vec<(f32, Color, String)> = Vec::new();
    let current_match = viewer.search_matches.get(viewer.search_index).copied();
    if !viewer.search_matches.is_empty() {
        let stride = (viewer.search_matches.len() / MAX_SCROLL_MARKS).max(1);
        for (index, line) in viewer.search_matches.iter().enumerate() {
            if index % stride != 0 && current_match != Some(*line) {
                continue;
            }
            let color = if current_match == Some(*line) {
                t().warning_text
            } else {
                yellow()
            };
            marks.push((mark_y(*line), color, format!("viewer.mark.search.{index}")));
        }
    }
    for diag in state.diagnostics_for(&viewer.path) {
        let line = (diag.line as usize).saturating_sub(1);
        let color = match diag.severity.as_str() {
            "error" => red(),
            "warning" => t().warning_text,
            _ => accent(),
        };
        marks.push((
            mark_y(line),
            color,
            format!("viewer.mark.diag.{}", diag.line),
        ));
        if marks.len() >= MAX_SCROLL_MARKS * 2 {
            break;
        }
    }
    for (y, color, key) in marks {
        overlays.push(
            row()
                .key(key)
                .size(Size::Fixed(3.0), Size::Fixed(3.0))
                .radius(RADIUS_XXS)
                .fill(color)
                .absolute(width + minimap_w - 10.5, y),
        );
    }
    if minimap_w > 0.0 {
        let first_row = (scroll_top / row_h).floor().max(0.0) as usize;
        let visible_rows = (view_h / row_h).ceil() as usize;
        overlays.push(super::super::viewer_minimap::minimap_overlay(
            state,
            &viewer.lines,
            (width, 8.0),
            view_h,
            (first_row, visible_rows, total_rows),
        ));
    }
    if max_scroll > 0.0 {
        // Sleek thumb in the 12px lane at the right edge, over the row track (`py-2` body).
        let thumb_h = thumb_len(view_h, view_h, total_h);
        let thumb_y = (view_h - thumb_h) * (scroll_top / max_scroll);
        overlays.push(scroll_thumb(
            ScrollThumb::Sleek,
            // At the pane's edge: a minimap must not split the text from its scrollbar.
            width + minimap_w - 12.0,
            8.0,
            view_h,
            thumb_h,
            thumb_y,
        ));
    }
    if let Some((x, y)) = caret_anchor {
        if let Some(view) = state.editor_lsp_menu() {
            overlays.push(lsp_menu_popup(&view, width, x, y));
        } else if let Some(view) = state.editor_completion() {
            overlays.push(completion_popup(&view, width, x, y));
        } else if let Some(signature) = state.editor_signature() {
            overlays.push(signature_popup(signature, width, x, y));
        } else if let Some(hover) = state.editor_hover() {
            overlays.push(hover_popup(hover, width, x, y));
        }
    }
    // The rows together are one text field while editing; reading, they scroll.
    let face = TextLines {
        font_size,
        mono: true,
        family: prefs.editor_font_family().map(Into::into),
        holds_caret: !state.terminal_has_focus(),
        ..TextLines::default()
    };
    let code_rows = text.field(viewer.path.as_str(), marks_at.as_ref(), face);
    if !wrap {
        let widest = viewer
            .lines
            .iter()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(0);
        let content_w = 50.0 + widest as f32 * mono_width("M", font_size);
        if content_w > width - 16.0 {
            let inner = code_rows(col())
                .size(Size::Fixed(content_w), Size::Fixed(body_h))
                .children(children);
            let scroller = col()
                .key("viewer.hscroll")
                .scroll_x()
                .scroll_content_width(content_w)
                .size(Size::Fixed(width), Size::Fixed(body_h))
                .clip()
                .child(inner);
            return col()
                .size(Size::Grow(1.0), Size::Fixed(body_h))
                .padding(edges(0.0, SPACE_MD, 0.0, SPACE_MD))
                .child(scroller)
                .children(overlays);
        }
    }
    // The rows are clipped to the body so a long file cannot paint under the footer (and, with
    // a minimap, stop at the code width); popups stay outside the clip.
    let rows = code_rows(col())
        .size(
            if minimap_w > 0.0 {
                Size::Fixed(width)
            } else {
                Size::Grow(1.0)
            },
            Size::Fixed((body_h - 16.0).max(0.0)),
        )
        .clip()
        .children(children);
    col()
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .padding(edges(0.0, SPACE_MD, 0.0, SPACE_MD))
        .child(rows)
        .children(overlays)
}
