//! The read and edit code rows of the viewer, with gutter, diagnostics and scroll marks.

use super::*;
use crate::theme_tokens::SPACE_LG;
use crate::view::theme::{
    ALPHA_FADED, ALPHA_PRESSED, ALPHA_SOFT, CONTROL_COMPACT, FS_CAPTION, FS_SMALL, LINE_H_SMALL,
    RADIUS_XS, SPACE_MD, TARGET_MIN, code_line_h, dim, edges, muted,
};

mod chrome;
use chrome::{caret_popup, scroll_marks, sticky_row, truncated_note, visible_lines, wrap_chars};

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
                El::text(glyph, FS_CAPTION, muted())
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
        BpMark::Plain => dot.fill(t().danger),
        BpMark::Conditional => dot.fill(t().danger).border(t().warning, 1.5),
        BpMark::Log => dot.border(t().danger, 1.5),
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
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(0.0)
        .align(Align::Center);
    if current_match {
        line_row
            .fill(fg_u8(ALPHA_PRESSED))
            .border(fg_u8(ALPHA_FADED), 1.0)
    } else if has_match || selected_line {
        line_row.fill(fg_u8(ALPHA_SOFT))
    } else if diff_line && line.starts_with('+') && !line.starts_with("+++") {
        line_row.fill(t().diff_added)
    } else if diff_line && line.starts_with('-') && !line.starts_with("---") {
        line_row.fill(t().diff_removed)
    } else if diff_line && line.starts_with("@@") {
        line_row.fill(crate::theme_tokens::mix_alpha(t().info, 12.0, 255))
    } else {
        line_row
    }
}

/// The indent guide lines of one source line.
pub(super) fn with_indent_guides(
    mut line_row: El,
    lines: &lumen_core::textlines::TextLines,
    line_index: usize,
    unit: usize,
    font_size: f32,
    row_h: f32,
) -> El {
    let line = lines.get(line_index).unwrap_or("");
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
            .radius(RADIUS_XS)
            .fill(severity_color(*severity))
            .absolute(0.0, ((row_h - 6.0) * 0.5).floor()),
    )
}

