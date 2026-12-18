//! Motions and text objects of Normal mode: `z` folds and scrolls, brackets, `g`, `f`/`t` and
//! the object prefixes.

use super::super::super::fold::FoldLevel;
use super::super::super::motion::{self, Motion, MotionCtx};
use super::super::super::object;
use super::super::super::sentence;
use super::super::super::{Mode, ScrollTo, VimEvent, VisualKind};
use super::super::{Cx, Pending, Vim, Visual, ops};
use super::{Await, Op};

impl Vim {
    /// The key after `z`: scrolling and folds.
    pub(super) fn z_key(&mut self, ch: char, cx: &mut Cx<'_>) {
        let count = self.count_or_one();
        let line = cx.buf.line_of(cx.buf.cursor);
        match ch {
            'z' | '.' | 't' | '\r' | 'b' | '-' => {
                if self.pending.count.is_none() && matches!(ch, '\r' | '.' | '-') {
                    cx.buf.cursor = cx.buf.first_nonblank(cx.buf.line_start(cx.buf.cursor));
                }
                if self.pending.count.is_some() {
                    // `{count}zt`: the line to scroll to, which the cursor goes to as well.
                    let last = cx.buf.line_count().saturating_sub(1);
                    let target_line = (count - 1).min(last);
                    if target_line != line {
                        cx.buf.set_pcmark(cx.buf.cursor);
                    }
                    let at = cx.buf.offset_of_line(target_line);
                    cx.buf.cursor = if matches!(ch, '\r' | '.' | '-') {
                        cx.buf.first_nonblank(at)
                    } else {
                        cx.buf.at_column(at, cx.buf.column(cx.buf.cursor))
                    };
                }
                let target = match ch {
                    'z' | '.' => ScrollTo::Center,
                    't' | '\r' => ScrollTo::Top,
                    _ => ScrollTo::Bottom,
                };
                self.events.push(VimEvent::Scroll(target));
            }
            'f' if self.pending.op.is_none() => {
                if matches!(self.mode, Mode::Visual(_)) {
                    self.fold_visual(cx);
                } else {
                    // `zf` waits for a motion, like an operator.
                    self.pending.op = Some(Op::Fold);
                    return;
                }
            }
            'F' => {
                let last = (line + count - 1).min(cx.buf.line_count().saturating_sub(1));
                cx.buf.fold_create(line, last);
            }
            'o' | 'c' => {
                for _ in 0..count {
                    cx.buf.fold_set(line, ch == 'o', false);
                }
            }
            'O' | 'C' => {
                cx.buf.fold_set(line, ch == 'O', true);
            }
            'a' | 'A' => {
                let closed = cx.buf.closed_fold(line).is_some();
                if ch == 'A' {
                    cx.buf.fold_set(line, closed, true);
                } else {
                    for _ in 0..count {
                        cx.buf.fold_set(line, closed, false);
                    }
                }
            }
            'v' => cx.buf.fold_reveal(line),
            'd' | 'D' => {
                if !cx.buf.fold_delete(line, ch == 'D') {
                    self.message = Some("E490: No fold found".into());
                }
            }
            'E' => cx.buf.fold_clear(),
            'R' => cx.buf.fold_level(FoldLevel::All),
            'M' => cx.buf.fold_level(FoldLevel::None),
            'r' => cx.buf.fold_level(FoldLevel::Less(count)),
            'm' => cx.buf.fold_level(FoldLevel::More(count)),
            'n' | 'N' | 'i' => cx.buf.fold_enable(match ch {
                'n' => Some(false),
                'N' => Some(true),
                _ => None,
            }),
            'j' | 'k' => match cx.buf.fold_move(line, true, ch == 'j', count) {
                Some(target) => {
                    cx.buf.set_pcmark(cx.buf.cursor);
                    cx.buf.cursor = cx.buf.offset_of_line(target);
                }
                None => {
                    self.cancel_pending();
                    return;
                }
            },
            _ => {}
        }
        self.complete(false);
    }

    /// `zf` in Visual mode: a fold over the selected lines.
    pub(super) fn fold_visual(&mut self, cx: &mut Cx<'_>) {
        let (start, end) = ops::visual_bounds(cx.buf, self.visual);
        let first = cx.buf.line_of(start);
        let last = cx.buf.line_of(end.saturating_sub(1).max(start));
        self.leave_visual_keep(cx);
        cx.buf.fold_create(first, last);
        cx.buf.cursor = cx.buf.offset_of_line(first);
    }

