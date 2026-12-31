//! The command line: `:` Ex commands and `/` `?` searches (`:help cmdline.txt`).
//!
//! The Ex families live in their own files: `range` resolves addresses, `substitute` runs
//! `:s`, `global` walks matching lines, `options` is `:set`, `commands` are line edits and
//! `file` writes and reads files.

mod commands;
mod file;
mod global;
mod options;
mod range;
mod substitute;

pub(super) use substitute::SubState;

use super::super::buffer::Buffer;
use super::super::ex::{self, Parsed, RangeSpec, SubCmd};
use super::super::motion::{Motion, SearchOffset};
use super::super::register::Reg;
use super::super::{CmdKind, Mode, VimEvent, VimKey};
use super::normal::Op;
use super::ops;
use super::{Cx, Pending, SearchState, Vim};
use file::marks_summary;
use range::{line_span, register_and_count, split_bar, split_search, split_substitute_bar};

/// Most history entries kept.
const MAX_HISTORY: usize = 100;

/// The keyword (or, `big`, the non-blank run) under or after the cursor on its line.
fn word_at_cursor(buf: &Buffer, big: bool) -> Option<String> {
    let line_start = buf.line_start(buf.cursor);
    let line = buf.line_text(line_start);
    let col = buf.cursor - line_start;
    let is_word = |c: char| {
        if big {
            !c.is_whitespace()
        } else {
            c.is_alphanumeric() || c == '_'
        }
    };
    let from = line[col..].find(is_word).map(|at| col + at)?;
    let start = line[..from]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(from, |(at, _)| at);
    let end = line[from..]
        .find(|c: char| !is_word(c))
        .map_or(line.len(), |at| from + at);
    Some(line[start..end].to_owned())
}

impl Vim {
    pub(super) fn begin_cmdline(&mut self, kind: CmdKind, _cx: &mut Cx<'_>) {
        self.cmdline.pending = Some(std::mem::take(&mut self.pending));
        self.cmdline.text.clear();
        self.cmdline.kind = Some(kind);
        self.cmdline.history_at = None;
        self.cmdline.from_visual = self.visual.is_some();
        self.mode = Mode::Command(kind);
    }

    fn leave_cmdline(&mut self) -> Pending {
        let pending = self.cmdline.pending.take().unwrap_or_default();
        self.cmdline.kind = None;
        self.mode = match (self.visual, self.cmdline.from_visual) {
            (Some(visual), true) => Mode::Visual(visual.kind),
            _ => Mode::Normal,
        };
        self.cmdline.from_visual = false;
        pending
    }

    /// `CTRL-R {register}` and `CTRL-R CTRL-W` (word under the cursor), `CTRL-A` (WORD), `CTRL-L`
    /// (line) on the command line. True when the key was part of such a command.
    fn cmdline_insert_key(&mut self, key: VimKey, cx: &mut Cx<'_>) -> bool {
        let state = self.cmdline.awaiting_register;
        if state == 0 {
            if key == VimKey::Ctrl('r') {
                self.cmdline.awaiting_register = 1;
                return true;
            }
            return false;
        }
        self.cmdline.awaiting_register = 0;
        let text = match key {
            VimKey::Ctrl('r' | 'o' | 'p') if state == 1 => {
                self.cmdline.awaiting_register = 2;
                return true;
            }
            VimKey::Ctrl('w') => word_at_cursor(cx.buf, false),
            VimKey::Ctrl('a') => word_at_cursor(cx.buf, true),
            VimKey::Ctrl('l') => Some(
                cx.buf
                    .line_text(cx.buf.line_start(cx.buf.cursor))
                    .to_owned(),
            ),
            VimKey::Char(name) => {
                let content = if name == '%' {
                    cx.host.file_name().map(Reg::chars)
                } else {
                    self.regs.get(Some(name), cx.host, self.opts.unnamed_plus)
                };
                content.map(|reg| {
                    // Each line break is typed as a carriage return, the last of a linewise
                    // register too.
                    reg.text.replace('\n', "\r")
                })
            }
            _ => None,
        };
        if let Some(text) = text {
            self.cmdline.text.push_str(&text);
        }
        true
    }

