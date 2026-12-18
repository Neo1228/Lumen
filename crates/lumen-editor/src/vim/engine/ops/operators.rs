//! What operators do to a span: delete, change, yank, shift, case, indent; paste, join, replace
//! and the visual-mode wrappers.

use super::super::super::register::{Kind, Reg};
use super::super::super::{Mode, VisualKind};
use super::super::normal::Op;
use super::super::{Cx, Dot, Pending, Vim, VisualShape, insert};
use super::paste::{delete_span, paste_content, shape_of};
use super::spans::{
    Span, include_folds, indent_columns, indent_of, leading_blank, lines_in, mark_lines, mark_span,
    promote_linewise, rot13, span_text, toggle, visual_spans,
};

impl Vim {
    pub(in crate::vim::engine) fn run_op(
        &mut self,
        op: Op,
        span: Span,
        cursor: usize,
        cx: &mut Cx<'_>,
    ) {
        let span = include_folds(cx.buf, span, op);
        let register = self.pending.register;
        let plus = self.opts.unnamed_plus;
        let (first_line, last_line) = (
            cx.buf.line_of(span.start),
            cx.buf
                .line_of(span.end.saturating_sub(usize::from(span.end > span.start))),
        );
        match op {
            Op::Fold => {
                let last = cx.buf.line_of(span.end.saturating_sub(1).max(span.start));
                cx.buf.fold_create(cx.buf.line_of(span.start), last);
                cx.buf.cursor = cursor.min(cx.buf.len());
            }
            Op::Yank => {
                mark_span(cx.buf, &span);
                let content = span_text(cx.buf, &span);
                let lines = lines_in(cx.buf, &span);
                let block = content.kind == Kind::Block;
                self.regs.yank(register, content, cx.host, plus);
                if lines > 2 {
                    self.message = Some(if block {
                        format!("block of {lines} lines yanked")
                    } else {
                        format!("{lines} lines yanked")
                    });
                }
                cx.buf.cursor = if span.linewise {
                    cursor
                } else {
                    span.start.min(cx.buf.len())
                };
                if let Some(first) = span.rows.as_ref().and_then(|rows| rows.first()) {
                    cx.buf.cursor = first.start;
                }
            }
            Op::Delete | Op::Change => {
                let span = if op == Op::Delete && !self.visual_op {
                    promote_linewise(cx.buf, span)
                } else {
                    span
                };
                let content = span_text(cx.buf, &span);
                let lines = lines_in(cx.buf, &span);
                self.regs
                    .delete(register, content, span.numbered, cx.host, plus);
                if op == Op::Change {
                    self.change_span(&span, cx);
                } else {
                    delete_span(cx.buf, &span);
                    let at = if span.linewise {
                        cx.buf.line_start(span.start.min(cx.buf.len()))
                    } else {
                        span.start.min(cx.buf.len())
                    };
                    cx.buf.set_mark('[', at);
                    cx.buf.set_mark(']', at);
                    if lines > 2 {
                        self.message = Some(format!("{lines} fewer lines"));
                    }
                }
            }
            Op::ShiftRight | Op::ShiftLeft => {
                let times = self.shift_times.max(1);
                self.shift(&span, op == Op::ShiftRight, times, cx);
                mark_lines(cx.buf, first_line, last_line);
            }
            Op::Indent => {
                self.reindent(&span, cx);
                mark_lines(cx.buf, first_line, last_line);
            }
            Op::Lower | Op::Upper | Op::Toggle | Op::Rot13 => {
                let transform = |text: &str| -> String {
                    match op {
                        Op::Lower => text.to_lowercase(),
                        Op::Upper => text.to_uppercase(),
                        Op::Toggle => text.chars().map(toggle).collect(),
                        _ => text.chars().map(rot13).collect(),
                    }
                };
                let rows = span
                    .rows
                    .clone()
                    .unwrap_or_else(|| std::iter::once(span.start..span.end).collect());
                for row in rows.iter().rev() {
                    let old = cx.buf.text[row.clone()].to_owned();
                    let new = transform(&old);
                    if new != old {
                        cx.buf.replace(row.clone(), &new);
                    }
                }
                mark_span(cx.buf, &span);
                cx.buf.cursor = if span.linewise {
                    cursor
                } else {
                    span.start.min(cx.buf.len())
                };
                if let Some(first) = rows.first().filter(|_| span.rows.is_some()) {
                    cx.buf.cursor = first.start;
                }
            }
        }
        self.shift_times = 1;
    }

