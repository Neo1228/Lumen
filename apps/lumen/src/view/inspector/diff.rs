//! The diff viewer of the Source Control tab: a header with the file, the
//! split/inline toggle and change navigation, then the rows of the diff drawn for the visible
//! window only. Split mode puts the old file on the left and the new one on the right; inline
//! mode stacks removed and added lines. Every row has a fixed height, so a diff of any size
//! costs the same per frame.

#[path = "diff_conflict.rs"]
mod conflict_view;
pub(super) use conflict_view::inspector_conflict;

use crate::view::theme::{ALPHA_ROW_HOVER, RADIUS_CHIP};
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
use crate::state::i18n::Arg;
use crate::state::{
    AuthorFilter, Carry, DRAFT_H, DiffLayout, DiffLoad, DiffRow, DiffSource, DiffView, FOLD_H,
    HUNK_H, LINE_H, LineAuthor, LineKind, NOTE_H, NoteSide, QUOTE_LINE_H, ScmField, ScmKind,
};
use crate::theme_tokens::{fg_u8, mix_alpha};
use crate::view::chat::code::{code_line_el_carried, code_line_width};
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
            .padding(edges(12.0, 4.0, 12.0, 0.0)),
        );
    }
    panel.child(body(state, diff, width, body_h))
}

/// Middle-ellipsis a directory prefix so its root and its last folder stay visible.
pub(super) fn fit_path_tail(text: &str, size: f32, max_width: f32) -> String {
    let text = &*lumen_core::visible::reveal(text);
    if text_width(text, size, false) <= max_width {
        return text.to_owned();
    }
    let ell_w = text_width("…", size, false);
    if max_width <= ell_w * 2.0 {
        return "…".to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut left = 0usize;
    let mut left_w = 0.0_f32;
    while left < chars.len() {
        let w = text_width(&chars[left].to_string(), size, false);
        if left_w + w > (max_width - ell_w) * 0.5 {
            break;
        }
        left_w += w;
        left += 1;
    }
    let mut right = chars.len();
    let mut right_w = 0.0_f32;
    while right > left {
        let w = text_width(&chars[right - 1].to_string(), size, false);
        if left_w + right_w + w + ell_w > max_width {
            break;
        }
        right_w += w;
        right -= 1;
    }
    let mut out: String = chars[..left].iter().collect();
    out.push('…');
    out.extend(chars[right..].iter());
    out
}

fn header(state: &State, diff: &DiffView, width: f32) -> El {
    let all = matches!(diff.source, DiffSource::All(_));
    let all_name = tr_args(
        "editor_files.diff.file_count",
        &[("n", Arg::Usize(diff.files.len()))],
    );
    let (dir, name) = if all {
        ("", all_name.as_str())
    } else {
        diff.path
            .rsplit_once('/')
            .map_or(("", diff.path.as_str()), |(d, n)| (d, n))
    };
    let source = crate::state::i18n::tr_source(&diff.source.label());
    let chip_w = text_width(&source, FS_MICRO, false) + CHIP_PAD_X_PX;
    let name_budget = (width - 8.0 - 24.0 - 6.0 - chip_w - 12.0 - 8.0).max(40.0);
    let shown = fit_text(
        &lumen_core::visible::reveal(name),
        TITLE_FS_PX,
        name_budget,
        true,
    );
    let name_w = text_width(&shown, TITLE_FS_PX, true) + 1.0;
    let mut title = row()
        .gap(HEADER_GAP_PX)
        .align(Align::Center)
        .size(Size::Grow(1.0), Size::Fixed(TITLE_ROW_H_PX));
    let dir_budget = name_budget - name_w - HEADER_GAP_PX;
    if !dir.is_empty() && dir_budget > 30.0 {
        let prefix = fit_path_tail(&format!("{dir}/"), FS_TINY, dir_budget);
        title = title.child(fixed_label(&prefix, FS_TINY, muted(), SUBTITLE_LINE_H_PX));
    }
    title = title.child(
        El::text(shown, TITLE_FS_PX, fg_text())
            .medium()
            .size(Size::Fixed(name_w), Size::Fixed(TITLE_LINE_H_PX)),
    );
    let row1 = row()
        .size(Size::Fixed(width), Size::Fixed(HEADER_ROW1_H_PX))
        .padding(edges(HEADER_PAD_LEFT_PX, 0.0, HEADER_PAD_RIGHT_PX, 0.0))
        .gap(HEADER_GAP_PX)
        .align(Align::Center)
        .child(
            icon_button(
                state,
                AppIcon::ChevronLeft,
                "scm.diff.back",
                &tr("inspector.diff.back"),
                HEADER_ICON_PX,
                muted(),
            )
            .on_press(|s: &mut State| s.close_diff()),
        )
        .child(title)
        .child(
            row()
                .size(Size::Fixed(chip_w), Size::Fixed(CHIP_H_PX))
                .border(over(t().border, inspector_surface()), 1.0)
                .radius(RADIUS_SM)
                .center()
                .child(El::text(source.clone(), FS_MICRO, muted()).size(
                    Size::Fixed(text_width(&source, FS_MICRO, false) + 1.0),
                    Size::Fixed(LINE_H_MICRO),
                )),
        );
    let split = diff.shown_layout() == DiffLayout::Split;
    let changes = diff.change_count();
    let counter = match (diff.change_position(), changes) {
        (_, 0) => tr("inspector.diff.no_changes"),
        (Some(at), n) => format!("{at} / {n}"),
        (None, n) => tr_args("inspector.diff.change_count", &[("n", Arg::Usize(n))]),
    };
    let notes = state.scm().notes().count_for(&diff.path);
    let file_action = match diff.source {
        DiffSource::Staged => Some((tr("inspector.diff.unstage"), "scm.diff.stage-file")),
        DiffSource::Unstaged | DiffSource::Untracked => {
            Some((tr("inspector.diff.stage"), "scm.diff.stage-file"))
        }
        DiffSource::Branch(_)
        | DiffSource::Commit(_)
        | DiffSource::Range { .. }
        | DiffSource::Compare(_)
        | DiffSource::Turn(_)
        | DiffSource::All(_) => None,
    };
    let mut row2 = row()
        .size(Size::Fixed(width), Size::Fixed(HEADER_ROW2_H_PX))
        .padding(edges(HEADER_PAD_LEFT_PX, 0.0, HEADER_PAD_RIGHT_PX, 0.0))
        .gap(HEADER_ROW2_GAP_PX)
        .align(Align::Center)
        .child({
            let layout_label = if split {
                tr("inspector.diff.switch_inline")
            } else {
                tr("inspector.diff.switch_split")
            };
            glyph_button(
                state,
                "scm.diff.layout",
                if split { glyphs::ROWS } else { glyphs::COLUMNS },
                &layout_label,
                HEADER_ICON_PX,
                muted(),
            )
            .on_press(|s: &mut State| s.diff_toggle_layout())
        })
        .child(
            icon_button(
                state,
                AppIcon::ArrowUp,
                "scm.diff.prev",
                &tr("inspector.diff.prev_change"),
                HEADER_ICON_PX,
                if changes == 0 { dim() } else { muted() },
            )
            .on_press(|s: &mut State| s.diff_go_to_change(false)),
        )
        .child(
            icon_button(
                state,
                AppIcon::ArrowDown,
                "scm.diff.next",
                &tr("inspector.diff.next_change"),
                HEADER_ICON_PX,
                if changes == 0 { dim() } else { muted() },
            )
            .on_press(|s: &mut State| s.diff_go_to_change(true)),
        )
        .child({
            let counter_w = text_width(&counter, FS_TINY, false) + COUNTER_PAD_X_PX;
            El::text(counter, FS_TINY, muted())
                .size(Size::Fixed(counter_w), Size::Fixed(LINE_H_SMALL))
                .padding(edges(NOTE_PAD_X_PX, 0.0, 0.0, 0.0))
        })
        .child({
            let wrap_label = if diff.wrap {
                tr("inspector.diff.wrap_stop")
            } else {
                tr("inspector.diff.wrap_long")
            };
            glyph_button(
                state,
                "scm.diff.wrap",
                icons::svg(AppIcon::WrapText),
                &wrap_label,
                HEADER_ICON_PX,
                if diff.wrap { fg_text() } else { muted() },
            )
            .on_press(|s: &mut State| s.diff_toggle_wrap())
        })
        .children(
            (!matches!(
                diff.source,
                DiffSource::Untracked | DiffSource::Compare(_) | DiffSource::Turn(_)
            ))
            .then(|| {
                let label = if diff.ignore_ws {
                    tr("editor_files.diff.show_whitespace")
                } else {
                    tr("editor_files.diff.ignore_whitespace")
                };
                icon_button(
                    state,
                    AppIcon::EyeOff,
                    "scm.diff.whitespace",
                    &label,
                    HEADER_ICON_PX,
                    if diff.ignore_ws { fg_text() } else { muted() },
                )
                .on_press(|s: &mut State| s.diff_toggle_ignore_whitespace())
            }),
        )
        .children(
            (!all && !matches!(diff.source, DiffSource::Compare(_) | DiffSource::Turn(_))).then(
                || {
                    icon_button(
                        state,
                        AppIcon::Files,
                        "scm.diff.all",
                        &tr("editor_files.diff.show_all_files"),
                        HEADER_ICON_PX,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.diff_show_all())
                },
            ),
        )
        .children((!all).then(|| {
            let full_label = if diff.full_file {
                tr("inspector.diff.full_file_on")
            } else {
                tr("inspector.diff.full_file_off")
            };
            glyph_button(
                state,
                "scm.diff.full-file",
                icons::svg(AppIcon::FileText),
                &full_label,
                HEADER_ICON_PX,
                if diff.full_file { fg_text() } else { muted() },
            )
            .on_press(|s: &mut State| s.diff_toggle_full_file())
        }))
        .child(spacer());
    if notes > 0 {
        let text = notes.to_string();
        let text_w = text_width(&text, FS_MICRO, false) + NOTE_PAD_X_PX;
        row2 = row2
            .child(El::icon(
                icons::svg(AppIcon::MessageSquare),
                ICON_SM,
                muted(),
            ))
            .child(
                El::text(text, FS_MICRO, muted())
                    .size(Size::Fixed(text_w), Size::Fixed(LINE_H_MICRO)),
            );
    }
    if let Some((label, key)) = file_action {
        let hovered = is_hovered(state, key);
        let w = text_width(&label, FS_TINY, true) + 20.0;
        row2 = row2.child(
            crate::view::widgets::press::Pressable::new(
                key,
                tr_args(
                    "inspector.diff.file_action",
                    &[("action", Arg::Str(&label))],
                ),
            )
            .rest(if hovered {
                mix_alpha(t().input, 50.0, t().input.a)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(w), Size::Fixed(24.0))
                    .border(over(t().input, inspector_surface()), 1.0)
                    .radius(RADIUS_MD)
                    .center()
                    .child(El::text(label.clone(), FS_TINY, fg_text()).medium().size(
                        Size::Fixed(text_width(&label, FS_TINY, false) + 1.0),
                        Size::Fixed(16.0),
                    )),
                |s: &mut State| s.diff_toggle_stage_file(),
            ),
        );
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(header_height(diff, width)))
        .child(row1)
        .child(row2)
        .children(diff_author::bar(state, diff, width))
}

fn header_height(diff: &DiffView, width: f32) -> f32 {
    HEADER_H + diff_author::bar_height(diff, width)
}

fn message(width: f32, height: f32, text: &str, detail: &str) -> El {
    let mut body = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(16.0, 24.0, 16.0, 0.0))
        .gap(4.0)
        .child(
            El::text(text, FS_SMALL, fg_text())
                .medium()
                .size(Size::Grow(1.0), Size::Fixed(18.0)),
        );
    for line in wrap_to_width(detail, FS_TINY, (width - 32.0).max(80.0), false)
        .into_iter()
        .take(8)
    {
        body =
            body.child(El::text(line, FS_TINY, muted()).size(Size::Grow(1.0), Size::Fixed(16.0)));
    }
    body
}

