//! Insert and Replace mode.

use super::super::buffer::Buffer;
use super::super::{Mode, VimKey};
use super::{Cx, Vim};
use crate::indent;

/// Rows a block insert (`I`, `A`, block `c`) repeats its text on when Insert mode ends.
#[derive(Clone, Copy, Debug)]
pub(super) struct BlockInsert {
    /// Column of the block's left edge: the cursor returns there afterwards.
    pub(super) left: usize,
    pub(super) first_line: usize,
    pub(super) last_line: usize,
    pub(super) col: usize,
    pub(super) append: bool,
    pub(super) to_end: bool,
}

/// State of the current insert session.
#[derive(Clone, Debug, Default)]
pub(in crate::vim) struct Insert {
    pub(super) repeat: usize,
    pub(super) typed: String,
    /// Set by `o`/`O`: the repeat count adds lines instead of repeating text on one line.
    pub(super) open_line: Option<String>,
    pub(super) replaced: Vec<Option<char>>,
    pub(super) block: Option<BlockInsert>,
    /// After `CTRL-R`: 1 waits for a register name, 2 after `CTRL-R CTRL-R/O/P` (text goes in
    /// literally; `3` for the variants that put lines above the current one).
    pub(super) awaiting_register: u8,
    /// After `CTRL-V`: the digits of a character code typed so far.
    pub(super) awaiting_literal: Option<String>,
    /// The current line holds only auto-inserted indent so far (`:help 'autoindent'`).
    pub(super) fresh_indent: bool,
    /// Where typing began: the `'[` mark when the insert ends.
    pub(super) start: usize,
    /// The keys typed, which a count replays (`3ia<Tab><Esc>` types the Tab three times).
    pub(super) keys: Vec<VimKey>,
    /// The keys are being replayed: they are not recorded again.
    pub(super) replaying_keys: bool,
}

impl Vim {
    pub(super) fn enter_insert(&mut self, cx: &mut Cx<'_>, replace: bool) {
        self.mode = if replace { Mode::Replace } else { Mode::Insert };
        self.insert = Insert {
            repeat: 1,
            start: cx.buf.cursor,
            ..Insert::default()
        };
    }

    /// `o` / `O`: a new line below or above with the current line's indent.
    pub(super) fn open_line(&mut self, below: bool, cx: &mut Cx<'_>) {
        let buf = &mut *cx.buf;
        let start = buf.line_start(buf.cursor);
        let line = buf.line_text(start);
        let indent = if self.opts.autoindent {
            line[..line.len() - line.trim_start_matches([' ', '\t']).len()].to_owned()
        } else {
            String::new()
        };
        if below {
            let end = buf.line_end(start);
            buf.insert(end, &format!("\n{indent}"));
            buf.cursor = end + 1 + indent.len();
        } else {
            buf.insert(start, &format!("{indent}\n"));
            buf.cursor = start + indent.len();
        }
        self.enter_insert(cx, false);
        self.insert.fresh_indent = !indent.is_empty();
        self.insert.open_line = Some(indent);
    }

    pub(super) fn block_insert(&mut self, append: bool, cx: &mut Cx<'_>) {
        let Some(visual) = self.visual else {
            return;
        };
        let spans = super::ops::visual_spans(cx.buf, visual);
        let first_line = cx.buf.line_of(spans.first().map_or(0, |s| s.start));
        let last_line = cx.buf.line_of(spans.last().map_or(0, |s| s.start));
        let col = if append {
            cx.buf.column(spans.first().map_or(0, |s| s.end))
        } else {
            cx.buf.column(spans.first().map_or(0, |s| s.start))
        };
        let to_end = visual.to_end;
        self.leave_visual_keep(cx);
        let line_start = cx.buf.offset_of_line(first_line);
        cx.buf.cursor = if to_end && append {
            cx.buf.line_end(line_start)
        } else {
            let mut at = cx.buf.at_column(line_start, col);
            if append && cx.buf.column(at) < col {
                let pad = col - cx.buf.column(at);
                cx.buf.insert(at, &" ".repeat(pad));
                at += pad;
            }
            at
        };
        self.enter_insert(cx, false);
        let left = cx.buf.column(spans.first().map_or(0, |s| s.start));
        self.insert.block = Some(BlockInsert {
            left,
            first_line,
            last_line,
            col,
            append,
            to_end: to_end && append,
        });
    }