    fn change_span(&mut self, span: &Span, cx: &mut Cx<'_>) {
        if let Some(rows) = &span.rows {
            let first_line = cx.buf.line_of(rows[0].start);
            let col = cx.buf.column(rows[0].start);
            let last_line = cx.buf.line_of(rows[rows.len() - 1].start);
            for row in rows.iter().rev() {
                cx.buf.delete(row.clone());
            }
            cx.buf.cursor = cx.buf.at_column(cx.buf.offset_of_line(first_line), col);
            self.enter_insert(cx, false);
            self.insert.block = Some(insert::BlockInsert {
                left: col,
                first_line,
                last_line,
                col,
                append: false,
                to_end: false,
            });
            return;
        }
        if span.linewise {
            let first = cx.buf.line_text(span.start).to_owned();
            let keep = if self.opts.autoindent {
                leading_blank(&first).len()
            } else {
                0
            };
            let stop = if cx.buf.text[..span.end].ends_with('\n') {
                span.end - 1
            } else {
                span.end
            };
            let from = span.start + keep;
            if stop > from {
                cx.buf.delete(from..stop);
            }
            cx.buf.cursor = from;
        } else {
            cx.buf.delete(span.start..span.end);
            cx.buf.cursor = span.start;
        }
        self.enter_insert(cx, false);
    }

    fn shift(&mut self, span: &Span, right: bool, times: usize, cx: &mut Cx<'_>) {
        let (sw, ts, expand) = (
            self.opts.shift_width(),
            self.opts.tabstop.max(1),
            self.opts.expandtab,
        );
        if let Some(rows) = &span.rows {
            // A block shifts only the text right of its left edge.
            for row in rows.iter().rev() {
                let at = row.start;
                if right {
                    if cx.buf.line_end(at) > at {
                        cx.buf.insert(at, &indent_of(sw * times, expand, ts));
                    }
                } else {
                    let blanks = cx.buf.text[at..cx.buf.line_end(at)]
                        .chars()
                        .take(sw * times)
                        .take_while(|c| *c == ' ' || *c == '\t')
                        .count();
                    cx.buf.delete(at..at + blanks);
                }
            }
            cx.buf.cursor = rows.first().map_or(0, |r| r.start);
            return;
        }
        let range = span.start..span.end.max(span.start);
        let starts = cx.buf.line_starts_in(range);
        for start in starts.iter().rev() {
            let line = cx.buf.line_text(*start).to_owned();
            let current = leading_blank(&line).len();
            let cols = indent_columns(&line, ts);
            if right && line.is_empty() {
                continue;
            }
            let target = if right {
                cols + sw * times
            } else {
                cols.saturating_sub(sw * times)
            };
            let new_indent = indent_of(target, expand, ts);
            cx.buf.replace(*start..*start + current, &new_indent);
        }
        let first = starts.first().copied().unwrap_or(0);
        cx.buf.cursor = cx.buf.first_nonblank(first);
        if starts.len() > 2 {
            self.message = Some(format!(
                "{} lines {}ed {times} time{}",
                starts.len(),
                if right { ">" } else { "<" },
                if times == 1 { "" } else { "s" }
            ));
        }
    }