fn body(state: &State, diff: &DiffView, width: f32, height: f32) -> El {
    diff.report_view_h(height);
    diff.report_pane_width(width);
    match &diff.load {
        DiffLoad::Loading => return message(width, height, &tr("inspector.diff.loading"), ""),
        DiffLoad::Empty => {
            return message(
                width,
                height,
                &tr("inspector.diff.no_changes_to_show"),
                &tr("inspector.diff.no_differences"),
            );
        }
        DiffLoad::Binary => {
            if let Some(image_view) = diff.image.as_ref()
                && let Some(decoded) = state.diff_image_composed()
            {
                return super::diff_image::image_diff_panel(
                    state, image_view, decoded, width, height,
                );
            }
            if let Some(image_view) = diff.image.as_ref()
                && let Some(err) = image_view.error.as_deref()
            {
                return message(width, height, &tr("inspector.diff.binary"), err);
            }
            return message(
                width,
                height,
                &tr("inspector.diff.binary"),
                &tr("inspector.diff.binary_detail"),
            );
        }
        DiffLoad::Failed(said) => {
            return message(width, height, &tr("inspector.diff.could_not_read"), said);
        }
        DiffLoad::Ready => {}
    }
    if diff.author_filter != AuthorFilter::All
        && !diff.rows.iter().any(|row| {
            matches!(
                row,
                DiffRow::Line(_) | DiffRow::Pair(..) | DiffRow::Fold(..)
            )
        })
    {
        return message(
            width,
            height,
            &diff_author::empty_message(diff.author_filter),
            "",
        );
    }
    let mut canvas = col().size(Size::Fixed(width), Size::Fixed(height)).clip();
    let max_scroll = (diff.content_h() - height).max(0.0);
    let mut scroll = diff.scroll.clamp(0.0, max_scroll);
    // A diff barely taller than the pane would clamp the jump to its first change into the hunk
    // header: show the header whole. Scrolling further still reaches the end.
    if scroll < diff.row_top(1) && (scroll..=diff.row_top(1)).contains(&diff.scroll) {
        scroll = 0.0;
    }
    let char_w = mono_width("0", CODE_SIZE).max(1.0);
    let gutter = (mono_width("0", 11.0).max(1.0) * diff.number_digits as f32 + 16.0).ceil();
    let author_w = author_width(diff);
    let inline_budget = (width - (gutter * 2.0 + 16.0 + author_w) - 8.0).max(20.0);
    let half_w = ((width - 1.0) / 2.0).floor();
    let half_budget = (half_w - gutter - author_w - 12.0).max(20.0);
    let inline_cols = (inline_budget / char_w).floor().max(8.0) as usize;
    let half_cols = (half_budget / char_w).floor().max(8.0) as usize;
    diff.report_wrap_metrics(inline_cols, half_cols);
    let measured_cols = match diff.shown_layout() {
        DiffLayout::Inline => inline_cols,
        DiffLayout::Split => half_cols,
    };
    // Use the columns the rows were measured with; a width change is laid out on the next tick.
    let wrap = diff.wrap && diff.layout_cols > 0;
    let cols = if wrap {
        diff.layout_cols
    } else {
        measured_cols
    };
    let ctx = Ctx {
        state,
        diff,
        width,
        char_w,
        gutter,
        author_w,
        cols,
        wrap,
        notes: state.diff_notes(),
        key_prefix: "scm.diff.row.",
        readonly: matches!(diff.source, DiffSource::All(_)),
    };
    let window = diff.window(scroll, height);
    // Code rows first, then the sideways scrollers over their code, then the full-width rows,
    // which the scrollers must not cover.
    let (code_rows, other_rows): (Vec<usize>, Vec<usize>) = window
        .clone()
        .partition(|&index| matches!(diff.rows[index], DiffRow::Line(_) | DiffRow::Pair(..)));
    let lanes = ctx.lanes(window, scroll, height);
    let mut lanes = Some(lanes);
    let first_other = code_rows.len();
    for (at, index) in code_rows.into_iter().chain(other_rows).enumerate() {
        if at == first_other {
            for lane in lanes.take().into_iter().flatten() {
                canvas = canvas.child(lane);
            }
        }
        let y = diff.row_top(index) - scroll;
        let el = match diff.rows[index] {
            DiffRow::Hunk(h) => ctx.hunk_row(h),
            DiffRow::Line(i) => ctx.inline_row(index, i),
            DiffRow::Pair(a, b) => ctx.split_row(index, a, b),
            DiffRow::Note(n) => ctx.note_card(n),
            DiffRow::Draft => ctx.draft_card(),
            DiffRow::Fold(start, end) => ctx.fold_row(start, end),
            DiffRow::File(f) => ctx.file_row(f),
        };
        if matches!(diff.rows[index], DiffRow::Draft) {
            let summary_h = if diff.summary.is_empty() && !diff.truncated {
                0.0
            } else {
                20.0
            };
            state.report_scm_field_rect(
                ScmField::Note,
                16.0,
                header_height(diff, width) + 1.0 + summary_h + y + 27.0 + diff.draft_extra,
                (width - 32.0).max(40.0),
                46.0,
            );
        }
        canvas = canvas.child(el.absolute(0.0, y));
    }
    for lane in lanes.into_iter().flatten() {
        canvas = canvas.child(lane);
    }
    let total = diff.content_h();
    if total > height {
        let track = (height - 16.0).max(1.0);
        let thumb = thumb_len(track, height, total).round();
        canvas = canvas.child(scroll_thumb(
            ScrollThumb::Radix,
            width - 12.0,
            8.0,
            track,
            thumb,
            (track - thumb) * (scroll / (total - height).max(1.0)),
        ));
    }
    canvas
}