    /// The key after `[` or `]`.
    pub(super) fn bracket_key(&mut self, forward: bool, ch: char, cx: &mut Cx<'_>) {
        let motion = match ch {
            '(' | ')' if forward == (ch == ')') => Some(Motion::Unmatched {
                open: '(',
                close: ')',
                forward,
            }),
            '{' | '}' if forward == (ch == '}') => Some(Motion::Unmatched {
                open: '{',
                close: '}',
                forward,
            }),
            'z' => {
                let line = cx.buf.line_of(cx.buf.cursor);
                match cx.buf.fold_move(line, false, forward, self.count_or_one()) {
                    Some(target) => {
                        cx.buf.set_pcmark(cx.buf.cursor);
                        cx.buf.cursor = cx.buf.offset_of_line(target);
                        self.complete(false);
                    }
                    None => self.cancel_pending(),
                }
                return;
            }
            '[' | ']' => Some(Motion::Section {
                // `]]` and `[[` look for `{`; `][` and `[]` for `}`.
                brace: if forward == (ch == ']') { '{' } else { '}' },
                forward,
            }),
            _ => None,
        };
        if let Some(motion) = motion {
            self.run_motion(motion, cx);
            return;
        }
        if self.pending.op.is_some() {
            self.cancel_pending();
            return;
        }
        match ch {
            'p' | 'P' => {
                let count = self.count_or_one();
                let register = self.pending.register;
                // `]p` puts after like `p`; `[p`, `[P` and `]P` put before like `P`.
                let before = !(forward && ch == 'p');
                self.paste_indented(register, before, count, cx);
                self.complete(true);
            }
            _ => self.cancel_pending(),
        }
    }

    pub(super) fn g_key(&mut self, ch: char, cx: &mut Cx<'_>) {
        if let Some(op) = self.pending.op {
            if Op::from_g(ch) == Some(op) {
                self.double_op(op, cx);
                return;
            }
        } else if let Some(op) = Op::from_g(ch) {
            if matches!(self.mode, Mode::Visual(_)) {
                self.visual_operator(op, cx);
            } else {
                self.pending.op = Some(op);
            }
            return;
        }
        let motion = match ch {
            'g' => Some(Motion::FileStart),
            'e' => Some(Motion::WordEndBack { big: false }),
            'E' => Some(Motion::WordEndBack { big: true }),
            'j' => Some(Motion::Down),
            'k' => Some(Motion::Up),
            '_' => Some(Motion::LineEnd),
            '0' => Some(Motion::LineStart),
            '^' => Some(Motion::FirstNonBlank),
            '$' => Some(Motion::LineEnd),
            'm' | 'M' => None,
            _ => None,
        };
        if let Some(motion) = motion {
            self.run_motion(motion, cx);
            return;
        }
        if matches!(ch, '*' | '#') {
            self.search_word(ch == '*', false, cx);
            return;
        }
        if matches!(ch, 'n' | 'N') {
            self.search_object(ch == 'n', cx);
            return;
        }
        if self.pending.op.is_some() {
            self.cancel_pending();
            return;
        }
        match ch {
            'J' => self.join_lines(false, cx),
            '\'' | '`' => {
                self.pending.awaiting = Some(Await::GotoMark {
                    exact: ch == '`',
                    jump: false,
                });
            }
            ';' => self.change_list(-1, cx),
            ',' => self.change_list(1, cx),
            'v' => self.reselect(cx),
            'i' => {
                let at = cx.buf.mark('^').unwrap_or(cx.buf.cursor);
                cx.buf.cursor = at.min(cx.buf.len());
                self.enter_insert(cx, false);
                self.complete(true);
            }
            'I' => {
                cx.buf.cursor = cx.buf.line_start(cx.buf.cursor);
                self.enter_insert(cx, false);
                self.complete(true);
            }
            'p' | 'P' => {
                let count = self.count_or_one();
                let register = self.pending.register;
                self.paste(register, ch == 'P', count, true, cx);
                self.complete(true);
            }
            '*' | '#' => self.search_word(ch == '*', false, cx),
            '&' => {
                self.repeat_everywhere(cx);
                self.complete(false);
            }
            _ => self.cancel_pending(),
        }
    }