    /// `=`: re-indent lines the way Vim's C-indenting does for plain code: a block opened by `{`
    /// indents its lines one 'shiftwidth', a line that starts with `}` goes back one level.
    fn reindent(&mut self, span: &Span, cx: &mut Cx<'_>) {
        let (sw, ts, expand) = (
            self.opts.shift_width(),
            self.opts.tabstop.max(1),
            self.opts.expandtab,
        );
        let starts = cx.buf.line_starts_in(span.start..span.end.max(span.start));
        let Some(&first) = starts.first() else {
            return;
        };
        // Open blocks before the first line.
        let braces = |text: &str| -> isize {
            let mut depth = 0isize;
            let mut quote: Option<char> = None;
            let mut escaped = false;
            for c in text.chars() {
                if escaped {
                    escaped = false;
                    continue;
                }
                match (quote, c) {
                    (Some(_), '\\') => escaped = true,
                    (Some(q), c) if c == q => quote = None,
                    (Some(_), _) => {}
                    (None, '"' | '\'') => quote = Some(c),
                    (None, '{') => depth += 1,
                    (None, '}') => depth -= 1,
                    _ => {}
                }
            }
            depth
        };
        let mut depth = braces(&cx.buf.text[..first]).max(0);
        let first_line = cx.buf.line_of(first);
        for (index, _) in starts.iter().enumerate() {
            // Lines are found by number: an earlier line's new indent moves the later offsets.
            let start = &cx.buf.offset_of_line(first_line + index);
            let line = cx.buf.line_text(*start).to_owned();
            let trimmed = line.trim_start();
            if trimmed.is_empty() {
                continue;
            }
            let level = if trimmed.starts_with('}') {
                depth.saturating_sub(1)
            } else {
                depth
            };
            let current = leading_blank(&line).len();
            cx.buf.replace(
                *start..*start + current,
                &indent_of(level.max(0) as usize * sw, expand, ts),
            );
            depth = (depth + braces(trimmed)).max(0);
        }
        cx.buf.cursor = cx.buf.first_nonblank(first);
    }

    /// `p` / `P` / `gp` / `gP`.
    pub(in crate::vim::engine) fn paste(
        &mut self,
        register: Option<char>,
        before: bool,
        count: usize,
        cursor_after: bool,
        cx: &mut Cx<'_>,
    ) {
        let Some(content) = self.regs.get(register, cx.host, self.opts.unnamed_plus) else {
            self.message = Some(format!(
                "E353: Nothing in register {}",
                register.unwrap_or('"')
            ));
            return;
        };
        paste_content(cx.buf, &content, before, count, cursor_after);
    }

    /// `]p` / `[p` / `]P` / `[P`: put lines with their indent changed to the cursor line's.
    pub(in crate::vim::engine) fn paste_indented(
        &mut self,
        register: Option<char>,
        before: bool,
        count: usize,
        cx: &mut Cx<'_>,
    ) {
        let Some(content) = self.regs.get(register, cx.host, self.opts.unnamed_plus) else {
            self.message = Some(format!(
                "E353: Nothing in register {}",
                register.unwrap_or('"')
            ));
            return;
        };
        let content = if content.kind == Kind::Line {
            let (ts, expand) = (self.opts.tabstop.max(1), self.opts.expandtab);
            let here = cx.buf.line_start(cx.buf.cursor);
            let wanted = indent_columns(cx.buf.line_text(here), ts);
            let mut diff: Option<isize> = None;
            let mut text = String::new();
            for line in content.text.split_inclusive('\n') {
                let body = line.strip_suffix('\n').unwrap_or(line);
                if body.is_empty() {
                    text.push_str(line);
                    continue;
                }
                let cols = indent_columns(body, ts) as isize;
                let target = match diff {
                    None => {
                        diff = Some(wanted as isize - cols);
                        wanted
                    }
                    Some(shift) => (cols + shift).max(0) as usize,
                };
                text.push_str(&indent_of(target, expand, ts));
                text.push_str(body.trim_start_matches([' ', '\t']));
                text.push('\n');
            }
            Reg::lines(text)
        } else {
            content
        };
        paste_content(cx.buf, &content, before, count, false);
    }

    pub(in crate::vim::engine) fn visual_operator(&mut self, op: Op, cx: &mut Cx<'_>) {
        let Some(visual) = self.visual else {
            self.cancel_pending();
            return;
        };
        let spans = visual_spans(cx.buf, visual);
        let first = spans.first().cloned().unwrap_or(0..0);
        let last = spans.last().cloned().unwrap_or(0..0);
        let span = match visual.kind {
            VisualKind::Char => Span::chars(first.start, first.end),
            VisualKind::Line => Span::lines(first.start, first.end),
            VisualKind::Block => Span {
                rows: Some(spans),
                ..Span::chars(first.start, last.end)
            },
        };
        let shape = shape_of(cx.buf, visual, &span);
        let start = first.start;
        self.shift_times = self.count_or_one();
        self.leave_visual_keep(cx);
        cx.buf.cursor = start;
        self.visual_op = true;
        self.run_op(op, span, start, cx);
        self.visual_op = false;
        self.complete_visual(op.changes(), shape);
    }