struct Ctx<'a> {
    state: &'a State,
    diff: &'a DiffView,
    width: f32,
    char_w: f32,
    gutter: f32,
    /// Width of the authorship marker column.
    author_w: f32,
    cols: usize,
    wrap: bool,
    notes: Vec<&'a crate::state::ReviewNote>,
    /// Key prefix of the rows (several diffs share a page).
    key_prefix: &'a str,
    /// Rows only show: no line selection and no note buttons.
    readonly: bool,
}

impl Ctx<'_> {
    fn added(&self) -> Color {
        git_color(ScmKind::Added)
    }

    fn removed(&self) -> Color {
        git_color(ScmKind::Deleted)
    }

    fn tint(&self, kind: Option<LineKind>) -> (Color, Color) {
        let pct = if t().dark { 26.0 } else { 30.0 };
        match kind {
            Some(LineKind::Added) => (t().diff_added_background, mix_alpha(self.added(), pct, 255)),
            Some(LineKind::Removed) => (
                t().diff_removed_background,
                mix_alpha(self.removed(), pct, 255),
            ),
            _ => (Color::TRANSPARENT, Color::TRANSPARENT),
        }
    }

    /// Wrapped chunks of `line` when wrap is on; measured once and reused for the row height.
    fn wrap_chunks(&self, line: Option<usize>) -> Option<Vec<String>> {
        if !self.wrap {
            return None;
        }
        Some(DiffView::chunks(&self.diff.lines[line?].text, self.cols))
    }

    /// The wrapped text of a line. Unwrapped code is drawn by [`Ctx::lanes`] instead, so the
    /// row only keeps its place.
    fn code(&self, line: usize, wrapped: Option<Vec<String>>, budget: f32) -> El {
        if !self.wrap {
            return col().size(Size::Fixed(budget), Size::Fixed(self.diff.line_h));
        }
        let text = &self.diff.lines[line].text;
        let chunks = wrapped.unwrap_or_else(|| DiffView::chunks(text, self.cols));
        let height = chunks.len().max(1) as f32 * self.diff.line_h;
        let mut stack = col()
            .size(Size::Fixed(budget), Size::Fixed(height))
            .gap(0.0);
        let syntax = Syntax::of(self.diff.line_path(line));
        let mut carry = self.carry(line);
        let mut start = 0;
        for chunk in chunks {
            stack = stack.child(self.chunk(line, &chunk, start, carry, budget));
            start += chunk.chars().count();
            carry = syntax.advance(carry, &chunk);
        }
        stack
    }

    fn carry(&self, line: usize) -> Carry {
        self.diff.carry.get(line).copied().unwrap_or_default()
    }

    /// One drawn piece of a line starting at column `start`, with its changed words marked.
    fn chunk(&self, line: usize, chunk: &str, start: usize, carry: Carry, width: f32) -> El {
        let kind = self.diff.lines[line].kind;
        if kind == LineKind::Meta {
            let text = El::mono(lumen_core::visible::reveal(chunk), 11.0, dim())
                .italic()
                .size(Size::Fixed(width), Size::Fixed(LINE_H));
            return self.in_row(text, width);
        }
        let filtered = !self.diff.filter_admits(line);
        let lang = file_lang(self.diff.line_path(line));
        let mut el = code_line_el_carried(chunk, lang, carry, CODE_SIZE, LINE_H)
            .size(Size::Fixed(width), Size::Fixed(LINE_H));
        let color = if kind == LineKind::Added {
            self.added()
        } else {
            self.removed()
        };
        let len = chunk.chars().count();
        for range in self.diff.intra.get(&line).into_iter().flatten() {
            let (a, b) = (range.start.max(start), range.end.min(start + len));
            if a >= b {
                continue;
            }
            let x = |col: usize| {
                let upto: String = chunk.chars().take(col - start).collect();
                if upto.is_empty() {
                    0.0
                } else {
                    code_line_width(&upto, lang, CODE_SIZE)
                }
            };
            let left = x(a);
            el = el.child(
                row()
                    .size(
                        Size::Fixed((x(b) - left).max(2.0)),
                        Size::Fixed(LINE_H - 2.0),
                    )
                    .radius(RADIUS_SM)
                    .fill(mix_alpha(color, 30.0, 255))
                    .absolute(left, 1.0),
            );
        }
        if filtered {
            // Left in place for context, faded so the chosen author's lines stand out.
            el = el.child(
                row()
                    .size(Size::Fixed(width), Size::Fixed(LINE_H))
                    .fill(mix_alpha(inspector_surface(), 65.0, 255))
                    .absolute(0.0, 0.0),
            );
        }
        self.in_row(el, width)
    }

    /// A 20px text line centred in a code row: the line box keeps its height in a taller row.
    fn in_row(&self, text: El, width: f32) -> El {
        if self.diff.line_h <= LINE_H {
            return text;
        }
        col()
            .size(Size::Fixed(width), Size::Fixed(self.diff.line_h))
            .justify(Justify::Center)
            .child(text)
    }

    /// The unwrapped code of the rows of `window`: one sideways scroller per column, so every
    /// line of a side moves together while the gutters stay put.
    fn lanes(&self, window: std::ops::Range<usize>, top: f32, height: f32) -> Vec<El> {
        if self.wrap {
            return Vec::new();
        }
        let split = self.diff.shown_layout() == DiffLayout::Split;
        let half_w = ((self.width - 1.0) / 2.0).floor();
        // (name, x, width) of each column of code.
        let columns: Vec<(&str, f32, f32)> = if split {
            vec![
                (
                    "old",
                    self.gutter + self.author_w + 8.0,
                    half_w - self.gutter - self.author_w - 8.0,
                ),
                (
                    "new",
                    half_w + 1.0 + self.gutter + self.author_w + 8.0,
                    self.width - half_w - 1.0 - self.gutter - self.author_w - 8.0,
                ),
            ]
        } else {
            let x = self.gutter * 2.0 + 16.0 + self.author_w;
            vec![("all", x, self.width - x - 8.0)]
        };
        // Lines longer than this are cut: shaping a minified file's single line costs a frame.
        const MAX_SHOWN: usize = 2000;
        // Highlighted segments lay out a little wider than plain mono text.
        let longest = self.diff.max_cols.min(MAX_SHOWN) as f32 * self.char_w * 1.1 + 32.0;
        columns
            .into_iter()
            .enumerate()
            .map(|(side, (name, x, width))| {
                let width = width.max(20.0);
                let content_w = longest.max(width);
                let mut content = col().size(Size::Fixed(content_w), Size::Fixed(height));
                for index in window.clone() {
                    let line = match self.diff.rows[index] {
                        DiffRow::Line(i) => Some(i),
                        DiffRow::Pair(a, b) => [a, b][side.min(1)],
                        _ => None,
                    };
                    let Some(line) = line else {
                        continue;
                    };
                    let mut text = self.diff.lines[line].text.replace('\t', "    ");
                    if let Some((at, _)) = text.char_indices().nth(MAX_SHOWN) {
                        text.truncate(at);
                        text.push('…');
                    }
                    let code = self.chunk(line, &text, 0, self.carry(line), content_w);
                    let y = self.diff.row_top(index) - top;
                    // Not pressable: a press falls through to the row underneath, which is the
                    // one control (and the one accessible name) for the line.
                    let cell = row()
                        .size(Size::Fixed(content_w), Size::Fixed(self.diff.line_h))
                        .key(format!("{}{index}|{name}", self.key_prefix))
                        .child(code);
                    content = content.child(cell.absolute(0.0, y));
                }
                col()
                    .key(format!("{}hx.{name}.{}", self.key_prefix, self.diff.path))
                    .scroll_x()
                    .scroll_content_width(content_w)
                    .scrollbar(ScrollbarStyle {
                        overlay: true,
                        ..ScrollbarStyle::default()
                    })
                    .size(Size::Fixed(width), Size::Fixed(height))
                    .clip()
                    .child(content)
                    .absolute(x, 0.0)
            })
            .collect()
    }

    fn file_row(&self, index: usize) -> El {
        let Some(file) = self.diff.files.get(index) else {
            return row().size(Size::Fixed(self.width), Size::Fixed(HUNK_H));
        };
        let mut label = file.path.clone();
        if file.binary {
            label.push_str(" · ");
            label.push_str(&tr("inspector.diff.binary"));
        }
        let shown = fit_path_tail(&label, FS_TINY, (self.width - 24.0).max(40.0));
        let key = format!("scm.diff.file.{index}");
        let hovered = is_hovered(self.state, &key);
        crate::view::widgets::press::Pressable::new(key, label)
            .rest(mix_alpha(
                t().accent,
                if hovered { 100.0 } else { 60.0 },
                255,
            ))
            .build(
                row()
                    .size(Size::Fixed(self.width), Size::Fixed(HUNK_H))
                    .align(Align::Center)
                    .padding(edges(8.0, 0.0, 8.0, 0.0))
                    .child(
                        El::text(shown, FS_TINY, fg_text())
                            .medium()
                            .size(Size::Grow(1.0), Size::Fixed(16.0)),
                    ),
                move |s: &mut State| s.diff_open_file_of_all(index),
            )
    }

    fn number(&self, n: Option<u32>, bg: Color, height: f32) -> El {
        let w = self.gutter;
        let digits = self.diff.number_digits;
        let mut shown = String::with_capacity(digits);
        match n {
            Some(n) => {
                let _ = write!(shown, "{n:>digits$}", digits = digits);
            }
            None => shown.extend(std::iter::repeat_n(' ', digits)),
        }
        let pad = (self.diff.line_h - 16.0) / 2.0;
        // A one-line cell of a taller row centres its number; a wrapped one keeps it on top.
        let foot = if height > LINE_H && height <= self.diff.line_h {
            pad
        } else {
            0.0
        };
        row()
            .size(Size::Fixed(w), Size::Fixed(height))
            .fill(bg)
            .padding(edges(0.0, pad, 8.0, foot))
            .justify(Justify::End)
            .align(Align::Start)
            .child(
                El::mono(
                    shown,
                    11.0,
                    crate::view::inspector::diff_preview::number_ink(bg),
                )
                .size(Size::Auto, Size::Fixed(16.0)),
            )
    }

    fn selected(&self, line: usize) -> bool {
        self.diff.selected == Some(line)
    }

    /// Screen-reader name of a diff row: the change kind and the line text.
    fn row_label(&self, line: Option<usize>) -> String {
        let Some(line) = line.and_then(|line| self.diff.lines.get(line)) else {
            return tr("inspector.diff.row_blank");
        };
        let id = match line.kind {
            LineKind::Added => "inspector.diff.row_added",
            LineKind::Removed => "inspector.diff.row_removed",
            LineKind::Context => "inspector.diff.row_context",
            LineKind::Meta => return tr("inspector.diff.row_meta"),
        };
        let text: String = lumen_core::visible::reveal(&line.text)
            .chars()
            .take(120)
            .collect();
        tr_args(id, &[("text", Arg::Str(&text))])
    }

    /// The author of a changed line, when the diff has authorship to show.
    fn author(&self, line: usize) -> Option<LineAuthor> {
        self.diff.author_of(line)
    }

    fn row_shell(&self, index: usize, line: Option<usize>, height: f32) -> El {
        let key = format!("{}{index}", self.key_prefix);
        let mut shell = row()
            .size(Size::Fixed(self.width), Size::Fixed(height))
            .key(key)
            .label(diff_author::row_label(
                self.row_label(line),
                line.and_then(|line| self.author(line)),
            ));
        if let Some(line) = line.filter(|_| !self.readonly) {
            shell = shell
                .role("button")
                .on_press(move |s: &mut State| s.diff_select_line(line));
        }
        shell
    }

    fn add_button(&self, index: usize, line: usize, x: f32) -> Option<El> {
        if self.readonly {
            return None;
        }
        let key = format!("{}{index}", self.key_prefix);
        if !row_hovered(self.state, &key) {
            return None;
        }
        let add_key = format!("{key}|add-note");
        let hovered = is_hovered(self.state, &add_key);
        Some(
            crate::view::widgets::controls::icon_button(
                self.state,
                IconButtonSpec::new(
                    &add_key,
                    &tr("inspector.diff.add_review_note"),
                    icons::svg(AppIcon::Plus),
                )
                .chip(14.0)
                .icon_size(ICON_XS)
                .ink(t().primary_foreground)
                .fill(if hovered {
                    t().primary
                } else {
                    mix_alpha(t().primary, 85.0, 255)
                })
                .radius(RADIUS_CHIP),
                move |s: &mut State| s.note_open_press(line),
            )
            .absolute(x - 5.0, (self.diff.line_h - 24.0) / 2.0),
        )
    }

    /// Whether `line` lies inside the range of a saved note.
    fn in_note_range(&self, line: usize) -> bool {
        let Some(code) = self.diff.lines.get(line) else {
            return false;
        };
        self.notes.iter().any(|n| {
            n.is_range()
                && match n.side {
                    NoteSide::Old => {
                        code.kind == LineKind::Removed
                            && code.old.is_some_and(|o| o >= n.line && o <= n.end)
                    }
                    NoteSide::New => {
                        code.kind != LineKind::Removed
                            && code.new.is_some_and(|o| o >= n.line && o <= n.end)
                    }
                }
        })
    }

    fn selection_bar(&self, line: usize, height: f32) -> Option<El> {
        let ranged = self.diff.in_draft_range(line) || self.in_note_range(line);
        let cursor = self.selected(line);
        (cursor || ranged).then(|| {
            let bar = row()
                .size(Size::Fixed(2.0), Size::Fixed(height))
                .fill(if cursor {
                    t().ring
                } else {
                    mix_alpha(t().primary, 70.0, 255)
                });
            // The cursor tints its whole row; a bar alone reads as a stray mark.
            let mut mark = row().size(Size::Fixed(self.width), Size::Fixed(height));
            if cursor {
                mark = mark.fill(fg_u8(crate::view::theme::ALPHA_HOVER));
            }
            mark.child(bar).absolute(0.0, 0.0)
        })
    }

    /// The place text of a note or draft: one line, or a range of lines.
    fn place_text(&self, side: NoteSide, first: u32, last: u32, draft: bool) -> String {
        let range = last > first;
        let id = match (draft, side, range) {
            (true, NoteSide::Old, false) => "inspector.diff.draft_old",
            (true, NoteSide::New, false) => "inspector.diff.draft_new",
            (false, NoteSide::Old, false) => "inspector.diff.note_old",
            (false, NoteSide::New, false) => "inspector.diff.note_new",
            (true, NoteSide::Old, true) => "inspector.diff.draft_range_old",
            (true, NoteSide::New, true) => "inspector.diff.draft_range_new",
            (false, NoteSide::Old, true) => "inspector.diff.note_range_old",
            (false, NoteSide::New, true) => "inspector.diff.note_range_new",
        };
        if range {
            tr_args(
                id,
                &[
                    ("a", Arg::Usize(first as usize)),
                    ("b", Arg::Usize(last as usize)),
                ],
            )
        } else {
            tr_args(id, &[("n", Arg::Usize(first as usize))])
        }
    }

    /// The quoted code of a range note: a muted block with a left rule, one mono line per line.
    fn quote_block(&self, quote: &str, inner: f32) -> Option<El> {
        let lines: Vec<&str> = quote.lines().collect();
        if lines.is_empty() {
            return None;
        }
        let budget = (inner - 14.0).max(40.0);
        let cols = (budget / mono_width("0", 11.0).max(1.0)).floor().max(4.0) as usize;
        let height = lines.len() as f32 * QUOTE_LINE_H;
        let mut block = col().size(Size::Fixed(budget), Size::Fixed(height));
        for line in lines {
            let shown: String = if line.chars().count() > cols {
                let mut cut: String = line.chars().take(cols.saturating_sub(1)).collect();
                cut.push('…');
                cut
            } else {
                line.to_owned()
            };
            block = block.child(
                El::mono(shown, 11.0, muted()).size(Size::Fixed(budget), Size::Fixed(QUOTE_LINE_H)),
            );
        }
        Some(
            row()
                .size(Size::Fixed(inner), Size::Fixed(height))
                .gap(6.0)
                .child(
                    row()
                        .size(Size::Fixed(2.0), Size::Fixed(height))
                        .fill(mix_alpha(t().muted_foreground, 60.0, 255)),
                )
                .child(block),
        )
    }

    fn inline_row(&self, index: usize, line_index: usize) -> El {
        let line = &self.diff.lines[line_index];
        let shown = self.diff.filter_admits(line_index);
        let (bg, gutter_bg) = self.tint(shown.then_some(line.kind));
        let text_x = self.gutter * 2.0 + 16.0 + self.author_w;
        let chunks = self.wrap_chunks(Some(line_index));
        let height = chunks.as_deref().map_or(self.diff.line_h, |chunks| {
            chunks.len().max(1) as f32 * self.diff.line_h
        });
        let marker = match line.kind {
            LineKind::Added => "+",
            LineKind::Removed => "−",
            _ => " ",
        };
        let marker_color = match line.kind {
            LineKind::Added => self.added(),
            LineKind::Removed => self.removed(),
            _ => dim(),
        };
        let marker_color = if shown { marker_color } else { dim() };
        let mut el = self
            .row_shell(index, Some(line_index), height)
            .fill(bg)
            .clip()
            .child(self.number(line.old, gutter_bg, height))
            .child(self.number(line.new, gutter_bg, height))
            .children((self.author_w > 0.0).then(|| {
                let key = format!("{}{index}", self.key_prefix);
                diff_author::mark(self.author(line_index), &key, "new", height)
            }))
            .child(
                self.in_row(
                    El::mono(marker, CODE_SIZE, marker_color)
                        .size(Size::Fixed(16.0), Size::Fixed(LINE_H))
                        .padding(edges(4.0, 0.0, 0.0, 0.0)),
                    16.0,
                ),
            )
            .child(self.code(line_index, chunks, (self.width - text_x - 8.0).max(20.0)));
        if let Some(mark) = self.selection_bar(line_index, height) {
            el = el.child(mark);
        }
        if line.kind != LineKind::Meta
            && let Some(add) = self.add_button(index, line_index, 1.0)
        {
            el = el.child(add);
        }
        el
    }

    fn half(
        &self,
        line_index: Option<usize>,
        chunks: Option<Vec<String>>,
        side: NoteSide,
        index: usize,
        w: f32,
        height: f32,
    ) -> El {
        let Some(i) = line_index else {
            // Nothing on this side: a filler, like Monaco's blank alignment rows.
            return row()
                .size(Size::Fixed(w), Size::Fixed(height))
                .fill(fg_u8(ALPHA_ROW_HOVER));
        };
        let line = &self.diff.lines[i];
        let kind = match (side, line.kind) {
            (NoteSide::Old, LineKind::Removed) | (NoteSide::New, LineKind::Added) => {
                Some(line.kind)
            }
            _ => None,
        };
        // Context sits on both sides; only a changed line has an author.
        let author = kind.and_then(|_| self.author(i));
        let (bg, gutter_bg) = self.tint(kind.filter(|_| self.diff.filter_admits(i)));
        let number = match side {
            NoteSide::Old => line.old,
            NoteSide::New => line.new,
        };
        row()
            .size(Size::Fixed(w), Size::Fixed(height))
            .fill(bg)
            .clip()
            .child(self.number(number, gutter_bg, height))
            .children((self.author_w > 0.0).then(|| {
                let key = format!("{}{index}", self.key_prefix);
                let side = if side == NoteSide::Old { "old" } else { "new" };
                diff_author::mark(author, &key, side, height)
            }))
            .child(
                row()
                    .size(
                        Size::Fixed((w - self.gutter - self.author_w).max(10.0)),
                        Size::Fixed(height),
                    )
                    .clip()
                    .padding(edges(8.0, 0.0, 0.0, 0.0))
                    .child(self.code(
                        i,
                        chunks,
                        (w - self.gutter - self.author_w - 12.0).max(20.0),
                    )),
            )
    }

    fn split_row(&self, index: usize, left: Option<usize>, right: Option<usize>) -> El {
        let half_w = ((self.width - 1.0) / 2.0).floor();
        let line = right.or(left);
        let left_chunks = self.wrap_chunks(left);
        let right_chunks = self.wrap_chunks(right);
        let row_height = |chunks: Option<&[String]>| {
            chunks.map_or(self.diff.line_h, |chunks| {
                chunks.len().max(1) as f32 * self.diff.line_h
            })
        };
        let height = row_height(left_chunks.as_deref()).max(row_height(right_chunks.as_deref()));
        let mut el = self
            .row_shell(index, line, height)
            .child(self.half(left, left_chunks, NoteSide::Old, index, half_w, height))
            .child(
                row()
                    .size(Size::Fixed(1.0), Size::Fixed(height))
                    .fill(divider_strong()),
            )
            .child(self.half(
                right,
                right_chunks,
                NoteSide::New,
                index,
                self.width - half_w - 1.0,
                height,
            ));
        if let Some(mark) = line.and_then(|l| self.selection_bar(l, height)) {
            el = el.child(mark);
        }
        let removed_only = right.is_none();
        if let Some(l) = line.filter(|l| self.diff.lines[*l].kind != LineKind::Meta) {
            let x = if removed_only { 1.0 } else { half_w + 2.0 };
            if let Some(add) = self.add_button(index, l, x) {
                el = el.child(add);
            }
        }
        el
    }

    fn fold_row(&self, start: usize, end: usize) -> El {
        let count = end.saturating_sub(start);
        let label = tr_args("inspector.diff.fold", &[("n", Arg::Usize(count))]);
        let key = format!("scm.diff.fold.{start}");
        let hovered = is_hovered(self.state, &key);
        let label_w = text_width(&label, FS_TINY, false) + 2.0;
        crate::view::widgets::press::Pressable::new(key, label.clone())
            .rest(if hovered {
                mix_alpha(t().accent, 60.0, 255)
            } else {
                mix_alpha(t().callout_note, 10.0, 255)
            })
            .build(
                row()
                    .size(Size::Fixed(self.width), Size::Fixed(FOLD_H))
                    .align(Align::Center)
                    .child(
                        El::text(label, FS_TINY, muted())
                            .medium()
                            .size(Size::Fixed(label_w), Size::Fixed(16.0))
                            .absolute(12.0, 4.0),
                    ),
                move |s: &mut State| s.diff_expand_fold(start),
            )
    }

    fn hunk_row(&self, hunk: usize) -> El {
        let h = &self.diff.hunks[hunk];
        let key = format!("scm.diff.hunk.{hunk}");
        let mut actions = row().gap(4.0).align(Align::Center);
        let mut actions_w = 0.0_f32;
        if self.diff.hunk_actions_allowed() {
            let small = |label: &str, suffix: &str, destructive: bool| {
                let k = format!("{key}|{suffix}");
                let hovered = is_hovered(self.state, &k);
                let w = text_width(label, FS_MICRO, true) + 14.0;
                let el = crate::view::widgets::press::Pressable::new(k, label)
                    .frame(row())
                    .size(Size::Fixed(w), Size::Fixed(24.0))
                    .border(over(t().input, inspector_surface()), 1.0)
                    .fill(if hovered {
                        mix_alpha(t().input, 50.0, t().input.a)
                    } else {
                        Color::TRANSPARENT
                    })
                    .radius(RADIUS_SM)
                    .center()
                    .child(
                        El::text(
                            label,
                            FS_MICRO,
                            if destructive {
                                t().destructive
                            } else {
                                fg_text()
                            },
                        )
                        .medium()
                        .size(
                            Size::Fixed(text_width(label, FS_MICRO, false) + 1.0),
                            Size::Fixed(LINE_H_MICRO),
                        ),
                    );
                (el, w)
            };
            match self.diff.source {
                DiffSource::Unstaged => {
                    let (discard, w1) = small(&tr("inspector.diff.discard"), "discard-hunk", true);
                    let (stage, w2) = small(&tr("inspector.diff.stage"), "stage-hunk", false);
                    actions = actions
                        .child(
                            discard
                                .on_press(move |s: &mut State| s.diff_request_discard_hunk(hunk)),
                        )
                        .child(stage.on_press(move |s: &mut State| s.diff_stage_hunk(hunk)));
                    actions_w = w1 + w2 + 4.0;
                }
                DiffSource::Staged => {
                    let (unstage, w) = small(&tr("inspector.diff.unstage"), "unstage-hunk", false);
                    actions = actions
                        .child(unstage.on_press(move |s: &mut State| s.diff_unstage_hunk(hunk)));
                    actions_w = w;
                }
                _ => {}
            }
        }
        let counts = format!("+{} −{}", h.added, h.removed);
        let counts_w = text_width(&counts, FS_MICRO, false) + 1.0;
        let budget = (self.width - 16.0 - counts_w - actions_w - 16.0).max(30.0);
        let max = (budget / mono_width("0", 11.0).max(1.0)).floor().max(4.0) as usize;
        let header: String = if h.header.chars().count() > max {
            let mut cut: String = h.header.chars().take(max - 1).collect();
            cut.push('…');
            cut
        } else {
            h.header.clone()
        };
        row()
            .size(Size::Fixed(self.width), Size::Fixed(HUNK_H))
            .fill(mix_alpha(t().callout_note, 12.0, 255))
            .padding(edges(8.0, 0.0, 8.0, 0.0))
            .gap(8.0)
            .align(Align::Center)
            .child(El::mono(header, 11.0, muted()).size(Size::Grow(1.0), Size::Fixed(16.0)))
            .child(
                El::text(counts, FS_MICRO, muted())
                    .size(Size::Fixed(counts_w), Size::Fixed(LINE_H_MICRO)),
            )
            .child(actions.size(Size::Fixed(actions_w), Size::Fixed(24.0)))
    }

    fn card_shell(&self, height: f32) -> El {
        col()
            .size(Size::Fixed(self.width - 16.0), Size::Fixed(height))
            .fill(mix_alpha(t().muted_foreground, 10.0, 255))
            .border(over(t().border, inspector_surface()), 1.0)
            .radius(RADIUS_MD)
            .padding(edges(8.0, 4.0, 8.0, 4.0))
    }

    fn note_card(&self, index: usize) -> El {
        let Some(note) = self.notes.get(index) else {
            return row().size(Size::Fixed(self.width), Size::Fixed(NOTE_H));
        };
        let id = note.id;
        let mut place = self.place_text(note.side, note.line, note.last_line(), false);
        if note.sent {
            place.push_str(&tr("inspector.diff.note_sent"));
        }
        let first = note.body.lines().next().unwrap_or("");
        let body = fit_text(first, FS_TINY + 0.5, self.width - 16.0 - 16.0 - 8.0, false);
        let del_key = format!("scm.diff.note.{id}|note-delete");
        let extra = self.diff.note_extra.get(index).copied().unwrap_or(0.0);
        let quote = self.quote_block(&note.quote, self.width - 16.0 - 16.0);
        let mut card = self.card_shell(NOTE_H - 8.0 + extra).gap(2.0).child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(24.0))
                .align(Align::Center)
                .child(
                    El::text(place, FS_MICRO, muted())
                        .size(Size::Grow(1.0), Size::Fixed(LINE_H_MICRO)),
                )
                .child(
                    glyph_button(
                        self.state,
                        &format!("scm.diff.note.{id}|note-resolve"),
                        icons::svg(AppIcon::CircleCheck),
                        &tr(if note.resolved {
                            "git.review_note.reopen"
                        } else {
                            "git.review_note.resolve"
                        }),
                        11.0,
                        if note.resolved { green() } else { muted() },
                    )
                    .size(Size::Fixed(24.0), Size::Fixed(24.0))
                    .on_press(move |s: &mut State| s.note_toggle_resolved(id)),
                )
                .child(
                    glyph_button(
                        self.state,
                        &format!("scm.diff.note.{id}|note-edit"),
                        glyphs::PENCIL,
                        &tr("inspector.diff.edit_note"),
                        11.0,
                        muted(),
                    )
                    .size(Size::Fixed(24.0), Size::Fixed(24.0))
                    .on_press(move |s: &mut State| s.note_edit(id)),
                )
                .child(
                    glyph_button(
                        self.state,
                        &del_key,
                        glyphs::TRASH,
                        &tr("inspector.diff.delete_note"),
                        11.0,
                        muted(),
                    )
                    .size(Size::Fixed(24.0), Size::Fixed(24.0))
                    .on_press(move |s: &mut State| s.note_delete(id)),
                ),
        );
        if let Some(quote) = quote {
            card = card
                .child(quote)
                .child(row().size(Size::Fixed(1.0), Size::Fixed(4.0)));
        }
        card = card.child(
            El::text(body, FS_TINY + 0.5, fg_text()).size(Size::Grow(1.0), Size::Fixed(16.0)),
        );
        row()
            .size(Size::Fixed(self.width), Size::Fixed(NOTE_H + extra))
            .padding(edges(8.0, 4.0, 8.0, 4.0))
            .child(card)
    }

    fn draft_card(&self) -> El {
        let Some(draft) = self.diff.draft else {
            return row().size(Size::Fixed(self.width), Size::Fixed(DRAFT_H));
        };
        let place = self.place_text(draft.side, draft.number, draft.end_number, true);
        let inner = self.width - 16.0 - 16.0;
        let quote_text = self.diff.range_quote(draft.side, draft.from, draft.line);
        let extra = self.diff.draft_extra;
        let quote = self.quote_block(&quote_text, inner);
        let empty = self
            .state
            .scm_field(ScmField::Note)
            .text()
            .trim()
            .is_empty();
        let add_label = if draft.edit.is_some() {
            tr("inspector.diff.save_note")
        } else {
            tr("inspector.diff.add_note")
        };
        let add_hover = is_hovered(self.state, "scm.note.add") && !empty;
        let cancel_hover = is_hovered(self.state, "scm.note.cancel");
        let mut card = self.card_shell(DRAFT_H - 8.0 + extra).gap(4.0).child(
            El::text(place, FS_MICRO, muted()).size(Size::Grow(1.0), Size::Fixed(LINE_H_MICRO)),
        );
        if let Some(quote) = quote {
            card = card.child(quote);
        }
        let card = card
            .child(scm_text_field(
                self.state,
                ScmField::Note,
                inner,
                46.0,
                2,
                &tr("inspector.diff.note_placeholder"),
                &tr("inspector.diff.note_review"),
            ))
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(24.0))
                    .gap(6.0)
                    .justify(Justify::End)
                    .align(Align::Center)
                    .child(
                        crate::view::widgets::press::Pressable::new(
                            "scm.note.cancel",
                            tr("inspector.diff.cancel"),
                        )
                        .rest(if cancel_hover {
                            t().accent
                        } else {
                            Color::TRANSPARENT
                        })
                        .build(
                            row()
                                .size(Size::Fixed(56.0), Size::Fixed(24.0))
                                .radius(RADIUS_MD)
                                .center()
                                .child(
                                    El::text(tr("inspector.diff.cancel"), FS_TINY, muted())
                                        .medium()
                                        .fit_content(),
                                ),
                            |s: &mut State| s.note_cancel(),
                        ),
                    )
                    .child(
                        crate::view::widgets::press::Pressable::new(
                            "scm.note.add",
                            add_label.clone(),
                        )
                        .rest(if empty {
                            mix_alpha(t().primary, 40.0, 255)
                        } else if add_hover {
                            mix_alpha(t().primary, 90.0, 255)
                        } else {
                            t().primary
                        })
                        .build(
                            row()
                                .size(Size::Fixed(68.0), Size::Fixed(24.0))
                                .radius(RADIUS_MD)
                                .center()
                                .child(
                                    El::text(add_label.clone(), FS_TINY, t().primary_foreground)
                                        .medium()
                                        .fit_content(),
                                ),
                            |s: &mut State| s.note_submit(),
                        ),
                    ),
            );
        row()
            .size(Size::Fixed(self.width), Size::Fixed(DRAFT_H + extra))
            .padding(edges(8.0, 4.0, 8.0, 4.0))
            .child(card)
    }
}

