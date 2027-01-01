//! Hover and completion popups.

use super::*;
use crate::view::theme::{SPACE_SM, SPACE_XS};
use crate::view::theme::{FS_CAPTION, FS_SMALL, LINE_H_SMALL};
use crate::view::theme::{CONTROL_INNER};

/// Wrap `text` to lines of at most `chars` characters (hover text is prose and code).
pub(super) fn wrap_lines(text: &str, chars: usize, max_lines: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut current = String::new();
        for word in line.split_inclusive(' ') {
            if current.chars().count() + word.chars().count() > chars && !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            current.push_str(word);
        }
        out.push(current);
        if out.len() >= max_lines {
            break;
        }
    }
    out.truncate(max_lines);
    out
}

/// Hover text in a box under the caret: Markdown drawn as code, headings, bullets and prose.
pub(in crate::view::inspector) fn hover_popup(
    hover: &HoverPopup,
    width: f32,
    x: f32,
    y: f32,
) -> El {
    let max_w = (width - 40.0).clamp(160.0, 520.0);
    let rows = layout(&hover.blocks, max_w - 16.0, 14);
    let w = (rows_width(&rows) + 24.0).clamp(120.0, (width - 20.0).max(120.0));
    let h = rows_height(&rows) + 10.0;
    let mut shell = popup_shell(w, h)
        .key("editor.hover")
        .role("tooltip")
        .label(tr("inspector.editor.hover"))
        .absolute(x.min((width - w - 8.0).max(0.0)), y);
    for line in &rows {
        shell = shell.child(markdown_row(line));
    }
    shell
}

/// The completion list under the word being completed.
pub(in crate::view::inspector) fn completion_popup(
    view: &CompletionView,
    width: f32,
    x: f32,
    y: f32,
) -> El {
    let w = (width - 24.0).clamp(160.0, 380.0);
    let docs = view
        .documentation
        .as_deref()
        .map(|d| wrap_lines(d, ((w - 16.0) / 6.5) as usize, 3))
        .unwrap_or_default();
    let h = view.rows.len() as f32 * 20.0
        + 8.0
        + if docs.is_empty() {
            0.0
        } else {
            docs.len() as f32 * LINE_H_SMALL + 8.0
        };
    let mut shell = popup_shell(w, h)
        .key("editor.completion")
        .role("listbox")
        .label(tr("inspector.editor.completions"))
        .absolute(x.min((width - w - 8.0).max(0.0)), y)
        .padding(Edges::xy(SPACE_XS, SPACE_XS));
    for row_item in &view.rows {
        let detail_w = (w * 0.38).min(140.0);
        let label_w = w - 8.0 - 22.0 - detail_w - 8.0;
        shell = shell.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_INNER))
                .radius(RADIUS_XS)
                .fill(if row_item.selected {
                    fg_u8(ALPHA_TRACK)
                } else {
                    Color::TRANSPARENT
                })
                .padding(Edges::xy(SPACE_XS, 0.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(
                    El::mono(row_item.kind.to_string(), FS_CAPTION, muted())
                        .size(Size::Fixed(14.0), Size::Fixed(LINE_H_SMALL)),
                )
                .child(
                    El::mono(
                        fit_text(&row_item.label, FS_SMALL, label_w, true),
                        FS_SMALL,
                        fg_text(),
                    )
                    .size(Size::Fixed(label_w.max(20.0)), Size::Fixed(LINE_H_SMALL)),
                )
                .child(
                    El::text(
                        fit_text(&row_item.detail, FS_SMALL, detail_w, false),
                        FS_SMALL,
                        muted(),
                    )
                    .size(Size::Fixed(detail_w), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    }
    for line in docs {
        shell = shell.child(
            El::text(line, FS_SMALL, muted())
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
                .padding(Edges::xy(SPACE_XS, 0.0)),
        );
    }
    shell
}