/// The line number in the gutter column.
pub(super) fn gutter_number(number: String) -> El {
    El::mono(number, FS_SMALL, dim()).size(Size::Fixed(40.0), Size::Fixed(LINE_H_SMALL))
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
    let wrap = prefs.word_wrap();
    let max_chars = if wrap {
        wrap_chars(width, font_size)
    } else {
        1_000_000
    };
    let editing = state.inspector().edit_mode && state.inspector().editor.is_some();
    let folds: std::collections::HashMap<usize, usize> = state.editor_folds().into_iter().collect();
    // Lines that open an indentation block: a chevron in the gutter folds or unfolds them.
    let foldable = state.editor_fold_ranges_shared();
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
            El::text(tr("inspector.viewer.empty_file"), FS_SMALL, muted())
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                .padding(Edges::xy(SPACE_LG, 0.0)),
        );
    } else {
        let first_visible = (scroll_top / row_h).ceil().max(0.0) as usize;
        let last_visible = (((scroll_top + window_h) / row_h).floor().max(0.0) as usize)
            .min(total_rows.saturating_sub(1));
        if let Some(sticky) = sticky_symbol.as_ref() {
            children.push(sticky_row(
                (sticky.kind.label(), sticky.kind.glyph()),
                (&sticky.name, sticky.line),
                row_h,
            ));
        }
        let line_at = |index: usize| viewer.lines.get(index).unwrap_or("");
        let visible = visible_lines(
            state,
            &viewer.lines,
            (wrap, max_chars, extra_row),
            (&folds, first_visible, last_visible),
        );
        // Lines on screen, for the decorations the editor draws on them.
        let decor = match (editing, visible.first(), visible.last()) {
            (true, Some(first), Some(last)) => state.editor_decor(first.0..last.0 + 1),
            (true, _, _) => state.editor_decor(0..1),
            _ => Default::default(),
        };
        let syntax = crate::state::Syntax::of(&viewer.path);
        let guide_unit = crate::state::indent_unit(&viewer.lines);
        let layer = EditorLayer {
            editing,
            show_numbers,
            relative_numbers,
            folds,
            foldable,
            marks,
            decor,
            breakpoints: breakpoint_marks,
            stopped_line,
            guide_unit,
        };
        let page = CodeRows {
            path: &viewer.path,
            lines: &viewer.lines,
            hits: &viewer.search_matches,
            search_index: viewer.search_index,
            selected_line: viewer.selected_line,
            lang,
            width,
            font_size,
            row_h,
            text_h,
            scroll_top,
        };
        // Comments and strings opened above the window: scanned once, forward only.
        let mut scanned = visible.first().map_or(0, |first| first.0);
        let mut carry = state.viewer_carry(syntax, &viewer.lines, scanned);
        for (line_index, _count, row_index) in visible {
            let line = line_at(line_index);
            while scanned < line_index {
                carry = syntax.advance(carry, line_at(scanned));
                scanned += 1;
            }
            let mut chunk_carry = carry;
            if let Some(&last) = layer.folds.get(&line_index) {
                if row_index >= first_visible && row_index <= last_visible {
                    children.push(fold_row(state, &page, &layer, line_index, last, line));
                }
                continue;
            }
            let (chunk_count, chunks) = line_chunks(
                line,
                wrap.then_some(max_chars),
                row_index,
                (first_visible, last_visible),
            );
            let line_chars = line.chars().count();
            for (chunk_index, chunk_start, chunk) in chunks {
                let chunk_range = (chunk_start, chunk_start + chunk.chars().count());
                let global_row = row_index + chunk_index;
                let row_carry = chunk_carry;
                chunk_carry = syntax.advance(chunk_carry, &chunk);
                if global_row < first_visible || global_row > last_visible {
                    continue;
                }
                if layer.editing {
                    let last = chunk_index + 1 == chunk_count;
                    text.push_code(line_index, chunk_range, &chunk, last);
                }
                let row = (chunk_index, chunk_count, chunk, chunk_range);
                if let Some(marks) = layer.marks.as_ref()
                    && let Some(at) = caret_point(
                        &page,
                        marks,
                        line_index,
                        (&row.2, chunk_range, chunk_index + 1 == chunk_count),
                        global_row,
                    )
                {
                    caret_anchor = Some(at);
                }
                children.push(code_row(
                    state,
                    &page,
                    &layer,
                    (line_index, line, line_chars),
                    row,
                    row_carry,
                ));
            }
        }
    }
    if show_footer && scroll_top + view_h >= total_rows as f32 * row_h - 0.5 {
        children.push(truncated_note(
            viewer.is_binary,
            viewer.lines.len(),
            viewer.size,
            width,
        ));
    }
    let mut overlays: Vec<El> = Vec::new();
    overlays.extend(scroll_marks(
        state,
        &viewer.path,
        (&viewer.search_matches, viewer.search_index),
        total_rows,
        (view_h, width + minimap_w - 10.5),
    ));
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
        // Thumb in the 12px lane at the right edge, over the row track (8px free above and below).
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
    if let Some(at) = caret_anchor {
        overlays.extend(caret_popup(state, width, at));
    }
    let code_rows = text.code_field(state, &viewer.path, font_size);
    if !wrap {
        let widest = state.viewer_widest_line(&viewer.lines);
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

/// The wrapped rows of `line` to draw, as `(row of the line, first column, text)`, and how many
/// rows the line has. A very long line builds only the rows on screen, and wraps even when
/// wrapping is off.
fn line_chunks(
    line: &str,
    max_chars: Option<usize>,
    row_index: usize,
    (first_visible, last_visible): (usize, usize),
) -> (usize, Vec<(usize, usize, String)>) {
    if is_long_line(line) {
        let max_chars = max_chars.unwrap_or(usize::MAX);
        let count = wrap_code_line_count(line, max_chars);
        let from = first_visible.saturating_sub(row_index).min(count);
        let to = (last_visible + 1).saturating_sub(row_index).min(count);
        let rows = long_line_rows(line, max_chars, from..to)
            .into_iter()
            .zip(from..)
            .map(|((column, text), row)| (row, column, text))
            .collect();
        return (count, rows);
    }
    let rows = match max_chars {
        Some(max_chars) => wrap_code_line(line, max_chars),
        None => vec![line.to_owned()],
    };
    let mut column = 0;
    let rows: Vec<_> = rows
        .into_iter()
        .enumerate()
        .map(|(row, text)| {
            let start = column;
            column += text.chars().count();
            (row, start, text)
        })
        .collect();
    (rows.len(), rows)
}

/// What every row of one frame of the source view shares.
struct CodeRows<'a> {
    path: &'a str,
    lines: &'a lumen_core::textlines::TextLines,
    hits: &'a [usize],
    search_index: usize,
    selected_line: Option<usize>,
    lang: &'a str,
    width: f32,
    font_size: f32,
    row_h: f32,
    text_h: f32,
    scroll_top: f32,
}