    pub(super) fn insert_key(&mut self, key: VimKey, cx: &mut Cx<'_>) {
        if !self.insert.replaying_keys {
            if let Some(dot) = self.dot_build.as_mut()
                && self.dotting == 0
            {
                dot.keys.push(key);
            }
            if !matches!(key, VimKey::Escape | VimKey::Ctrl('[')) {
                self.insert.keys.push(key);
            }
        }
        if self.insert.awaiting_register != 0 {
            let state = self.insert.awaiting_register;
            self.insert.awaiting_register = 0;
            match key {
                VimKey::Ctrl(ch @ ('r' | 'o' | 'p')) if state == 1 => {
                    self.insert.awaiting_register = if ch == 'r' { 2 } else { 3 };
                }
                VimKey::Char(name) => {
                    let content = self.regs.get(Some(name), cx.host, self.opts.unnamed_plus);
                    if let Some(content) = content {
                        self.insert_register(content, state, cx);
                    }
                }
                _ => {}
            }
            return;
        }
        let replace = self.mode == Mode::Replace;
        if let Some(mut digits) = self.insert.awaiting_literal.take() {
            // `CTRL-V`: the next key literally, or a character code: `065`, `u00e9`, `x41`, `o101`.
            match key {
                VimKey::Char(c)
                    if digits.is_empty()
                        && !c.is_ascii_digit()
                        && !matches!(c, 'u' | 'U' | 'x' | 'X' | 'o' | 'O') =>
                {
                    self.type_char(c, replace, cx);
                }
                VimKey::Char(c) => {
                    digits.push(c);
                    let (radix, prefix, max) = match digits.chars().next() {
                        Some('u') => (16, 1, 4),
                        Some('U') => (16, 1, 8),
                        Some('x' | 'X') => (16, 1, 2),
                        Some('o' | 'O') => (8, 1, 3),
                        _ => (10, 0, 3),
                    };
                    let body = &digits[prefix..];
                    if body.chars().all(|d| d.is_digit(radix)) {
                        if body.len() >= max {
                            if let Some(c) = u32::from_str_radix(body, radix)
                                .ok()
                                .and_then(char::from_u32)
                            {
                                self.type_char(c, replace, cx);
                            }
                        } else {
                            self.insert.awaiting_literal = Some(digits);
                        }
                    } else {
                        // Not a digit: the code so far, then this key.
                        let done: String = body[..body.len() - c.len_utf8()].to_owned();
                        if let Some(code) = u32::from_str_radix(&done, radix)
                            .ok()
                            .and_then(char::from_u32)
                        {
                            self.type_char(code, replace, cx);
                        }
                        self.type_char(c, replace, cx);
                    }
                }
                VimKey::Tab => self.type_char('\t', replace, cx),
                VimKey::Enter => self.type_char('\r', replace, cx),
                VimKey::Escape => self.type_char('\u{1b}', replace, cx),
                other => {
                    // A code in progress ends at a key that is not part of it.
                    if !digits.is_empty() {
                        let prefix = usize::from(!digits.starts_with(|d: char| d.is_ascii_digit()));
                        let radix = match digits.chars().next() {
                            Some('u' | 'U' | 'x' | 'X') => 16,
                            Some('o' | 'O') => 8,
                            _ => 10,
                        };
                        if let Some(code) = u32::from_str_radix(&digits[prefix..], radix)
                            .ok()
                            .and_then(char::from_u32)
                        {
                            self.type_char(code, replace, cx);
                        }
                    }
                    let _ = other;
                }
            }
            return;
        }
        match key {
            VimKey::Escape | VimKey::Ctrl('[') => self.finish_insert(cx),
            VimKey::Char(ch) => self.type_char(ch, replace, cx),
            VimKey::Tab => {
                if self.opts.expandtab {
                    let col = cx.buf.column(cx.buf.cursor);
                    let ts = self.opts.tabstop.max(1);
                    let text = " ".repeat(ts - col % ts);
                    self.type_text(&text, cx);
                } else {
                    self.type_char('\t', replace, cx);
                }
            }
            VimKey::Enter => {
                let unit = " ".repeat(self.opts.shift_width());
                let unit = if self.opts.expandtab {
                    unit
                } else {
                    "\t".into()
                };
                let (text, caret) = if self.opts.autoindent {
                    indent::newline_with_indent(&cx.buf.text, cx.buf.cursor, &unit, false)
                } else {
                    ("\n".into(), 1)
                };
                // The new line takes the indent of this one even when this one is dropped as empty.
                self.drop_fresh_indent(cx);
                let at = cx.buf.cursor;
                // With autoindent the moved text loses its own leading blanks (`:help 'autoindent'`).
                if self.opts.autoindent {
                    let blanks = cx.buf.text[at..].len()
                        - cx.buf.text[at..].trim_start_matches([' ', '\t']).len();
                    cx.buf.delete(at..at + blanks);
                }
                cx.buf.insert(at, &text);
                cx.buf.cursor = at + caret;
                self.insert.typed.push_str(&text);
                self.insert.fresh_indent = text.len() > 1
                    && text[1..].chars().all(|c| c == ' ' || c == '\t')
                    && caret == text.len();
            }
            VimKey::Backspace | VimKey::Ctrl('h') => self.backspace(replace, cx),
            VimKey::Delete => {
                let at = cx.buf.cursor;
                if at < cx.buf.len() {
                    cx.buf.delete(at..cx.buf.next_offset(at));
                }
            }
            VimKey::Left => {
                self.insert_moved();
                cx.buf.cursor = left_in_insert(cx.buf);
            }
            VimKey::Right => {
                self.insert_moved();
                let at = cx.buf.cursor;
                if cx.buf.char_at(at).is_some_and(|c| c != '\n') {
                    cx.buf.cursor = cx.buf.next_offset(at);
                }
            }
            VimKey::Up | VimKey::Down => {
                self.insert_moved();
                self.insert_vertical(key == VimKey::Down, cx);
            }
            VimKey::PageUp | VimKey::PageDown => {
                self.insert_moved();
                self.page_in_insert(key == VimKey::PageDown, cx);
            }
            VimKey::Home => {
                self.insert_moved();
                cx.buf.cursor = cx.buf.line_start(cx.buf.cursor);
            }
            VimKey::End => {
                self.insert_moved();
                cx.buf.cursor = cx.buf.line_end(cx.buf.cursor);
            }
            VimKey::Ctrl('w') => {
                let at = cx.buf.cursor;
                let start = cx.buf.line_start(at);
                let text = &cx.buf.text[start..at];
                let trimmed = text.trim_end_matches([' ', '\t']);
                let word_start = trimmed
                    .char_indices()
                    .rev()
                    .take_while(|(_, c)| c.is_alphanumeric() || *c == '_')
                    .last()
                    .map_or_else(
                        || trimmed.char_indices().next_back().map_or(0, |(i, _)| i),
                        |(i, _)| i,
                    );
                let from = if at == start {
                    at.saturating_sub(1)
                } else {
                    start + word_start
                };
                cx.buf.delete(from..at);
                cx.buf.cursor = from;
                let keep = self.insert.typed.len().saturating_sub(at - from);
                self.insert.typed.truncate(keep);
            }
            VimKey::Ctrl('u') => {
                let at = cx.buf.cursor;
                let start = cx.buf.line_start(at);
                let indent_end = cx.buf.first_nonblank(start);
                // Typed text goes, the indent before it stays.
                let from = if at > indent_end {
                    indent_end
                } else if at == start {
                    at.saturating_sub(1)
                } else {
                    start
                };
                cx.buf.delete(from..at);
                cx.buf.cursor = from;
                self.insert.typed.clear();
                self.insert.keys.clear();
            }
            VimKey::Ctrl('r') => self.insert.awaiting_register = 1,
            VimKey::Ctrl('t' | 'd') => {
                // The indent goes to the next multiple of 'shiftwidth', the cursor with it.
                let start = cx.buf.line_start(cx.buf.cursor);
                let line = cx.buf.line_text(start).to_owned();
                let blank = line.len() - line.trim_start_matches([' ', '\t']).len();
                let sw = self.opts.shift_width();
                let ts = self.opts.tabstop.max(1);
                let old = line[..blank].chars().fold(0, |col, c| {
                    if c == '\t' {
                        col + ts - col % ts
                    } else {
                        col + 1
                    }
                });
                let new = if key == VimKey::Ctrl('t') {
                    (old / sw + 1) * sw
                } else {
                    old.saturating_sub(1) / sw * sw
                };
                let indent = super::ops::indent_of(new, self.opts.expandtab, ts);
                let at = cx.buf.cursor;
                cx.buf.replace(start..start + blank, &indent);
                let moved = (at + indent.len()).saturating_sub(blank);
                cx.buf.cursor = moved.max(start);
            }
            VimKey::Ctrl(ch @ ('y' | 'e')) => {
                // The character at the same column of the line above (below).
                let at = cx.buf.cursor;
                let start = cx.buf.line_start(at);
                let col = cx.buf.column(at);
                let other = if ch == 'y' {
                    (start > 0).then(|| cx.buf.line_start(start - 1))
                } else {
                    let end = cx.buf.line_end(start);
                    (end + 1 < cx.buf.len()).then_some(end + 1)
                };
                if let Some(other) = other {
                    let at_col = cx.buf.at_column(other, col);
                    if at_col < cx.buf.line_end(other)
                        && let Some(c) = cx.buf.char_at(at_col)
                    {
                        self.type_char(c, replace, cx);
                    }
                }
            }
            VimKey::Ctrl('a' | '@') => {
                let last = self.regs.text('.').map(str::to_owned).unwrap_or_default();
                self.type_text(&last, cx);
                if key == VimKey::Ctrl('@') {
                    self.finish_insert(cx);
                }
            }
            VimKey::Ctrl('v' | 'q') => self.insert.awaiting_literal = Some(String::new()),
            VimKey::Ctrl('o') => {
                let at_end = cx.buf.cursor >= cx.buf.line_end(cx.buf.cursor);
                self.insert_resume = Some((
                    std::mem::take(&mut self.insert),
                    at_end,
                    cx.buf.line_of(cx.buf.cursor),
                ));
                self.mode = Mode::Normal;
            }
            _ => {}
        }
    }

