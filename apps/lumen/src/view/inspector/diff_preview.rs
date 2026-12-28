//! Shared diff-row painting for approval previews and other compact diff cards. The colours,
//! syntax highlighting, number gutters and row geometry match the Source Control diff viewer.

use std::fmt::Write as _;

use lumen_provider::{ChangeKindLine, PreviewHunk, PreviewLine};

use crate::state::ScmKind;
use crate::state::State;
use crate::theme_tokens::mix_alpha;
use crate::view::chat::code::code_line_el_sized;
use crate::view::inspector::source_control::git_color;
use crate::view::prelude::*;
use crate::view::text::mono_width;
use crate::view::theme::{
    FS_MICRO, LINE_H_MICRO, RADIUS_SM, dim, divider_strong, edges, fg_text, muted, over, wash,
};

/// Height of one preview row.
pub(in crate::view) const PREVIEW_LINE_H: f32 = 20.0;
/// Height of a hunk header row inside a preview card.
pub(in crate::view) const PREVIEW_HUNK_H: f32 = 28.0;
/// A full hit target that sits inside its row, so the ones in stacked rows do not touch.
pub(in crate::view) const PREVIEW_BUTTON_H: f32 = 24.0;
/// The line-count column, shared by the file row and the hunk rows.
pub(in crate::view) const PREVIEW_COUNTS_W: f32 = 56.0;

fn added_color() -> Color {
    git_color(ScmKind::Added)
}

fn removed_color() -> Color {
    git_color(ScmKind::Deleted)
}

pub(in crate::view) fn tint(kind: ChangeKindLine) -> (Color, Color) {
    let pct = if t().dark { 26.0 } else { 30.0 };
    match kind {
        ChangeKindLine::Added => (
            t().diff_added_background,
            mix_alpha(added_color(), pct, 255),
        ),
        ChangeKindLine::Removed => (
            t().diff_removed_background,
            mix_alpha(removed_color(), pct, 255),
        ),
        ChangeKindLine::Context => (Color::TRANSPARENT, Color::TRANSPARENT),
    }
}

fn digits_for(hunk: &PreviewHunk) -> usize {
    let largest = hunk
        .lines
        .iter()
        .flat_map(|line| [line.old, line.new])
        .flatten()
        .max()
        .unwrap_or(1);
    largest.to_string().len().max(2)
}

fn number_cell(n: Option<u32>, digits: usize, bg: Color, width: f32) -> El {
    let mut shown = String::with_capacity(digits);
    match n {
        Some(n) => {
            let _ = write!(shown, "{n:>digits$}");
        }
        None => shown.extend(std::iter::repeat_n(' ', digits)),
    }
    row()
        .size(Size::Fixed(width), Size::Fixed(PREVIEW_LINE_H))
        .fill(bg)
        .padding(edges(0.0, 0.0, 4.0, 0.0))
        .justify(Justify::End)
        .align(Align::Center)
        .child(
            El::mono(shown, FS_MICRO, number_ink(bg)).size(Size::Auto, Size::Fixed(LINE_H_MICRO)),
        )
}

/// Line numbers are faint on the plain surface; on a tinted gutter only the code ink reaches
/// 4.5:1.
pub(in crate::view) fn number_ink(gutter: Color) -> Color {
    if gutter.a == 0 {
        dim()
    } else {
        t().chat_code_foreground
    }
}

fn clip_line(text: &str, budget: f32, char_w: f32) -> String {
    // Before cutting, so the ellipsis stands for what is really left off.
    let text = &*lumen_core::visible::reveal(text);
    let expanded = if text.contains('\t') {
        text.replace('\t', "    ")
    } else {
        text.to_owned()
    };
    let max = ((budget / char_w).floor().max(1.0)) as usize;
    if expanded.chars().count() > max {
        let mut cut: String = expanded.chars().take(max.saturating_sub(1)).collect();
        cut.push('…');
        cut
    } else {
        expanded
    }
}

fn code_cell(text: &str, lang: &str, budget: f32, char_w: f32) -> El {
    let shown = clip_line(text, budget, char_w);
    code_line_el_sized(&shown, lang, 12.0, PREVIEW_LINE_H)
        .size(Size::Fixed(budget), Size::Fixed(PREVIEW_LINE_H))
}