/// What the editor draws on the rows while it is open.
struct EditorLayer {
    editing: bool,
    show_numbers: bool,
    relative_numbers: bool,
    folds: std::collections::HashMap<usize, usize>,
    /// Fold ranges sorted by first line.
    foldable: Arc<[(usize, usize)]>,
    marks: Option<crate::state::EditorMarks>,
    decor: crate::state::EditorDecor,
    breakpoints: Vec<(usize, crate::state::BpMark)>,
    stopped_line: Option<usize>,
    guide_unit: usize,
}

/// The editor's font settings applied to a run of code.
fn code_type(state: &State, mut el: El) -> El {
    let prefs = state.settings_ui().prefs();
    el = el.ligatures(prefs.editor_ligatures_enabled()).weight(
        lumen_framework::FontWeight::from_value(prefs.editor_font_weight()),
    );
    if let Some(family) = prefs.editor_font_family() {
        el = el.font_family(family);
    }
    el
}

/// A folded block: its first line stands for the rest.
fn fold_row(
    state: &State,
    page: &CodeRows<'_>,
    layer: &EditorLayer,
    line_index: usize,
    last: usize,
    line: &str,
) -> El {
    let (row_h, font_size) = (page.row_h, page.font_size);
    let show_numbers = layer.show_numbers;
    let placeholder = fold_placeholder(last - line_index + 1, line);
    let number = if show_numbers {
        format!("{:>4}", line_index + 1)
    } else {
        String::new()
    };
    let flags = LineFlags {
        has_match: page.hits.binary_search(&line_index).is_ok(),
        current_match: false,
        selected_line: page.selected_line == Some(line_index),
        diff_line: page.path.starts_with("git diff") || page.path.starts_with("diff "),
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

    line_row
        .child(El::mono(number, FS_SMALL, dim()).size(Size::Fixed(40.0), Size::Fixed(LINE_H_SMALL)))
        .child(code_type(state, El::mono(placeholder, font_size, muted())))
        .child(fold_chevron(line_index, "▸", unfold, row_h))
}

/// One wrapped row of a line: its fills, marks, gutter and code.
fn code_row(
    state: &State,
    page: &CodeRows<'_>,
    layer: &EditorLayer,
    (line_index, line, line_chars): (usize, &str, usize),
    (chunk_index, chunk_count, chunk, chunk_range): (usize, usize, String, (usize, usize)),
    row_carry: crate::state::Carry,
) -> El {
    let (row_h, font_size, text_h) = (page.row_h, page.font_size, page.text_h);
    let lang = if is_long_line(line) {
        "plaintext"
    } else {
        page.lang
    };
    let EditorLayer {
        editing,
        foldable,
        folds,
        marks,
        decor,
        breakpoints,
        stopped_line,
        guide_unit,
        ..
    } = layer;
    let (editing, stopped_line, guide_unit) = (*editing, *stopped_line, *guide_unit);
    let flags = LineFlags {
        has_match: page.hits.binary_search(&line_index).is_ok(),
        current_match: page.hits.get(page.search_index) == Some(&line_index),
        selected_line: page.selected_line == Some(line_index),
        diff_line: page.path.starts_with("git diff") || page.path.starts_with("diff "),
    };
    let breakpoint_here = if editing && chunk_index == 0 {
        breakpoints
            .iter()
            .find(|(line, _)| *line == line_index)
            .map(|(_, mark)| *mark)
    } else {
        None
    };
    let stopped_here = stopped_line == Some(line_index);
    let mut line_row = viewer_line_row(flags, line, row_h);
    if stopped_here {
        line_row = line_row.fill(t().warning.alpha(46));
    }
    if let Some(mark) = breakpoint_here {
        line_row = line_row.child(breakpoint_marker(mark, row_h));
    }
    if chunk_index == 0 {
        line_row = with_indent_guides(
            line_row, page.lines, line_index, guide_unit, font_size, row_h,
        );
    }
    if editing {
        // Clicks place the caret: the key carries the row's line and character range.
        let key = format!("edit.{line_index}.{}.{}", chunk_range.0, chunk_range.1);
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
                line_chars,
                font_size,
            },
            marks,
            decor,
        );
    }
    if chunk_index == 0 {
        line_row = with_gutter_dot(line_row, decor, line_index, row_h);
    }
    let gutter = gutter_cell(
        line_number(layer, line_index, chunk_index),
        row_h,
        line_index,
        chunk_index == 0,
    );
    if last_chunk {
        line_row = with_inline_blame(state, page, line_row, line_index, &chunk);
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
        && foldable
            .binary_search_by_key(&line_index, |(first, _)| *first)
            .is_ok()
        && !folds.iter().any(|(f, _)| *f == line_index)
    {
        let label = tr_args(
            "inspector.viewer.fold_line",
            &[("n", Arg::Usize(line_index + 1))],
        );
        line_row = line_row.child(fold_chevron(line_index, "▾", label, row_h));
    }
    line_row
}