/// The rows of a diff that is not the open one (a file of the pull request page), laid out at
/// their full height; only the rows meeting `[top, top + height)` are built. Rows only show.
pub(in crate::view) fn embedded_rows(
    state: &State,
    diff: &DiffView,
    width: f32,
    key_prefix: &str,
    top: f32,
    height: f32,
) -> El {
    let char_w = mono_width("0", CODE_SIZE).max(1.0);
    let gutter = (mono_width("0", 11.0).max(1.0) * diff.number_digits as f32 + 16.0).ceil();
    let author_w = author_width(diff);
    let inline_budget = (width - (gutter * 2.0 + 16.0 + author_w) - 8.0).max(20.0);
    let half_budget = (((width - 1.0) / 2.0).floor() - gutter - author_w - 12.0).max(20.0);
    let cols = match diff.layout {
        DiffLayout::Inline => (inline_budget / char_w).floor().max(8.0) as usize,
        DiffLayout::Split => (half_budget / char_w).floor().max(8.0) as usize,
    };
    let ctx = Ctx {
        state,
        diff,
        width,
        char_w,
        gutter,
        author_w,
        cols,
        wrap: false,
        notes: Vec::new(),
        key_prefix,
        readonly: true,
    };
    let mut canvas = col()
        .size(Size::Fixed(width), Size::Fixed(diff.content_h()))
        .clip();
    let window = diff.window(top, height);
    let (code_rows, other_rows): (Vec<usize>, Vec<usize>) = window
        .clone()
        .partition(|&index| matches!(diff.rows[index], DiffRow::Line(_) | DiffRow::Pair(..)));
    for index in code_rows {
        let el = match diff.rows[index] {
            DiffRow::Line(i) => ctx.inline_row(index, i),
            DiffRow::Pair(a, b) => ctx.split_row(index, a, b),
            _ => continue,
        };
        canvas = canvas.child(el.absolute(0.0, diff.row_top(index)));
    }
    for lane in ctx.lanes(window, 0.0, diff.content_h()) {
        canvas = canvas.child(lane);
    }
    for index in other_rows {
        let el = match diff.rows[index] {
            DiffRow::Hunk(h) => ctx.hunk_row(h),
            DiffRow::Fold(start, end) => ctx.fold_row(start, end),
            DiffRow::File(f) => ctx.file_row(f),
            _ => continue,
        };
        canvas = canvas.child(el.absolute(0.0, diff.row_top(index)));
    }
    canvas
}