    /// A cursor key in Insert mode starts a new insert for `.` and the count.
    fn insert_moved(&mut self) {
        self.insert.typed.clear();
        self.insert.keys.clear();
        if let Some(dot) = self.dot_build.as_mut() {
            dot.keys = vec![VimKey::Char('i')];
        }
    }

    /// PageUp / PageDown while typing: a screenful, onto the first non-blank.
    fn page_in_insert(&mut self, down: bool, cx: &mut Cx<'_>) {
        self.scroll_page(down, cx);
        cx.buf.cursor = cx.buf.first_nonblank(cx.buf.line_start(cx.buf.cursor));
    }

    /// An indent nobody typed after is removed again when the line is left.
    fn drop_fresh_indent(&mut self, cx: &mut Cx<'_>) {
        if !std::mem::take(&mut self.insert.fresh_indent) {
            return;
        }
        let at = cx.buf.cursor;
        let start = cx.buf.line_start(at);
        if cx.buf.text[start..cx.buf.line_end(at)]
            .chars()
            .all(|c| c == ' ' || c == '\t')
            && at > start
        {
            cx.buf.delete(start..cx.buf.line_end(at));
            cx.buf.cursor = start;
        }
    }

    fn insert_vertical(&mut self, down: bool, cx: &mut Cx<'_>) {
        let buf = &mut *cx.buf;
        let col = buf.column(buf.cursor);
        let start = buf.line_start(buf.cursor);
        let target = if down {
            let end = buf.line_end(start);
            if end + 1 >= buf.len() && (end >= buf.len() || buf.text.ends_with('\n')) {
                return;
            }
            end + 1
        } else {
            if start == 0 {
                return;
            }
            buf.line_start(start - 1)
        };
        buf.cursor = buf.at_column(target, col);
    }