/// The line number to show beside a wrapped row; only its first row has one.
fn line_number(layer: &EditorLayer, line_index: usize, chunk_index: usize) -> String {
    let (show_numbers, relative_numbers) = (layer.show_numbers, layer.relative_numbers);
    let marks = layer.marks.as_ref();
    if chunk_index == 0 && show_numbers {
        match (relative_numbers, marks) {
            (true, Some(marks)) if marks.caret.0 != line_index => {
                format!("{:>4}", marks.caret.0.abs_diff(line_index))
            }
            _ => format!("{:>4}", line_index + 1),
        }
    } else {
        String::new()
    }
}

/// The gutter of a wrapped row; the first row toggles a breakpoint.
fn gutter_cell(number: String, row_h: f32, line_index: usize, first: bool) -> El {
    // Only the first wrapped row carries the line's gutter key: continuation rows
    // stay a plain spacer so one line never produces duplicate accessibility keys.
    if first {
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
        El::mono(String::new(), FS_SMALL, dim()).size(Size::Fixed(40.0), Size::Fixed(row_h))
    }
}

fn with_inline_blame(
    state: &State,
    page: &CodeRows<'_>,
    mut line_row: El,
    line_index: usize,
    chunk: &str,
) -> El {
    let (width, row_h, font_size) = (page.width, page.row_h, page.font_size);
    if let Some(note) = state.inline_blame(line_index) {
        let left = 46.0 + mono_width(chunk, font_size) + 24.0;
        let room = (width - left - 20.0).max(0.0);
        if room >= 80.0 {
            let shown = fit_text(&note, FS_SMALL, room, false);
            let shown_w = text_width_px(&shown, FS_SMALL, false) + 1.0;
            line_row = line_row.child(
                El::text(shown, FS_SMALL, dim())
                    .key(format!("viewer.blame.{line_index}"))
                    .absolute(left, (row_h - LINE_H_SMALL) * 0.5)
                    .size(Size::Fixed(shown_w), Size::Fixed(LINE_H_SMALL)),
            );
        }
    }
    line_row
}

/// Where the popups of the caret open, when the caret is on this wrapped row.
fn caret_point(
    page: &CodeRows<'_>,
    marks: &crate::state::EditorMarks,
    line_index: usize,
    (chunk, chunk_range, last_chunk): (&str, (usize, usize), bool),
    global_row: usize,
) -> Option<(f32, f32)> {
    let (row_h, font_size, scroll_top) = (page.row_h, page.font_size, page.scroll_top);
    if marks.caret.0 == line_index
        && marks.caret.1 >= chunk_range.0
        && (marks.caret.1 < chunk_range.1 || (last_chunk && marks.caret.1 <= chunk_range.1))
    {
        let upto: String = chunk.chars().take(marks.caret.1 - chunk_range.0).collect();
        let y = 8.0 + global_row as f32 * row_h - scroll_top + row_h;
        return Some((50.0 + mono_width(&upto, font_size), y));
    }
    None
}
