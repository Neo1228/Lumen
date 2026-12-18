//! Visual-mode keys and selection helpers.

use super::super::super::{CmdKind, Mode, VimKey, VisualKind};
use super::super::{Cx, Vim, Visual, ops};
use super::{Await, Op};

impl Vim {
    /// Visual mode keys that are not shared with Normal mode.
    pub(in crate::vim::engine) fn visual_key(&mut self, key: VimKey, cx: &mut Cx<'_>) {
        if matches!(key, VimKey::Escape | VimKey::Ctrl('[')) {
            if self.pending.idle() {
                self.leave_visual(cx);
            } else {
                self.cancel_pending();
            }
            return;
        }
        if let Some(wait) = self.pending.awaiting.take() {
            self.pending.keys.push(key);
            self.continue_await(wait, key, cx);
            return;
        }
        if let VimKey::Char(digit @ '0'..='9') = key
            && self.start_count(digit)
        {
            return;
        }
        self.pending.keys.push(key);
        self.dispatch(key, cx, true);
    }

    pub(super) fn visual_command(&mut self, key: VimKey, cx: &mut Cx<'_>) {
        let count = self.count_or_one();
        let Mode::Visual(kind) = self.mode else {
            return;
        };
        match key {
            VimKey::Char('v') => self.switch_visual(VisualKind::Char, kind, cx),
            VimKey::Char('V') => self.switch_visual(VisualKind::Line, kind, cx),
            VimKey::Ctrl('v') => self.switch_visual(VisualKind::Block, kind, cx),
            VimKey::Char(ch @ ('o' | 'O')) => {
                if let Some(visual) = self.visual.as_mut() {
                    if ch == 'O' && kind == VisualKind::Block {
                        // The other corner on the same row: only the columns trade places.
                        let (al, ac) =
                            (cx.buf.line_of(visual.anchor), cx.buf.column(visual.anchor));
                        let (cl, cc) =
                            (cx.buf.line_of(cx.buf.cursor), cx.buf.column(cx.buf.cursor));
                        visual.anchor = cx.buf.at_column(cx.buf.offset_of_line(al), cc);
                        cx.buf.cursor = cx.buf.at_column(cx.buf.offset_of_line(cl), ac);
                    } else {
                        std::mem::swap(&mut visual.anchor, &mut cx.buf.cursor);
                    }
                }
                self.complete(false);
            }
            VimKey::Char('x') | VimKey::Delete => self.visual_operator(Op::Delete, cx),
            VimKey::Char('D') => self.visual_linewise_op(Op::Delete, kind == VisualKind::Block, cx),
            VimKey::Char('X') if kind == VisualKind::Block => self.visual_operator(Op::Delete, cx),
            VimKey::Char('Y') if kind == VisualKind::Block => self.visual_operator(Op::Yank, cx),
            VimKey::Char('X') => self.visual_linewise_op(Op::Delete, false, cx),
            VimKey::Char('Y') => self.visual_linewise_op(Op::Yank, false, cx),
            VimKey::Char('s') => self.visual_operator(Op::Change, cx),
            VimKey::Char('S' | 'R') => self.visual_linewise_op(Op::Change, false, cx),
            VimKey::Char('C') => self.visual_linewise_op(Op::Change, kind == VisualKind::Block, cx),
            VimKey::Char('u') => self.visual_operator(Op::Lower, cx),
            VimKey::Char('U') => self.visual_operator(Op::Upper, cx),
            VimKey::Char('~') => self.visual_operator(Op::Toggle, cx),
            VimKey::Char('J') => self.visual_join(true, cx),
            VimKey::Char('r') => self.pending.awaiting = Some(Await::ReplaceChar),
            VimKey::Char(ch @ ('p' | 'P')) => {
                let register = self.pending.register;
                self.visual_paste(register, ch == 'P', cx);
                self.complete(true);
            }
            VimKey::Char('I') | VimKey::Char('A') if kind == VisualKind::Block => {
                let shape = self
                    .visual
                    .map(|visual| ops::shape_of_visual(cx.buf, visual));
                self.block_insert(key == VimKey::Char('A'), cx);
                match shape {
                    Some(shape) => self.complete_visual_public(true, shape),
                    None => self.complete(true),
                }
            }
            VimKey::Char('I') | VimKey::Char('A') => {
                // Charwise/linewise: insert at the start (I) or after the end (A) of the selection.
                let (start, end) = ops::visual_bounds(cx.buf, self.visual);
                self.leave_visual_keep(cx);
                cx.buf.cursor = if key == VimKey::Char('A') { end } else { start };
                self.enter_insert(cx, false);
                self.complete(true);
            }
            VimKey::Char(':') => {
                // `:` acts like an operator: the cursor goes to the start of the selection.
                let (start, _) = ops::visual_bounds(cx.buf, self.visual);
                self.leave_visual(cx);
                cx.buf.cursor = start.min(cx.buf.len());
                self.begin_cmdline(CmdKind::Ex, cx);
                self.cmdline.text.push_str("'<,'>");
            }
            VimKey::Char('*' | '#') => self.search_word(key == VimKey::Char('*'), true, cx),
            VimKey::Char('m') => self.pending.awaiting = Some(Await::SetMark),
            VimKey::Ctrl(ch @ ('a' | 'x')) => self.visual_increment(ch == 'x', false, cx),
            VimKey::Ctrl('d' | 'u') => self.scroll_half(key == VimKey::Ctrl('d'), cx),
            VimKey::PageDown | VimKey::PageUp | VimKey::Ctrl('f' | 'b') => {
                self.scroll_page(matches!(key, VimKey::PageDown | VimKey::Ctrl('f')), cx)
            }
            _ => {
                let _ = count;
                self.cancel_pending();
            }
        }
    }