    /// `CTRL-R {register}` in Insert mode. `state` 3 (`CTRL-R CTRL-O`, `CTRL-P`) puts a linewise
    /// register above the current line as `P` does; the others insert the text where it is.
    fn insert_register(&mut self, content: super::super::Reg, state: u8, cx: &mut Cx<'_>) {
        use super::super::RegisterKind;
        if state == 3 && content.kind == RegisterKind::Line {
            let start = cx.buf.line_start(cx.buf.cursor);
            cx.buf.insert(start, &content.text);
            cx.buf.cursor = start + content.text.len();
            return;
        }
        self.type_text(&content.text, cx);
    }

    fn type_text(&mut self, text: &str, cx: &mut Cx<'_>) {
        let at = cx.buf.cursor;
        cx.buf.insert(at, text);
        cx.buf.cursor = at + text.len();
        self.insert.typed.push_str(text);
    }

    fn type_char(&mut self, ch: char, replace: bool, cx: &mut Cx<'_>) {
        self.insert.fresh_indent = false;
        let at = cx.buf.cursor;
        let mut utf8 = [0u8; 4];
        let text: &str = ch.encode_utf8(&mut utf8);
        let unit = if self.opts.expandtab {
            " ".repeat(self.opts.shift_width())
        } else {
            "\t".into()
        };
        if replace {
            match cx.buf.char_at(at).filter(|c| *c != '\n') {
                Some(old) => {
                    cx.buf.replace(at..at + old.len_utf8(), text);
                    self.insert.replaced.push(Some(old));
                }
                None => {
                    cx.buf.insert(at, text);
                    self.insert.replaced.push(None);
                }
            }
        } else {
            // A closing bracket typed on an indent-only line steps back one level.
            if matches!(ch, '}' | ')' | ']') {
                let start = cx.buf.line_start(at);
                if let Some(strip) = indent::dedent_for_closer(&cx.buf.text[start..at], &unit) {
                    cx.buf.delete(at - strip..at);
                    cx.buf.cursor = at - strip;
                    let at = cx.buf.cursor;
                    cx.buf.insert(at, text);
                    cx.buf.cursor = at + text.len();
                    self.insert.typed.push(ch);
                    return;
                }
            }
            cx.buf.insert(at, text);
        }
        cx.buf.cursor = at + text.len();
        self.insert.typed.push(ch);
    }

