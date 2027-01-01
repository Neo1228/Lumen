//! The diff viewer of the Source Control tab: a header with the file, the
//! split/inline toggle and change navigation, then the rows of the diff drawn for the visible
//! window only. Split mode puts the old file on the left and the new one on the right; inline
//! mode stacks removed and added lines. Every row has a fixed height, so a diff of any size
//! costs the same per frame.

#[path = "diff_conflict.rs"]
mod conflict_view;
pub(super) use conflict_view::inspector_conflict;

use crate::view::theme::{ALPHA_ROW_HOVER, RADIUS_CHIP, SPACE_XL, SPACE_XS};
use crate::view::theme::{ICON_SM, ICON_XS};
use crate::view::widgets::controls::IconButtonSpec;
use std::fmt::Write as _;

use super::diff_author;
use super::fit_path::text_width;
use super::source_control::{git_color, glyph_button};
use super::source_control_field::scm_text_field;
use super::source_control_icons as glyphs;
use super::source_control_list::row_hovered;
use crate::icons::{self, AppIcon};
use crate::state::Syntax;
use crate::state::{
    AuthorFilter, Carry, DRAFT_H, DiffLayout, DiffLoad, DiffRow, DiffSource, DiffView, FOLD_H,
    HUNK_H, LINE_H, LineAuthor, LineKind, NOTE_H, NoteSide, QUOTE_LINE_H, ScmField, ScmKind,
};
use crate::theme_tokens::{fg_u8, mix_alpha};
use crate::view::chat::code::{self, code_line_el_carried, code_line_width};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::metrics::{
    CHIP_H_PX, CHIP_PAD_X_PX, COUNTER_PAD_X_PX, HEADER_GAP_PX, HEADER_ICON_PX, HEADER_PAD_LEFT_PX,
    HEADER_PAD_RIGHT_PX, HEADER_ROW1_H_PX, HEADER_ROW2_GAP_PX, HEADER_ROW2_H_PX, NOTE_PAD_X_PX,
    SUBTITLE_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX, TITLE_ROW_H_PX,
};
use crate::view::prelude::*;
use crate::view::text::{file_lang, fit_text, mono_width, wrap_to_width};
use crate::view::theme::{
    FS_MICRO, FS_SMALL, FS_TINY, LINE_H_MICRO, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, dim,
    divider_strong, edges, fg_text, green, inspector_surface, muted, over,
};
use crate::view::widgets::{
    ScrollThumb, fixed_label, hairline, icon_button, is_hovered, scroll_thumb, spacer, thumb_len,
};
use lumen_framework::ScrollbarStyle;
use lumen_i18n::Arg;

mod chunk;
mod header;
mod notes;
mod rows;

pub(super) use header::fit_path_tail;
use header::{header, header_height};
pub(in crate::view) use rows::embedded_rows;
use rows::{Ctx, body};

const HEADER_H: f32 = 64.0;
const CODE_SIZE: f32 = 12.0;

fn author_width(diff: &DiffView) -> f32 {
    if diff.authors.is_empty() {
        0.0
    } else {
        diff_author::MARK_W
    }
}

pub(super) fn inspector_diff(state: &State, width: f32, height: f32) -> El {
    let Some(diff) = state.diff() else {
        return col().size(Size::Fixed(width), Size::Fixed(height));
    };
    let summary_h = if diff.summary.is_empty() && !diff.truncated {
        0.0
    } else {
        20.0
    };
    let header_h = header_height(diff, width);
    let body_h = (height - header_h - 1.0 - summary_h).max(40.0);
    let mut panel = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(crate::view::theme::viewer_host_surface(state))
        .clip()
        .child(header(state, diff, width))
        .child(hairline(divider_strong(), 1.0));
    if summary_h > 0.0 {
        let mut text = diff.summary.join(" · ");
        if diff.truncated {
            if !text.is_empty() {
                text.push_str(" · ");
            }
            text.push_str(&tr("inspector.diff.truncated"));
        }
        panel = panel.child(
            El::text(
                fit_text(&text, FS_TINY, width - 24.0, false),
                FS_TINY,
                muted(),
            )
            .size(Size::Fixed(width), Size::Fixed(summary_h))
            .padding(edges(SPACE_XL, SPACE_XS, SPACE_XL, 0.0)),
        );
    }
    panel.child(body(state, diff, width, body_h))
}
