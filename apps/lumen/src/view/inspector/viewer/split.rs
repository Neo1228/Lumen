//! The second pane of a split: unwrapped, read-only rows built from the primary pane's pieces,
//! so font, tints, guides, underlines and the gutter look the same on both sides.

use super::code::{LineFlags, gutter_number, viewer_line_row, with_gutter_dot, with_indent_guides};
use super::*;
use crate::state::{EditorMarks, SplitView};
use crate::view::theme::{SPACE_MD, SPACE_XS, code_line_h};
use crate::view::theme::{CONTROL_COMPACT};

pub(in crate::view::inspector) fn split_code_body(
    state: &State,
    view: &SplitView<'_>,
    width: f32,
    body_h: f32,
) -> El {
    let prefs = state.settings_ui().prefs();
    let font_size = prefs.editor_font_size();
    let row_h = state.split_row_height();
    let text_h = code_line_h(font_size, row_h);
    let view_h = (body_h - 8.0).max(20.0);
    state.report_split_view_height(view_h);
    let scroll_top = view.scroll.clamp(0.0, state.max_split_scroll());
    let total = view.lines.len();
    let first = (scroll_top / row_h).floor().max(0.0) as usize;
    let last = (first + (view_h / row_h).ceil() as usize + 2).min(total);
    // The buffer being edited carries everything the primary pane shows on it.
    let inspector = state.inspector();
    let same_buffer = inspector
        .viewer
        .is_some_and(|viewer| viewer.path == view.path);
    let editing = inspector.edit_mode && inspector.editor.is_some();
    let decor = match (editing, same_buffer) {
        (true, true) => state.editor_decor(first..last),
        (true, false) => state.split_editor_decor(first..last),
        _ => Default::default(),
    };
    let marks = state
        .editor_marks()
        .filter(|_| same_buffer)
        // No caret or selection in another file, only its underlines.
        .or_else(|| {
            editing.then(|| EditorMarks {
                caret: (usize::MAX, 0),
                selection: None,
                brackets: None,
                block_caret: false,
                extra: Vec::new(),
            })
        });
    let lang = file_lang(view.path);
    let syntax = crate::state::Syntax::of(view.path);
    let guide_unit = crate::state::indent_unit(view.lines);
    let diff_line = view.path.starts_with("git diff") || view.path.starts_with("diff ");
    let mut carry = view
        .lines
        .iter()
        .take(first)
        .fold(crate::state::Carry::default(), |carry, line| {
            syntax.advance(carry, line)
        });
    let mut lines = col()
        .key("split.lines")
        .size(Size::Fixed(width), Size::Fixed(view_h))
        .clip();
    for (index, line) in view.lines.iter().enumerate().take(last).skip(first) {
        let flags = LineFlags {
            has_match: false,
            current_match: false,
            selected_line: false,
            diff_line,
        };
        // Document text, not a control: a click is dispatched by the key.
        let mut line_row = viewer_line_row(flags, line, row_h)
            .key(format!("split.line.{index}"))
            .role("paragraph")
            .label(tr_args(
                "inspector.tabs.line",
                &[("n", Arg::Usize(index + 1))],
            ))
            .size(Size::Fixed(width), Size::Fixed(row_h))
            .absolute(0.0, index as f32 * row_h - scroll_top);
        line_row = with_indent_guides(line_row, view.lines, index, guide_unit, font_size, row_h);
        let chars = line.chars().count();
        if let Some(marks) = marks.as_ref() {
            line_row = editor_row_marks(
                line_row,
                RowGeom {
                    chunk: line,
                    chunk_range: (0, chars),
                    last_chunk: true,
                    line_index: index,
                    line_chars: chars,
                    font_size,
                },
                marks,
                &decor,
            );
        }
        line_row = with_gutter_dot(line_row, &decor, index, row_h)
            .child(
                row()
                    .size(Size::Fixed(40.0), Size::Fixed(row_h))
                    .align(Align::Center)
                    .child(gutter_number(format!("{:>4}", index + 1))),
            )
            .child(editor_line_code(
                state,
                editing && same_buffer,
                index,
                (line, (0, chars), true),
                (lang, carry),
                font_size,
                text_h,
            ));
        carry = syntax.advance(carry, line);
        lines = lines.child(line_row);
    }
    if total == 0 {
        lines = lines.child(
            El::text(tr("inspector.tabs.empty_file"), FS_SMALL, muted())
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                .padding(Edges::xy(SPACE_MD, 0.0)),
        );
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(body_h))
        .padding(Edges::xy(0.0, SPACE_XS))
        .child(lines)
}