    fn backspace(&mut self, replace: bool, cx: &mut Cx<'_>) {
        let at = cx.buf.cursor;
        if replace {
            if let Some(entry) = self.insert.replaced.pop() {
                let prev = cx.buf.prev_offset(at);
                let end = at;
                match entry {
                    Some(old) => cx.buf.replace(prev..end, &old.to_string()),
                    None => cx.buf.delete(prev..end),
                }
                cx.buf.cursor = prev;
                self.insert.typed.pop();
            } else {
                cx.buf.cursor = left_in_insert(cx.buf);
            }
            return;
        }
        if at == 0 {
            return;
        }
        let prev = cx.buf.prev_offset(at);
        // With expandtab, backspacing through indentation removes a whole step.
        let start = cx.buf.line_start(at);
        let before = &cx.buf.text[start..at];
        let sw = self.opts.shift_width();
        let from = if self.opts.expandtab
            && !before.is_empty()
            && before.chars().all(|c| c == ' ')
            && before.len().is_multiple_of(sw)
        {
            at - sw
        } else {
            prev
        };
        cx.buf.delete(from..at);
        cx.buf.cursor = from;
        self.insert.typed.pop();
    }

    /// Esc: apply the count, replicate a block insert, move the cursor back, set `.` and `^`.
    fn finish_insert(&mut self, cx: &mut Cx<'_>) {
        self.drop_fresh_indent(cx);
        let insert_start = self.insert.start;
        let typed = std::mem::take(&mut self.insert.typed);
        let repeat = self.insert.repeat.max(1);
        let open_line = self.insert.open_line.take();
        if repeat > 1 && self.mode == Mode::Replace {
            for _ in 1..repeat {
                for ch in typed.chars() {
                    self.type_char(ch, true, cx);
                }
            }
            self.insert.typed.clear();
        } else if repeat > 1 && open_line.is_none() && !typed.is_empty() {
            // Plain insert: the keys are typed again, so a Tab expands where it now stands.
            let keys = std::mem::take(&mut self.insert.keys);
            self.insert.replaying_keys = true;
            for _ in 1..repeat {
                for key in &keys {
                    self.insert_key(*key, cx);
                }
            }
            self.insert.replaying_keys = false;
        } else if repeat > 1 && !typed.is_empty() || (repeat > 1 && open_line.is_some()) {
            for _ in 1..repeat {
                let at = cx.buf.cursor;
                let text = match &open_line {
                    Some(indent) => format!("\n{indent}{typed}"),
                    None => typed.clone(),
                };
                cx.buf.insert(at, &text);
                cx.buf.cursor = at + text.len();
            }
        }
        let block = self
            .insert
            .block
            .take()
            .filter(|_| !typed.is_empty() && !typed.contains('\n'));
        if let Some(block) = block {
            replicate_block(cx.buf, block, &typed);
        }
        self.regs.set_special('.', &typed);
        let at = cx.buf.cursor;
        cx.buf.set_mark('^', at);
        cx.buf.set_mark('[', insert_start.min(at));
        cx.buf.set_mark(']', at);
        self.mode = Mode::Normal;
        let start = cx.buf.line_start(at);
        if let Some(block) = block {
            // A block insert leaves the cursor at the top-left corner of the block.
            let top = cx.buf.offset_of_line(block.first_line);
            cx.buf.cursor = cx.buf.at_column(top, block.left);
        } else if at > start {
            cx.buf.cursor = cx.buf.prev_offset(at);
        }
        self.insert = Insert::default();
        if let Some(dot) = self.dot_build.take() {
            self.dot = Some(dot);
        }
    }
}

fn left_in_insert(buf: &Buffer) -> usize {
    let at = buf.cursor;
    if at > buf.line_start(at) {
        buf.prev_offset(at)
    } else {
        at
    }
}

fn replicate_block(buf: &mut Buffer, block: BlockInsert, typed: &str) {
    if typed.is_empty() || typed.contains('\n') {
        return;
    }
    for line in block.first_line + 1..=block.last_line {
        if line >= buf.line_count() {
            break;
        }
        let start = buf.offset_of_line(line);
        let end = buf.line_end(start);
        let have = buf.text[start..end].chars().count();
        let at = if block.to_end {
            end
        } else if have < block.col {
            if !block.append {
                continue;
            }
            buf.insert(end, &" ".repeat(block.col - have));
            buf.line_end(start)
        } else {
            buf.at_column(start, block.col)
        };
        buf.insert(at, typed);
    }
}
