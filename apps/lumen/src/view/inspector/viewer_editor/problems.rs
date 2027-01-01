//! The problems panel.

use super::*;
use crate::view::theme::{SPACE_MD, SPACE_XS};
use crate::view::theme::{FS_SMALL, LINE_H_SMALL};
use crate::view::theme::{CONTROL_COMPACT};

/// The problems list under the text (opened from the footer).
pub(in crate::view::inspector) fn problems_panel(state: &State, width: f32) -> El {
    let rows: Vec<ProblemRow> = state.editor_problems();
    let mut panel = col()
        .key("editor.problems.panel")
        .role("list")
        .label(tr("inspector.editor.problems"))
        .size(
            Size::Grow(1.0),
            Size::Fixed(24.0 + rows.len().clamp(1, PROBLEM_ROWS) as f32 * PROBLEM_ROW_H),
        )
        .fill(fg_u8(ALPHA_SOFT))
        .child(
            El::text(
                tr_args(
                    "inspector.editor.problems_count",
                    &[("n", Arg::Usize(rows.len()))],
                ),
                FS_SMALL,
                muted(),
            )
            .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
            .padding(Edges::xy(SPACE_MD, SPACE_XS)),
        );
    if rows.is_empty() {
        return panel.child(
            El::text(tr("inspector.editor.no_problems"), FS_SMALL, muted())
                .size(Size::Grow(1.0), Size::Fixed(PROBLEM_ROW_H))
                .padding(Edges::xy(SPACE_MD, SPACE_XS)),
        );
    }
    for (index, problem) in rows.iter().take(PROBLEM_ROWS).enumerate() {
        let position = format!("{}:{}", problem.line + 1, problem.column + 1);
        let file_w = if problem.file.is_empty() {
            0.0
        } else {
            (width * 0.28).clamp(60.0, 180.0)
        };
        let message_w = (width - 20.0 - 64.0 - 24.0 - file_w).max(40.0);
        panel = panel.child(
            crate::view::widgets::press::Pressable::new(
                format!("problem.{index}"),
                tr_args(
                    "inspector.editor.go_to_problem",
                    &[("n", Arg::Usize(index + 1))],
                ),
            )
            .build(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(PROBLEM_ROW_H))
                    .padding(Edges::xy(SPACE_MD, 0.0))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .child(
                        row()
                            .size(Size::Fixed(8.0), Size::Fixed(8.0))
                            .radius(RADIUS_XS)
                            .fill(severity_color(problem.severity)),
                    )
                    .child(
                        El::mono(position, FS_SMALL, muted())
                            .size(Size::Fixed(56.0), Size::Fixed(LINE_H_SMALL)),
                    )
                    .child(
                        El::text(
                            fit_text(&problem.message, FS_SMALL, message_w, false),
                            FS_SMALL,
                            fg_text(),
                        )
                        .size(Size::Fixed(message_w), Size::Fixed(LINE_H_SMALL)),
                    )
                    .children((file_w > 0.0).then(|| {
                        El::text(
                            fit_text(&problem.file, FS_SMALL, file_w, false),
                            FS_SMALL,
                            muted(),
                        )
                        .size(Size::Fixed(file_w), Size::Fixed(LINE_H_SMALL))
                    })),
                move |s: &mut State| s.jump_to_problem(index),
            ),
        );
    }
    panel
}