    pub(super) fn cmdline_key(&mut self, key: VimKey, kind: CmdKind, cx: &mut Cx<'_>) {
        if self.cmdline_insert_key(key, cx) {
            return;
        }
        match key {
            VimKey::Escape | VimKey::Ctrl('[' | 'c') => {
                self.leave_cmdline();
                self.pending = Pending::default();
            }
            VimKey::Enter => {
                let text = std::mem::take(&mut self.cmdline.text);
                let pending = self.leave_cmdline();
                self.remember_history(kind, &text);
                match kind {
                    CmdKind::Ex => {
                        self.pending = Pending::default();
                        self.ex(&text, cx);
                    }
                    _ => {
                        self.pending = pending;
                        self.pending.keys.extend(text.chars().map(VimKey::Char));
                        self.pending.keys.push(VimKey::Enter);
                        self.finish_search(kind == CmdKind::SearchForward, &text, cx);
                    }
                }
            }
            VimKey::Backspace | VimKey::Ctrl('h') => {
                if self.cmdline.text.pop().is_none() {
                    self.leave_cmdline();
                    self.pending = Pending::default();
                }
            }
            VimKey::Ctrl('u') => self.cmdline.text.clear(),
            VimKey::Ctrl('w') => {
                let trimmed = self.cmdline.text.trim_end().len();
                let cut = self.cmdline.text[..trimmed]
                    .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .map_or(0, |i| i + 1);
                self.cmdline.text.truncate(cut);
            }
            VimKey::Up | VimKey::Down => self.history_step(kind, key == VimKey::Up),
            VimKey::Char(ch) => self.cmdline.text.push(ch),
            VimKey::Tab => self.cmdline.text.push('\t'),
            _ => {}
        }
    }

    fn remember_history(&mut self, kind: CmdKind, text: &str) {
        if text.is_empty() {
            return;
        }
        let list = if kind == CmdKind::Ex {
            &mut self.cmdline.ex_history
        } else {
            &mut self.cmdline.search_history
        };
        list.retain(|entry| entry != text);
        list.push(text.to_owned());
        if list.len() > MAX_HISTORY {
            list.remove(0);
        }
        if kind == CmdKind::Ex {
            self.regs.set_special(':', text);
        }
    }

    fn history_step(&mut self, kind: CmdKind, older: bool) {
        let list = if kind == CmdKind::Ex {
            &self.cmdline.ex_history
        } else {
            &self.cmdline.search_history
        };
        if list.is_empty() {
            return;
        }
        let next = match (self.cmdline.history_at, older) {
            (None, true) => Some(list.len() - 1),
            (Some(i), true) => Some(i.saturating_sub(1)),
            (Some(i), false) if i + 1 < list.len() => Some(i + 1),
            _ => None,
        };
        self.cmdline.history_at = next;
        self.cmdline.text = next.map(|i| list[i].clone()).unwrap_or_default();
    }

    fn finish_search(&mut self, forward: bool, text: &str, cx: &mut Cx<'_>) {
        // `/pat/e+1`: the pattern ends at the first unescaped delimiter, an offset may follow.
        let delim = if forward { '/' } else { '?' };
        let (typed, rest) = split_search(text, delim);
        // `/pat/e;/pat2/`: the offset ends at a `;`, another search follows.
        let (offset_text, chain) = match rest {
            Some(rest) => match rest.find(';') {
                Some(at) => (&rest[..at], Some(&rest[at + 1..])),
                None => (rest, None),
            },
            None => ("", None),
        };
        let offset = if typed.is_empty() && rest.is_none() {
            // `/<CR>` repeats the search with its offset.
            self.search.as_ref().and_then(|s| s.offset)
        } else {
            SearchOffset::parse(offset_text)
        };
        let pattern = if typed.is_empty() {
            match self.search.as_ref() {
                Some(last) => last.pattern.clone(),
                None => {
                    self.message = Some("E35: No previous regular expression".into());
                    self.pending = Pending::default();
                    return;
                }
            }
        } else {
            typed
        };
        if let Err(err) = self.finder(&pattern) {
            self.message = Some(err);
            self.pending = Pending::default();
            return;
        }
        self.regs.set_special('/', &pattern);
        self.search = Some(SearchState {
            pattern: pattern.clone(),
            forward,
            offset,
        });
        self.no_highlight = false;
        let before = cx.buf.cursor;
        if let Some(chain) = chain {
            // Search once without the operator, then again from there; the operator covers both.
            let saved = self.pending.clone();
            self.pending.op = None;
            self.run_motion(Motion::SearchNext { reverse: false }, cx);
            if cx.buf.cursor == before && self.message.is_some() {
                return;
            }
            self.pending = saved;
            self.motion_origin = Some(before);
            let mut next = chain.chars();
            match next.next() {
                Some(delim @ ('/' | '?')) => {
                    self.finish_search(delim == '/', next.as_str(), cx);
                }
                _ => {
                    self.message = Some("E486: Pattern not found".into());
                    self.pending = Pending::default();
                }
            }
            return;
        }
        self.run_motion(Motion::SearchNext { reverse: false }, cx);
        if cx.buf.cursor == before && self.mode == Mode::Normal && self.message.is_none() {
            let hit = self
                .finder(&pattern)
                .ok()
                .is_some_and(|f| f.is_match(&cx.buf.text));
            if !hit {
                self.message = Some(format!("E486: Pattern not found: {pattern}"));
            }
        }
    }