    /// `X D Y S R C` in Visual mode work on whole lines (blocks: to the end of each line).
    pub(in crate::vim::engine) fn visual_linewise_op(
        &mut self,
        op: Op,
        to_end: bool,
        cx: &mut Cx<'_>,
    ) {
        if to_end && let Some(visual) = self.visual.as_mut() {
            visual.to_end = true;
            self.visual_operator(op, cx);
            return;
        }
        if let Some(visual) = self.visual.as_mut() {
            visual.kind = VisualKind::Line;
        }
        self.visual_operator(op, cx);
    }

    pub(in crate::vim::engine) fn complete_visual_public(
        &mut self,
        repeatable: bool,
        shape: VisualShape,
    ) {
        self.complete_visual(repeatable, shape);
    }

    fn complete_visual(&mut self, repeatable: bool, shape: VisualShape) {
        if repeatable && self.dotting == 0 {
            let dot = Dot {
                register: self.pending.register,
                count: None,
                keys: self.pending.keys.clone(),
                visual: Some(shape),
            };
            if matches!(self.mode, Mode::Insert | Mode::Replace) {
                self.dot_build = Some(dot);
            } else {
                self.dot = Some(dot);
            }
        }
        self.pending = Pending::default();
    }

    pub(in crate::vim::engine) fn visual_join(&mut self, spaces: bool, cx: &mut Cx<'_>) {
        let Some(visual) = self.visual else {
            return;
        };
        let spans = visual_spans(cx.buf, visual);
        let (lo, hi) = (
            spans.first().map_or(0, |s| s.start),
            spans.last().map_or(0, |s| s.end),
        );
        let lines = cx.buf.line_starts_in(lo..hi.max(lo)).len().max(2);
        self.leave_visual_keep(cx);
        cx.buf.cursor = lo;
        self.pending.count = Some(lines);
        self.join_lines(spaces, cx);
    }

    /// `J` / `gJ`: join `count` lines (at least two).
    pub(in crate::vim::engine) fn join_lines(&mut self, spaces: bool, cx: &mut Cx<'_>) {
        let count = self.count_or_one().max(2);
        let buf = &mut *cx.buf;
        let line = buf.line_of(buf.cursor);
        if line + 1 >= buf.line_count() {
            self.cancel_pending();
            return;
        }
        let mut cursor = buf.cursor;
        for _ in 1..count {
            let start = buf.line_start(buf.cursor);
            let end = buf.line_end(start);
            if end >= buf.len() || end + 1 > buf.last_line_start() && end + 1 >= buf.len() {
                break;
            }
            let next_start = end + 1;
            let next_end = buf.line_end(next_start);
            let next_line = &buf.text[next_start..next_end];
            let (skip, insert) = if spaces {
                let trimmed = next_line.trim_start_matches([' ', '\t']);
                let skip = next_line.len() - trimmed.len();
                let current = &buf.text[start..end];
                let gap = if trimmed.is_empty()
                    || trimmed.starts_with(')')
                    || current.is_empty()
                    || current.ends_with([' ', '\t'])
                {
                    ""
                } else {
                    " "
                };
                (skip, gap)
            } else {
                (0, "")
            };
            // Remove the line break and the next line's indent, then the gap goes in.
            buf.replace(end..next_start + skip, insert);
            cursor = if insert.is_empty() {
                end.saturating_sub(0)
            } else {
                end
            };
            buf.cursor = start;
        }
        let join_at = cursor.min(buf.len());
        buf.cursor = join_at;
        self.complete(true);
    }