/// One inline preview row: old and new line numbers, marker, highlighted code.
pub(in crate::view) fn inline_row(
    state: &State,
    line: &PreviewLine,
    width: f32,
    lang: &str,
    digits: usize,
) -> El {
    let _ = state;
    let (bg, gutter_bg) = tint(line.kind);
    let char_w = mono_width("0", 12.0).max(1.0);
    let gutter = (mono_width("0", FS_MICRO).max(1.0) * digits as f32 + 12.0).ceil();
    let text_x = gutter * 2.0 + 14.0;
    let marker = match line.kind {
        ChangeKindLine::Added => "+",
        ChangeKindLine::Removed => "−",
        ChangeKindLine::Context => " ",
    };
    let marker_color = match line.kind {
        ChangeKindLine::Added => added_color(),
        ChangeKindLine::Removed => removed_color(),
        ChangeKindLine::Context => dim(),
    };
    row()
        .size(Size::Fixed(width), Size::Fixed(PREVIEW_LINE_H))
        .fill(bg)
        .clip()
        .child(number_cell(line.old, digits, gutter_bg, gutter))
        .child(number_cell(line.new, digits, gutter_bg, gutter))
        .child(
            El::mono(marker, 12.0, marker_color)
                .size(Size::Fixed(14.0), Size::Fixed(PREVIEW_LINE_H))
                .padding(edges(4.0, 0.0, 0.0, 0.0)),
        )
        .child(code_cell(
            &line.text,
            lang,
            (width - text_x - 6.0).max(20.0),
            char_w,
        ))
}

/// Rows of one hunk in split mode, pairing removed and added lines on the same row.
pub(in crate::view) fn split_pairs(
    hunk: &PreviewHunk,
) -> Vec<(Option<&PreviewLine>, Option<&PreviewLine>)> {
    let mut pairs = Vec::new();
    let mut removed: Vec<&PreviewLine> = Vec::new();
    for line in &hunk.lines {
        match line.kind {
            ChangeKindLine::Context => {
                for left in removed.drain(..) {
                    pairs.push((Some(left), None));
                }
                pairs.push((Some(line), Some(line)));
            }
            ChangeKindLine::Removed => removed.push(line),
            ChangeKindLine::Added => {
                if removed.is_empty() {
                    pairs.push((None, Some(line)));
                } else {
                    pairs.push((Some(removed.remove(0)), Some(line)));
                }
            }
        }
    }
    for left in removed {
        pairs.push((Some(left), None));
    }
    pairs
}

fn half_row(
    line: Option<&PreviewLine>,
    side_is_new: bool,
    width: f32,
    lang: &str,
    digits: usize,
    char_w: f32,
) -> El {
    let Some(line) = line else {
        return row()
            .size(Size::Fixed(width), Size::Fixed(PREVIEW_LINE_H))
            .fill(fg_bg());
    };
    let kind = match (side_is_new, line.kind) {
        (false, ChangeKindLine::Removed) | (true, ChangeKindLine::Added) => Some(line.kind),
        _ => None,
    };
    let (bg, gutter_bg) = match kind {
        Some(kind) => tint(kind),
        None => (Color::TRANSPARENT, Color::TRANSPARENT),
    };
    let number = if side_is_new { line.new } else { line.old };
    let gutter = (mono_width("0", FS_MICRO).max(1.0) * digits as f32 + 12.0).ceil();
    row()
        .size(Size::Fixed(width), Size::Fixed(PREVIEW_LINE_H))
        .fill(bg)
        .clip()
        .child(number_cell(number, digits, gutter_bg, gutter))
        .child(
            row()
                .size(
                    Size::Fixed((width - gutter).max(10.0)),
                    Size::Fixed(PREVIEW_LINE_H),
                )
                .clip()
                .padding(edges(6.0, 0.0, 0.0, 0.0))
                .child(code_cell(
                    &line.text,
                    lang,
                    (width - gutter - 10.0).max(20.0),
                    char_w,
                )),
        )
}