    /// `gn` / `gN`: the next (previous) match of the last search, selected in Visual mode, or
    /// what an operator works on.
    pub(super) fn search_object(&mut self, forward: bool, cx: &mut Cx<'_>) {
        let Some(search) = self.search.clone() else {
            self.message = Some("E35: No previous regular expression".into());
            self.cancel_pending();
            return;
        };
        let Ok(pattern) = self.finder(&search.pattern) else {
            self.cancel_pending();
            return;
        };
        let cursor = cx.buf.cursor;
        let found = if forward {
            pattern.next_by(&cx.buf.text, cursor, true, self.opts.wrapscan)
        } else {
            let after = cx.buf.next_offset(cursor).max(cursor + 1);
            pattern.previous_by(&cx.buf.text, after, false, self.opts.wrapscan)
        };
        let Some((found, _)) = found else {
            self.message = Some(format!("E486: Pattern not found: {}", search.pattern));
            self.cancel_pending();
            return;
        };
        let last = if found.end > found.start {
            cx.buf.prev_offset(found.end)
        } else {
            found.start
        };
        if let Some(op) = self.pending.op {
            let span = ops::Span::chars(found.start, found.end);
            self.run_op(op, span, found.start, cx);
            self.complete(op.changes());
            return;
        }
        let (anchor, head) = if forward {
            (found.start, last)
        } else {
            (last, found.start)
        };
        match (self.mode, self.visual.as_mut()) {
            (Mode::Visual(_), Some(visual)) => {
                // An existing selection grows to the match.
                if visual.anchor == cx.buf.cursor {
                    visual.anchor = anchor;
                }
            }
            _ => {
                self.mode = Mode::Visual(VisualKind::Char);
                self.visual = Some(Visual {
                    anchor,
                    kind: VisualKind::Char,
                    to_end: false,
                });
            }
        }
        cx.buf.cursor = head;
        self.no_highlight = false;
        self.pending = Pending::default();
    }

    /// `is` / `as`.
    pub(super) fn sentence_object(&mut self, around: bool, cx: &mut Cx<'_>) {
        let count = self.count_or_one();
        let anchor = match (self.mode, self.visual) {
            (Mode::Visual(_), Some(visual)) => Some(visual.anchor),
            _ => None,
        };
        let Some(found) = sentence::object(cx.buf, around, count, anchor) else {
            self.cancel_pending();
            return;
        };
        if let Mode::Visual(_) = self.mode {
            let visual = self.visual.get_or_insert(Visual {
                anchor: found.start,
                kind: VisualKind::Char,
                to_end: false,
            });
            visual.anchor = found.start;
            visual.kind = VisualKind::Char;
            self.mode = Mode::Visual(VisualKind::Char);
            cx.buf.cursor = found.end.min(cx.buf.len());
            self.pending = Pending::default();
            return;
        }
        let Some(op) = self.pending.op else {
            self.cancel_pending();
            return;
        };
        let landing = if found.inclusive {
            motion::Landing::inclusive(found.end)
        } else {
            motion::Landing::at(found.end)
        };
        let span = ops::span_for(cx.buf, found.start, landing, Motion::Left);
        self.run_op(op, span, found.start, cx);
        self.complete(op.changes());
    }

    pub(super) fn object_key(&mut self, ch: char, around: bool, cx: &mut Cx<'_>) {
        if ch == 's' {
            self.sentence_object(around, cx);
            return;
        }
        let count = self.count_or_one();
        if matches!(ch, 'w' | 'W')
            && let (Mode::Visual(_), Some(visual)) = (self.mode, self.visual)
            && visual.anchor != cx.buf.cursor
        {
            match object::extend_word(
                cx.buf,
                visual.anchor,
                cx.buf.cursor,
                around,
                count,
                ch == 'W',
            ) {
                Some(cursor) => {
                    cx.buf.cursor = cursor;
                    self.pending = Pending::default();
                }
                None => self.cancel_pending(),
            }
            return;
        }
        let mut found = object::select(cx.buf, ch, around, count);
        if ch == 't'
            && let Mode::Visual(_) = self.mode
        {
            // Tag blocks grow a selection by their own rules (and turn the selection charwise).
            let anchor = self.visual.map_or(cx.buf.cursor, |visual| visual.anchor);
            found = object::select_tag_visual(
                cx.buf,
                around,
                count,
                object::VisualSpan {
                    anchor,
                    cursor: cx.buf.cursor,
                },
            );
            if found.is_some() {
                self.mode = Mode::Visual(VisualKind::Char);
                if let Some(visual) = self.visual.as_mut() {
                    visual.kind = VisualKind::Char;
                }
            }
        }
        // In Visual mode with a selection, a block/quote/paragraph object grows it by one level.
        if let (Mode::Visual(_), Some(visual)) = (self.mode, self.visual)
            && visual.anchor != cx.buf.cursor
            && !matches!(ch, 'w' | 'W' | 't')
        {
            let (start, end) = ops::visual_bounds(cx.buf, Some(visual));
            let saved = cx.buf.cursor;
            cx.buf.cursor = start.min(cx.buf.len());
            found = (0..8usize).find_map(|extra| {
                let object = object::select(cx.buf, ch, around, count + extra)?;
                (object.range.start <= start
                    && object.range.end >= end
                    && object.range != (start..end))
                    .then_some(object)
            });
            cx.buf.cursor = saved;
        }
        let Some(found) = found else {
            self.cancel_pending();
            return;
        };
        if let Mode::Visual(kind) = self.mode {
            let visual = self.visual.get_or_insert(Visual {
                anchor: found.range.start,
                kind,
                to_end: false,
            });
            visual.anchor = found.range.start;
            let last = if found.range.end > found.range.start {
                cx.buf.prev_offset(found.range.end)
            } else {
                found.range.start
            };
            cx.buf.cursor = if found.linewise {
                cx.buf.line_start(last)
            } else {
                last
            };
            if found.linewise {
                self.mode = Mode::Visual(VisualKind::Line);
                visual.kind = VisualKind::Line;
            }
            self.pending = Pending::default();
            return;
        }
        let Some(op) = self.pending.op else {
            self.cancel_pending();
            return;
        };
        let span = if found.linewise {
            ops::Span::lines(found.range.start, found.range.end)
        } else {
            ops::Span::chars(found.range.start, found.range.end)
        };
        self.run_op(op, span, found.range.start, cx);
        self.complete(op.changes());
    }

