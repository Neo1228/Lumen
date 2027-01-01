//! The diff rows drawn for the visible window.

use super::*;
use crate::view::theme::{
    ALPHA_ROW_HOVER, CONTROL_COMPACT, FS_CAPTION, FS_SMALL, ICON_SM, LINE_H_SMALL, RADIUS_SM,
    RADIUS_XS, SPACE_3XL, SPACE_MD, SPACE_XL, SPACE_XS, dim, fg_text, inspector_surface, over,
};

pub(in crate::view::inspector) fn message(width: f32, height: f32, text: &str, detail: &str) -> El {
    let mut body = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(SPACE_XL, SPACE_3XL, SPACE_XL, 0.0))
        .gap(SPACE_XS)
        .child(
            El::text(text, FS_SMALL, fg_text())
                .medium()
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        );
    for line in wrap_to_width(detail, FS_CAPTION, (width - 32.0).max(80.0), false)
        .into_iter()
        .take(8)
    {
        body = body.child(
            El::text(line, FS_CAPTION, muted()).size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        );
    }
    body
}

pub(super) fn body(state: &State, diff: &DiffView, width: f32, height: f32) -> El {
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
                return super::super::diff_image::image_diff_panel(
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
    let gutter = (mono_width("0", FS_CAPTION).max(1.0) * diff.number_digits as f32 + 16.0).ceil();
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
                header_height(diff, width)
                    + 1.0
                    + summary_h
                    + y
                    + 3.0 * SPACE_XS
                    + LINE_H_SMALL
                    + diff.draft_extra,
                (width - 32.0).max(40.0),
                48.0,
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

pub(super) struct Ctx<'a> {
    pub(super) state: &'a State,
    pub(super) diff: &'a DiffView,
    pub(super) width: f32,
    pub(super) char_w: f32,
    pub(super) gutter: f32,
    /// Width of the authorship marker column.
    pub(super) author_w: f32,
    pub(super) cols: usize,
    pub(super) wrap: bool,
    pub(super) notes: Vec<&'a crate::state::ReviewNote>,
    /// Key prefix of the rows (several diffs share a page).
    pub(super) key_prefix: &'a str,
    /// Rows only show: no line selection and no note buttons.
    pub(super) readonly: bool,
}

impl Ctx<'_> {
    pub(super) fn added(&self) -> Color {
        git_color(ScmKind::Added)
    }

    pub(super) fn removed(&self) -> Color {
        git_color(ScmKind::Deleted)
    }

    pub(super) fn tint(&self, kind: Option<LineKind>) -> (Color, Color) {
        let pct = if t().dark { 26.0 } else { 30.0 };
        match kind {
            Some(LineKind::Added) => (t().diff_added, mix_alpha(self.added(), pct, 255)),
            Some(LineKind::Removed) => (t().diff_removed, mix_alpha(self.removed(), pct, 255)),
            _ => (Color::TRANSPARENT, Color::TRANSPARENT),
        }
    }

    /// Wrapped chunks of `line` when wrap is on; measured once and reused for the row height.
    pub(super) fn wrap_chunks(&self, line: Option<usize>) -> Option<Vec<String>> {
        if !self.wrap {
            return None;
        }
        Some(DiffView::chunks(&self.diff.lines[line?].text, self.cols))
    }

    /// The wrapped text of a line. Unwrapped code is drawn by [`Ctx::lanes`] instead, so the
    /// row only keeps its place.
    pub(super) fn code(&self, line: usize, wrapped: Option<Vec<String>>, budget: f32) -> El {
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

    pub(super) fn carry(&self, line: usize) -> Carry {
        self.diff.carry.get(line).copied().unwrap_or_default()
    }

    /// One drawn piece of a line starting at column `start`, with its changed words marked.
    pub(super) fn chunk(
        &self,
        line: usize,
        chunk: &str,
        start: usize,
        carry: Carry,
        width: f32,
    ) -> El {
        let kind = self.diff.lines[line].kind;
        if kind == LineKind::Meta {
            let text = El::mono(lumen_core::visible::reveal(chunk), FS_CAPTION, dim())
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
    pub(super) fn in_row(&self, text: El, width: f32) -> El {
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
    pub(super) fn lanes(&self, window: std::ops::Range<usize>, top: f32, height: f32) -> Vec<El> {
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

    pub(super) fn file_row(&self, index: usize) -> El {
        let Some(file) = self.diff.files.get(index) else {
            return row().size(Size::Fixed(self.width), Size::Fixed(HUNK_H));
        };
        let mut label = file.path.clone();
        if file.binary {
            label.push_str(" · ");
            label.push_str(&tr("inspector.diff.binary"));
        }
        let shown = fit_path_tail(&label, FS_CAPTION, (self.width - 24.0).max(40.0));
        let key = format!("scm.diff.file.{index}");
        let hovered = is_hovered(self.state, &key);
        crate::view::widgets::press::Pressable::new(key, label)
            .rest(mix_alpha(
                t().selected,
                if hovered { 100.0 } else { 60.0 },
                255,
            ))
            .build(
                row()
                    .size(Size::Fixed(self.width), Size::Fixed(HUNK_H))
                    .align(Align::Center)
                    .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                    .child(
                        El::text(shown, FS_CAPTION, fg_text())
                            .medium()
                            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                    ),
                move |s: &mut State| s.diff_open_file_of_all(index),
            )
    }

    pub(super) fn number(&self, n: Option<u32>, bg: Color, height: f32) -> El {
        let w = self.gutter;
        let digits = self.diff.number_digits;
        let mut shown = String::with_capacity(digits);
        match n {
            Some(n) => {
                let _ = write!(shown, "{n:>digits$}");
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
            .padding(edges(0.0, pad, SPACE_MD, foot))
            .justify(Justify::End)
            .align(Align::Start)
            .child(
                El::mono(
                    shown,
                    FS_CAPTION,
                    crate::view::inspector::diff_preview::number_ink(bg),
                )
                .size(Size::Auto, Size::Fixed(LINE_H_SMALL)),
            )
    }

    pub(super) fn selected(&self, line: usize) -> bool {
        self.diff.selected == Some(line)
    }

    /// Screen-reader name of a diff row: the change kind and the line text.
    pub(super) fn row_label(&self, line: Option<usize>) -> String {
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
    pub(super) fn author(&self, line: usize) -> Option<LineAuthor> {
        self.diff.author_of(line)
    }

    pub(super) fn row_shell(&self, index: usize, line: Option<usize>, height: f32) -> El {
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

    pub(super) fn add_button(&self, index: usize, line: usize, x: f32) -> Option<El> {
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
                .icon_size(ICON_SM)
                .ink(t().on_accent)
                .fill(if hovered {
                    t().accent
                } else {
                    mix_alpha(t().accent, 85.0, 255)
                })
                .radius(RADIUS_XS),
                move |s: &mut State| s.note_open_press(line),
            )
            .absolute(x - 5.0, (self.diff.line_h - 24.0) / 2.0),
        )
    }

    pub(super) fn inline_row(&self, index: usize, line_index: usize) -> El {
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
                        .padding(edges(SPACE_XS, 0.0, 0.0, 0.0)),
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

    pub(super) fn half(
        &self,
        line_index: Option<usize>,
        chunks: Option<Vec<String>>,
        side: NoteSide,
        index: usize,
        w: f32,
        height: f32,
    ) -> El {
        let Some(i) = line_index else {
            // Nothing on this side: a blank filler row, so that both sides stay aligned.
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
                    .padding(edges(SPACE_MD, 0.0, 0.0, 0.0))
                    .child(self.code(
                        i,
                        chunks,
                        (w - self.gutter - self.author_w - 12.0).max(20.0),
                    )),
            )
    }

    pub(super) fn split_row(&self, index: usize, left: Option<usize>, right: Option<usize>) -> El {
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

    pub(super) fn fold_row(&self, start: usize, end: usize) -> El {
        let count = end.saturating_sub(start);
        let label = tr_args("inspector.diff.fold", &[("n", Arg::Usize(count))]);
        let key = format!("scm.diff.fold.{start}");
        let hovered = is_hovered(self.state, &key);
        let label_w = crate::view::text::text_width_px_weight(
            &label,
            FS_CAPTION,
            lumen_framework::FontWeight::Medium,
        ) + 1.0;
        crate::view::widgets::press::Pressable::new(key, label.clone())
            .rest(if hovered {
                mix_alpha(t().selected, 60.0, 255)
            } else {
                mix_alpha(t().info, 10.0, 255)
            })
            .build(
                row()
                    .size(Size::Fixed(self.width), Size::Fixed(FOLD_H))
                    .align(Align::Center)
                    .child(
                        El::text(label, FS_CAPTION, muted())
                            .medium()
                            .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL))
                            .absolute(12.0, 4.0),
                    ),
                move |s: &mut State| s.diff_expand_fold(start),
            )
    }

    pub(super) fn hunk_row(&self, hunk: usize) -> El {
        let h = &self.diff.hunks[hunk];
        let key = format!("scm.diff.hunk.{hunk}");
        let mut actions = row().gap(SPACE_XS).align(Align::Center);
        let mut actions_w = 0.0_f32;
        if self.diff.hunk_actions_allowed() {
            let small = |label: &str, suffix: &str, destructive: bool| {
                let k = format!("{key}|{suffix}");
                let hovered = is_hovered(self.state, &k);
                let w = text_width(label, FS_CAPTION, true) + 14.0;
                let el = crate::view::widgets::press::Pressable::new(k, label)
                    .frame(row())
                    .size(Size::Fixed(w), Size::Fixed(CONTROL_COMPACT))
                    .border(over(t().border_raised, inspector_surface()), 1.0)
                    .fill(if hovered {
                        mix_alpha(t().wash, 50.0, t().wash.a)
                    } else {
                        Color::TRANSPARENT
                    })
                    .radius(RADIUS_SM)
                    .center()
                    .child(
                        El::text(
                            label,
                            FS_CAPTION,
                            if destructive { t().danger } else { fg_text() },
                        )
                        .medium()
                        .size(
                            Size::Fixed(text_width(label, FS_CAPTION, false) + 1.0),
                            Size::Fixed(LINE_H_SMALL),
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
        let counts_w = text_width(&counts, FS_CAPTION, false) + 1.0;
        let budget = (self.width - 16.0 - counts_w - actions_w - 16.0).max(30.0);
        let max = (budget / mono_width("0", FS_CAPTION).max(1.0))
            .floor()
            .max(4.0) as usize;
        let header: String = if h.header.chars().count() > max {
            let mut cut: String = h.header.chars().take(max - 1).collect();
            cut.push('…');
            cut
        } else {
            h.header.clone()
        };
        row()
            .size(Size::Fixed(self.width), Size::Fixed(HUNK_H))
            .fill(mix_alpha(t().info, 12.0, 255))
            .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
            .gap(SPACE_MD)
            .align(Align::Center)
            .child(
                El::mono(header, FS_CAPTION, muted())
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
            )
            .child(
                El::text(counts, FS_CAPTION, muted())
                    .size(Size::Fixed(counts_w), Size::Fixed(LINE_H_SMALL)),
            )
            .child(actions.size(Size::Fixed(actions_w), Size::Fixed(CONTROL_COMPACT)))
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
    let gutter = (mono_width("0", FS_CAPTION).max(1.0) * diff.number_digits as f32 + 16.0).ceil();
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