    /// `*` / `#` (and `g*` `g#`): search for the word under the cursor.
    pub(super) fn search_word(&mut self, forward: bool, whole_word: bool, cx: &mut Cx<'_>) {
        let buf = &*cx.buf;
        let line_end = buf.line_end(buf.cursor);
        let mut at = buf.cursor;
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        while at < line_end
            && buf
                .char_at(at)
                .is_some_and(|c| !is_word(c) && c.is_whitespace())
        {
            at = buf.next_offset(at);
        }
        let Some(first) = buf.char_at(at).filter(|_| at < line_end) else {
            self.cancel_pending();
            return;
        };
        let word_like = is_word(first);
        let same = |c: char| {
            if word_like {
                is_word(c)
            } else {
                !is_word(c) && !c.is_whitespace()
            }
        };
        let mut start = at;
        while start > buf.line_start(at) && buf.char_before(start).is_some_and(same) {
            start = buf.prev_offset(start);
        }
        let mut end = at;
        while end < line_end && buf.char_at(end).is_some_and(same) {
            end = buf.next_offset(end);
        }
        let word = buf.text[start..end].to_owned();
        let escaped = crate::search::escape(&word);
        let pattern = if word_like && whole_word {
            format!("\\<{escaped}\\>")
        } else {
            word.clone()
        };
        // Vim pattern syntax: escape what magic mode treats as special.
        let pattern = if word_like && whole_word {
            pattern
        } else {
            word.replace('\\', "\\\\")
                .replace('.', "\\.")
                .replace('*', "\\*")
                .replace('[', "\\[")
                .replace('~', "\\~")
        };
        self.search = Some(SearchState {
            pattern: pattern.clone(),
            forward,
            offset: None,
        });
        self.regs.set_special('/', &pattern);
        self.no_highlight = false;
        if !forward {
            cx.buf.cursor = start;
        }
        let ctx_reverse = false;
        self.run_motion(
            Motion::SearchNext {
                reverse: ctx_reverse,
            },
            cx,
        );
    }
}

impl Vim {
    // ---- Ex ------------------------------------------------------------------------------------

    /// Run one Ex command line (without the `:`).
    pub(super) fn ex(&mut self, line: &str, cx: &mut Cx<'_>) {
        // `|` separates commands, except for the ones that take the rest of the line.
        let (head, tail) = match ex::parse(line) {
            Ok(parsed) if matches!(parsed.name, "global" | "vglobal" | "normal") => (line, None),
            // A `|` inside the pattern or replacement of `:s` belongs to it.
            Ok(parsed) if parsed.name == "substitute" => split_substitute_bar(line, &parsed.arg),
            _ => split_bar(line),
        };
        let parsed = match ex::parse(head) {
            Ok(parsed) => parsed,
            Err(message) => {
                self.message = Some(message);
                return;
            }
        };
        if let Err(message) = self.run_ex(parsed, cx) {
            self.message = Some(message);
            return;
        }
        if let Some(tail) = tail {
            self.ex(tail, cx);
        }
    }