    /// Resolve `motion` and either move the cursor or hand the span to the pending operator.
    pub(in crate::vim::engine) fn run_motion(&mut self, motion: Motion, cx: &mut Cx<'_>) {
        let op = self.pending.op;
        let count_value = self.count_value();
        let from = self.motion_origin.take().unwrap_or(cx.buf.cursor);
        let finder = self
            .search
            .as_ref()
            .and_then(|s| self.finder(&s.pattern).ok().map(|f| (f, s.forward)));
        let search_offset = self.search.as_ref().and_then(|s| s.offset);
        let ctx = MotionCtx {
            count: count_value,
            goal: self.goal,
            screen: matches!(
                motion,
                Motion::ScreenTop | Motion::ScreenMiddle | Motion::ScreenBottom
            )
            .then(|| {
                motion::Screen::measure(cx.buf, cx.host.view(), |line| cx.host.line_rows(line))
            }),
            last_find: self.last_find,
            search: finder.as_ref().map(|(f, forward)| (f, *forward)),
            search_offset,
            wrap_scan: self.opts.wrapscan,
        };
        // `cw` on a word changes up to its end, `dw` on the last word keeps the line break.
        let landing = match (op, motion) {
            (Some(Op::Change), Motion::Word { big })
                if cx.buf.char_at(from).is_some_and(|c| !c.is_whitespace()) =>
            {
                motion::resolve(
                    cx.buf,
                    Motion::WordEnd { big },
                    &MotionCtx {
                        count: Some(count_value.unwrap_or(1)),
                        ..ctx
                    },
                )
                .map(|mut l| {
                    // `ce` from the middle of a word stops at its end; from its last char it
                    // would jump to the next word, so use the current word's end for count 1.
                    if count_value.unwrap_or(1) == 1 {
                        l.offset = ops::word_end_here(cx.buf, from, big);
                    }
                    l
                })
            }
            (Some(_), Motion::Word { big }) => {
                ops::word_for_operator(cx.buf, from, count_value.unwrap_or(1), big)
            }
            _ => motion::resolve(cx.buf, motion, &ctx),
        };
        let Some(landing) = landing else {
            self.cancel_pending();
            return;
        };
        if landing.wrapped {
            self.message = Some("search hit BOTTOM, continuing at TOP".into());
        }
        if matches!(motion, Motion::SearchNext { .. }) {
            self.no_highlight = false;
        }
        // A jump remembers where it started, operator or not; landing where it started puts the
        // earlier context mark back (Vim's `checkpcmark`).
        let before_jump = cx.buf.mark('\'');
        if landing.jump {
            cx.buf.set_pcmark(from);
            if landing.offset == from {
                match before_jump {
                    Some(at) => cx.buf.set_mark('\'', at),
                    None => cx.buf.clear_mark('\''),
                }
            }
        }
        if let Some(op) = op {
            let span = ops::span_for(cx.buf, from, landing, motion);
            let start = span.start.min(from);
            self.run_op(op, span, start, cx);
            self.complete(op.changes());
            return;
        }
        if landing.vertical {
            if self.goal.is_none() {
                self.goal = Some(cx.buf.column(from));
            }
        } else {
            self.goal = landing.to_end.then_some(usize::MAX);
        }
        cx.buf.cursor = landing.offset;
        if motion == Motion::LineEnd
            && matches!(self.mode, Mode::Visual(VisualKind::Char | VisualKind::Line))
        {
            // `$` in Visual mode selects the line break too.
            cx.buf.cursor = cx.buf.line_end(landing.offset);
        }
        if let Some(visual) = self.visual.as_mut() {
            visual.to_end = landing.to_end && visual.kind == VisualKind::Block;
        }
        self.complete(false);
    }
}