    /// `r{char}`, in Normal (count characters) and Visual (every selected character) mode.
    pub(in crate::vim::engine) fn replace_chars(&mut self, ch: char, cx: &mut Cx<'_>) {
        let with = ch.to_string();
        if let Some(visual) = self.visual.filter(|_| matches!(self.mode, Mode::Visual(_))) {
            let spans = visual_spans(cx.buf, visual);
            let shape = shape_of(cx.buf, visual, &Span::chars(0, 0));
            let start = spans.first().map_or(0, |s| s.start);
            self.leave_visual_keep(cx);
            for span in spans.iter().rev() {
                let old = cx.buf.text[span.clone()].to_owned();
                let new: String = old
                    .chars()
                    .map(|c| {
                        if c == '\n' {
                            "\n".to_owned()
                        } else {
                            with.clone()
                        }
                    })
                    .collect();
                cx.buf.replace(span.clone(), &new);
            }
            cx.buf.cursor = start;
            self.complete_visual(true, shape);
            return;
        }
        let count = self.count_or_one();
        let from = cx.buf.cursor;
        let end = cx.buf.line_end(from);
        let mut stop = from;
        for _ in 0..count {
            if stop >= end {
                self.cancel_pending();
                return;
            }
            stop = cx.buf.next_offset(stop);
        }
        let newline = ch == '\n';
        let new = if newline {
            "\n".to_owned()
        } else {
            with.repeat(count)
        };
        if newline && self.opts.autoindent {
            // The new line takes this line's indent and drops the blanks that followed.
            let indent = leading_blank(cx.buf.line_text(cx.buf.line_start(from))).to_owned();
            let rest_blanks = cx.buf.text[stop..cx.buf.line_end(stop)].len()
                - cx.buf.text[stop..cx.buf.line_end(stop)]
                    .trim_start_matches([' ', '\t'])
                    .len();
            cx.buf
                .replace(from..stop + rest_blanks, &format!("\n{indent}"));
            cx.buf.cursor = from + 1 + indent.len();
            self.complete(true);
            return;
        }
        cx.buf.replace(from..stop, &new);
        cx.buf.cursor = if newline {
            from + 1
        } else {
            cx.buf.prev_offset(from + new.len())
        };
        self.complete(true);
    }

    /// `~`: toggle the case of `count` characters and move right.
    pub(in crate::vim::engine) fn toggle_chars(&mut self, cx: &mut Cx<'_>) {
        let count = self.count_or_one();
        let from = cx.buf.cursor;
        let end = cx.buf.line_end(from);
        if from >= end {
            self.cancel_pending();
            return;
        }
        let mut stop = from;
        for _ in 0..count {
            if stop >= end {
                break;
            }
            stop = cx.buf.next_offset(stop);
        }
        let new: String = cx.buf.text[from..stop].chars().map(toggle).collect();
        cx.buf.replace(from..stop, &new);
        cx.buf.cursor = from + new.len();
        self.complete(true);
    }

    /// Visual `p` / `P`: replace the selection with a register.
    pub(in crate::vim::engine) fn visual_paste(
        &mut self,
        register: Option<char>,
        keep_registers: bool,
        cx: &mut Cx<'_>,
    ) {
        let Some(visual) = self.visual else {
            return;
        };
        let content = self.regs.get(register, cx.host, self.opts.unnamed_plus);
        let spans = visual_spans(cx.buf, visual);
        let first = spans.first().cloned().unwrap_or(0..0);
        let last = spans.last().cloned().unwrap_or(0..0);
        let span = match visual.kind {
            VisualKind::Char => Span::chars(first.start, first.end),
            VisualKind::Line => Span::lines(first.start, first.end),
            VisualKind::Block => Span {
                rows: Some(spans),
                ..Span::chars(first.start, last.end)
            },
        };
        let to_end = span.end >= cx.buf.len();
        self.leave_visual_keep(cx);
        let removed = span_text(cx.buf, &span);
        // `P` keeps the registers as they are; `p` fills the unnamed one with what was replaced.
        if !keep_registers {
            self.regs
                .delete(None, removed, false, cx.host, self.opts.unnamed_plus);
        }
        delete_span(cx.buf, &span);
        let Some(content) = content else {
            return;
        };
        match (visual.kind, content.kind) {
            (VisualKind::Line, Kind::Line) => {
                paste_content(cx.buf, &content, !to_end, 1, false);
            }
            (VisualKind::Line, _) => {
                let as_lines = Reg::lines(content.text);
                paste_content(cx.buf, &as_lines, !to_end, 1, false);
            }
            (_, Kind::Line) => {
                let at = first.start.min(cx.buf.len());
                cx.buf.insert(at, "\n");
                cx.buf.cursor = at + 1;
                paste_content(cx.buf, &content, true, 1, false);
            }
            _ => {
                cx.buf.cursor = first.start.min(cx.buf.len());
                paste_content(cx.buf, &content, true, 1, false);
            }
        }
    }
}