    pub(super) fn scroll_half(&mut self, down: bool, cx: &mut Cx<'_>) {
        // `'scroll'` is half the window height (`:help CTRL-D`).
        let rows = (cx.host.view().rows / 2).max(1);
        self.scroll_rows(down, rows, cx);
    }

    pub(in crate::vim::engine) fn scroll_page(&mut self, down: bool, cx: &mut Cx<'_>) {
        // A page keeps one row of context (`:help CTRL-F`).
        let rows = cx.host.view().rows.saturating_sub(1).max(1);
        self.scroll_rows(down, rows, cx);
    }

    /// Move the cursor over `rows` screen rows, a wrapped line counting all of its rows, and at
    /// least one line.
    pub(super) fn scroll_rows(&mut self, down: bool, rows: usize, cx: &mut Cx<'_>) {
        let last = cx.buf.line_count().saturating_sub(1);
        let mut line = cx.buf.line_of(cx.buf.cursor);
        let mut start = cx.buf.line_start(cx.buf.cursor);
        let from = line;
        let mut used = 0;
        let height = |start: usize| cx.host.line_rows(cx.buf.line_text(start)).max(1);
        if down {
            while line < last && used + height(start) <= rows {
                used += height(start);
                start = cx.buf.line_end(start) + 1;
                line += 1;
            }
            if line == from && line < last {
                start = cx.buf.line_end(start) + 1;
            }
        } else {
            while line > 0 {
                let before = cx.buf.line_start(start - 1);
                if used + height(before) > rows {
                    break;
                }
                used += height(before);
                start = before;
                line -= 1;
            }
            if line == from && line > 0 {
                start = cx.buf.line_start(start - 1);
            }
        }
        let column = self.goal.unwrap_or_else(|| cx.buf.column(cx.buf.cursor));
        cx.buf.cursor = cx
            .buf
            .at_column(start, column)
            .min(cx.buf.last_char_of_line(start).max(start));
        self.complete(false);
    }

    pub(super) fn start_visual(&mut self, kind: VisualKind, cx: &mut Cx<'_>) {
        self.mode = Mode::Visual(kind);
        self.visual = Some(Visual {
            anchor: cx.buf.cursor,
            kind,
            to_end: false,
        });
        self.complete(false);
    }

    pub(super) fn switch_visual(&mut self, to: VisualKind, from: VisualKind, cx: &mut Cx<'_>) {
        if to == from {
            self.leave_visual(cx);
            return;
        }
        self.mode = Mode::Visual(to);
        if let Some(visual) = self.visual.as_mut() {
            visual.kind = to;
        }
        self.complete(false);
    }

    /// Leave Visual mode and remember the selection for `gv` and the `'<` `'>` marks.
    pub(in crate::vim::engine) fn leave_visual(&mut self, cx: &mut Cx<'_>) {
        self.leave_visual_keep(cx);
        self.complete(false);
    }

    pub(in crate::vim::engine) fn leave_visual_keep(&mut self, cx: &mut Cx<'_>) {
        if let (Mode::Visual(kind), Some(visual)) = (self.mode, self.visual.take()) {
            let (a, b) = (visual.anchor, cx.buf.cursor);
            self.last_visual = Some((kind, b >= a));
            let (lo, hi) = (a.min(b), a.max(b));
            if kind == VisualKind::Line {
                // A linewise selection spans whole lines: `'<` at column 0, `'>` at the end.
                cx.buf.set_mark('<', cx.buf.line_start(lo));
                cx.buf.set_mark('>', cx.buf.line_start(hi));
                cx.buf.marks.gt_at_line_end = true;
            } else {
                cx.buf.set_mark('<', lo);
                cx.buf.set_mark('>', hi);
                cx.buf.marks.gt_at_line_end = false;
            }
        }
        self.mode = Mode::Normal;
    }

    pub(super) fn reselect(&mut self, cx: &mut Cx<'_>) {
        let (Some((kind, forward)), Some(lo), Some(hi)) =
            (self.last_visual, cx.buf.mark('<'), cx.buf.mark('>'))
        else {
            self.cancel_pending();
            return;
        };
        let hi = if kind == VisualKind::Line && cx.buf.marks.gt_at_line_end {
            cx.buf.last_char_of_line(hi)
        } else {
            hi
        };
        let (anchor, cursor) = if forward { (lo, hi) } else { (hi, lo) };
        self.mode = Mode::Visual(kind);
        self.visual = Some(Visual {
            anchor: anchor.min(cx.buf.len()),
            kind,
            to_end: false,
        });
        cx.buf.cursor = cursor.min(cx.buf.len());
        self.complete(false);
    }
}