fn fg_bg() -> Color {
    let fg = t().foreground;
    wash(fg, 14)
}

/// One split-mode preview row: old on the left, new on the right.
pub(in crate::view) fn split_row(
    left: Option<&PreviewLine>,
    right: Option<&PreviewLine>,
    width: f32,
    lang: &str,
    digits: usize,
) -> El {
    let half_w = ((width - 1.0) / 2.0).floor();
    let char_w = mono_width("0", 12.0).max(1.0);
    row()
        .size(Size::Fixed(width), Size::Fixed(PREVIEW_LINE_H))
        .clip()
        .child(half_row(left, false, half_w, lang, digits, char_w))
        .child(
            row()
                .size(Size::Fixed(1.0), Size::Fixed(PREVIEW_LINE_H))
                .fill(divider_strong()),
        )
        .child(half_row(
            right,
            true,
            width - half_w - 1.0,
            lang,
            digits,
            char_w,
        ))
}

/// Hunk header row helper used by approval cards: header text, counts and optional action width.
pub(in crate::view) fn hunk_header(
    width: f32,
    header: &str,
    added: u32,
    removed: u32,
    action: El,
    action_w: f32,
) -> El {
    // The same 6px left / 4px right inset as the file summary row above, so the hunk's
    // Skip/Allow pair lines up with the file's Deny file/Allow file pair.
    const PAD_LEFT: f32 = 6.0;
    const PAD_RIGHT: f32 = 4.0;
    const GAP: f32 = 6.0;
    let counts = format!("+{added} −{removed}");
    let counts_w = PREVIEW_COUNTS_W;
    let budget = (width - counts_w - action_w - GAP * 2.0 - PAD_LEFT - PAD_RIGHT - 2.0).max(40.0);
    let shown = crate::view::text::fit_mono_head(header, 11.0, budget);
    // (`fit_mono_head` shows hidden characters.)
    row()
        .size(Size::Fixed(width), Size::Fixed(PREVIEW_HUNK_H))
        .fill(mix_alpha(t().callout_note, 12.0, 255))
        .padding(edges(PAD_LEFT, 0.0, PAD_RIGHT, 0.0))
        .gap(GAP)
        .align(Align::Center)
        .child(El::mono(shown, 11.0, muted()).size(Size::Grow(1.0), Size::Fixed(16.0)))
        .child(
            El::text(counts, FS_MICRO, muted())
                .size(Size::Fixed(counts_w), Size::Fixed(LINE_H_MICRO)),
        )
        .child(action.size(Size::Fixed(action_w.max(0.01)), Size::Fixed(PREVIEW_HUNK_H)))
}

/// Small outlined button used for per-file and per-hunk approve/deny controls.
pub(in crate::view) fn mini_button(
    key: String,
    label: &str,
    active: bool,
    danger: bool,
    width: f32,
    toast_hovered: bool,
) -> El {
    let label_w = super::fit_path::text_width(label, FS_MICRO, true);
    let w = width.max(label_w + 12.0);
    let fill = if toast_hovered {
        mix_alpha(t().input, 60.0, t().input.a)
    } else if active {
        // A light tint: a solid grey under dark ink reads as a disabled button.
        mix_alpha(t().primary, 8.0, 255)
    } else {
        Color::TRANSPARENT
    };
    let ink = if danger {
        t().destructive
    } else if active {
        fg_text()
    } else {
        muted()
    };
    let edge = if active {
        mix_alpha(t().primary, 60.0, 255)
    } else {
        over(t().input, inspector_bg())
    };
    crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .size(Size::Fixed(w), Size::Fixed(PREVIEW_BUTTON_H))
        .fill(fill)
        .border(edge, 1.0)
        .radius(RADIUS_SM)
        .center()
        .child(
            El::text(label, FS_MICRO, ink)
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(14.0)),
        )
}

fn inspector_bg() -> Color {
    t().card
}

/// Digits used by a hunk's gutter, exposed so callers can measure rows.
pub(in crate::view) fn hunk_digits(hunk: &PreviewHunk) -> usize {
    digits_for(hunk)
}