    fn run_ex(&mut self, parsed: Parsed, cx: &mut Cx<'_>) -> Result<(), String> {
        let Parsed {
            range,
            name,
            bang,
            arg,
        } = parsed;
        let (first, last) = self.resolve_range(&range, name, cx.buf)?;
        match name {
            "" => {
                // A bare `:` goes to the next line.
                let last = if range == RangeSpec::None {
                    last + 1
                } else {
                    last
                };
                let target = last.min(cx.buf.line_count().saturating_sub(1));
                let start = cx.buf.offset_of_line(target);
                cx.buf.set_pcmark(cx.buf.cursor);
                cx.buf.cursor = cx.buf.first_nonblank(start);
            }
            "write" | "update" => self.ex_write(&arg, bang, &range, first, last, cx)?,
            "read" => self.ex_read(&arg, last, cx)?,
            "wall" => self.events.push(VimEvent::Write {
                path: None,
                force: bang,
            }),
            "wq" | "xit" | "exit" => self.events.push(VimEvent::WriteQuit),
            "quit" | "qall" => self.events.push(VimEvent::Quit { force: bang }),
            "edit" => self.events.push(VimEvent::Edit {
                path: (!arg.is_empty()).then_some(arg),
                force: bang,
            }),
            "substitute" => match ex::parse_substitute(&arg)? {
                SubCmd::New(sub) => self.substitute_range(sub, first, last, cx),
                SubCmd::Repeat { flags, count } => {
                    self.repeat_with(flags, count, false, first, last, cx)?
                }
            },
            "&" => {
                let (flags, count) = ex::parse_sub_flags(&arg)?;
                self.repeat_with(flags, count, false, first, last, cx)?;
            }
            "~" => {
                let (flags, count) = ex::parse_sub_flags(&arg)?;
                self.repeat_with(flags, count, true, first, last, cx)?;
            }
            "delete" | "yank" => self.ex_delete_or_yank(name, &arg, first, last, cx)?,
            "put" => self.ex_put(&range, &arg, bang, last, cx)?,
            "join" => self.ex_join(&range, &arg, bang, (first, last), cx)?,
            ">" | "<" => {
                let marker = if name == ">" { '>' } else { '<' };
                let extra = arg.chars().take_while(|c| *c == marker).count();
                let count = arg.trim_start_matches(marker).trim().parse::<usize>().ok();
                let (first, last) = match count {
                    Some(n) => (last, last + n.saturating_sub(1)),
                    None => (first, last),
                };
                let last = last.min(cx.buf.line_count().saturating_sub(1));
                let span = line_span(cx.buf, first, last);
                self.shift_times = 1 + extra;
                self.run_op(
                    if marker == '>' {
                        Op::ShiftRight
                    } else {
                        Op::ShiftLeft
                    },
                    span,
                    cx.buf.cursor,
                    cx,
                );
                let start = cx.buf.offset_of_line(last);
                cx.buf.cursor = cx.buf.first_nonblank(start);
            }
            "nohlsearch" => self.no_highlight = true,
            "set" => self.set_options(&arg)?,
            "undo" => match arg.trim().parse::<usize>() {
                Ok(n) => self.undo_to(n, cx),
                Err(_) => self.undo(1, cx),
            },
            "earlier" | "later" => {
                let n = arg.trim().parse::<usize>().unwrap_or(1);
                if arg.trim().ends_with(|c: char| c.is_alphabetic()) {
                    return Err("E474: Only a count of changes is supported".into());
                }
                if name == "earlier" {
                    self.undo(n, cx);
                } else {
                    self.redo(n, cx);
                }
            }
            "print" | "number" | "list" | "zprint" => {
                // The cursor goes to the last line shown, on its first non-blank.
                let at = cx
                    .buf
                    .offset_of_line(last.min(cx.buf.line_count().saturating_sub(1)));
                cx.buf.cursor = cx.buf.first_nonblank(at);
                self.message = Some(cx.buf.line_text(at).to_owned());
            }
            "left" | "right" | "center" => self.align_lines(name, first, last, &arg, cx),
            "startinsert" => {
                if bang {
                    cx.buf.cursor = cx.buf.line_end(cx.buf.cursor);
                }
                self.enter_insert(cx, false);
            }
            "stopinsert" => {}
            "redo" => self.redo(1, cx),
            "sort" => self.sort_lines(first, last, bang, &arg, cx)?,
            "global" | "vglobal" => {
                self.global(&arg, name == "vglobal" || bang, first, last, cx)?
            }
            "normal" => self.normal_cmd(&arg, &range, first, last, cx),
            "move" | "copy" | "t" => self.move_or_copy(name == "move", &arg, first, last, cx)?,
            "mark" | "k" => {
                if let Some(mark) = arg.chars().next() {
                    let at = cx.buf.offset_of_line(last);
                    cx.buf.set_mark(mark, at);
                }
            }
            "registers" | "display" => self.message = Some(self.registers_summary()),
            "marks" => self.message = Some(marks_summary(cx.buf)),
            "retab" => self.retab(first, last, bang, &arg, cx),
            "noautocmd" => {
                self.ex(&arg, cx);
            }
            "=" => {
                self.message = Some(if range == RangeSpec::None {
                    cx.buf.line_count().to_string()
                } else {
                    (last.wrapping_add(1)).to_string()
                });
            }
            "fold" => cx.buf.fold_create(first, last),
            "foldopen" | "foldclose" => self.ex_fold_set(name, bang, first, last, cx)?,
            other => return Err(format!("E492: Not an editor command: {other}")),
        }
        Ok(())
    }

    /// `:delete` and `:yank`, with an optional register and count.
    fn ex_delete_or_yank(
        &mut self,
        name: &str,
        arg: &str,
        first: usize,
        last: usize,
        cx: &mut Cx<'_>,
    ) -> Result<(), String> {
        let (register, count) = register_and_count(arg);
        let (first, last) = match count {
            Some(n) => (last, last + n.saturating_sub(1)),
            None => (first, last),
        };
        let span = line_span(cx.buf, first, last);
        self.pending.register = register;
        let op = if name == "delete" {
            Op::Delete
        } else {
            Op::Yank
        };
        self.run_op(op, span, cx.buf.cursor, cx);
        self.pending = Pending::default();
        Ok(())
    }

    /// `:put`: a register as whole lines.
    fn ex_put(
        &mut self,
        range: &RangeSpec,
        arg: &str,
        bang: bool,
        last: usize,
        cx: &mut Cx<'_>,
    ) -> Result<(), String> {
        if last != usize::MAX && *range != RangeSpec::None {
            cx.buf.cursor = cx.buf.offset_of_line(last);
        }
        let register = arg.chars().next();
        let Some(content) = self.regs.get(register, cx.host, self.opts.unnamed_plus) else {
            return Err("E353: Nothing in register".into());
        };
        let line = if *range == RangeSpec::None {
            cx.buf.line_of(cx.buf.cursor)
        } else {
            last
        };
        let lines = Reg::lines(content.text);
        if line == usize::MAX {
            cx.buf.cursor = 0;
            ops::paste_content(cx.buf, &lines, true, 1, false);
        } else {
            cx.buf.cursor = cx
                .buf
                .offset_of_line(line.min(cx.buf.line_count().saturating_sub(1)));
            ops::paste_content(cx.buf, &lines, bang, 1, false);
        }
        let pasted = lines.text.matches('\n').count();
        let line = cx.buf.line_of(cx.buf.cursor) + pasted.saturating_sub(1);
        let start = cx.buf.offset_of_line(line);
        cx.buf.cursor = cx.buf.first_nonblank(start);
        Ok(())
    }

    /// `:join`, over the range or a count of lines.
    fn ex_join(
        &mut self,
        range: &RangeSpec,
        arg: &str,
        bang: bool,
        (first, last): (usize, usize),
        cx: &mut Cx<'_>,
    ) -> Result<(), String> {
        let (first, last, typed) = match arg.trim().parse::<usize>() {
            Ok(n) if n > 0 => (
                last,
                (last + n - 1).min(cx.buf.line_count().saturating_sub(1)),
                2,
            ),
            _ => (first, last, usize::from(*range != RangeSpec::None)),
        };
        if first == last && typed >= 2 {
            return Ok(());
        }
        let (a, b) = if first == last {
            if last + 1 >= cx.buf.line_count() {
                return Ok(());
            }
            (first, first + 1)
        } else {
            (first, last)
        };
        cx.buf.cursor = cx.buf.offset_of_line(a);
        self.pending.count = Some(b - a + 1);
        self.join_lines(!bang, cx);
        self.pending = Pending::default();
        let start = cx.buf.line_start(cx.buf.cursor);
        cx.buf.cursor = cx.buf.first_nonblank(start);
        Ok(())
    }

    /// `:foldopen` and `:foldclose`.
    fn ex_fold_set(
        &mut self,
        name: &str,
        bang: bool,
        first: usize,
        last: usize,
        cx: &mut Cx<'_>,
    ) -> Result<(), String> {
        let opening = name == "foldopen";
        let mut done = false;
        let mut line = first;
        while line <= last {
            let mut next = line;
            // One level at a time: the next fold starts after the one just handled.
            if !bang && let Some(fold) = cx.buf.closed_fold(line) {
                next = fold.1;
            }
            let (changed, _) = cx.buf.fold_set(line, opening, bang);
            done |= changed;
            if !opening
                && !bang
                && let Some(fold) = cx.buf.closed_fold(line)
            {
                next = fold.1;
            }
            line = next + 1;
        }
        if !done {
            return Err("E490: No fold found".into());
        }
        Ok(())
    }
}
