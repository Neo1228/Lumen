//! Single-key Normal commands: `x p u . J r ~ q @ m` and friends.

use super::super::super::motion::Motion;
use super::super::super::{CmdKind, Reg, VimKey, VisualKind};
use super::super::{Cx, Pending, Vim};
use super::{Await, Op};

impl Vim {
    /// Single-key commands of Normal mode.
    pub(super) fn command(&mut self, key: VimKey, cx: &mut Cx<'_>) {
        let count = self.count_or_one();
        let register = self.pending.register;
        let VimKey::Char(ch) = key else {
            match key {
                VimKey::Delete => self.pseudo_op(Op::Delete, Motion::Right, cx),
                VimKey::Ctrl('r') => {
                    self.redo(count, cx);
                    self.complete(false);
                }
                VimKey::Ctrl('v') => self.start_visual(VisualKind::Block, cx),
                VimKey::Ctrl('d' | 'u') => self.scroll_half(key == VimKey::Ctrl('d'), cx),
                VimKey::PageDown | VimKey::PageUp | VimKey::Ctrl('f' | 'b') => {
                    self.scroll_page(matches!(key, VimKey::PageDown | VimKey::Ctrl('f')), cx)
                }
                VimKey::Ctrl('e' | 'y') => self.complete(false),
                VimKey::Ctrl(ch @ ('a' | 'x')) => self.increment(ch == 'x', cx),
                VimKey::Ctrl('o') => self.jump_list(-1, cx),
                VimKey::Ctrl('i') | VimKey::Tab => self.jump_list(1, cx),
                _ => self.cancel_pending(),
            }
            return;
        };
        match ch {
            'x' => self.pseudo_op(Op::Delete, Motion::Right, cx),
            'X' => self.pseudo_op(Op::Delete, Motion::Left, cx),
            'D' => self.pseudo_op(Op::Delete, Motion::LineEnd, cx),
            'C' => self.pseudo_op(Op::Change, Motion::LineEnd, cx),
            's' => self.pseudo_op(Op::Change, Motion::Right, cx),
            'S' => {
                self.pending.op = Some(Op::Change);
                self.double_op(Op::Change, cx);
            }
            'Y' => {
                self.pending.op = Some(Op::Yank);
                self.double_op(Op::Yank, cx);
            }
            'p' | 'P' => {
                self.paste(register, ch == 'P', count, false, cx);
                self.complete(true);
            }
            'U' => {
                self.undo_line(cx);
                self.complete(false);
            }
            'u' => {
                self.undo(count, cx);
                self.complete(false);
            }
            '.' => {
                let explicit = self.count_value();
                self.pending = Pending::default();
                self.repeat_dot(explicit, cx);
            }
            'J' => self.join_lines(true, cx),
            'r' => self.pending.awaiting = Some(Await::ReplaceChar),
            '~' => self.toggle_chars(cx),
            'i' | 'a' | 'I' | 'A' | 'o' | 'O' | 'R' => {
                self.enter_insert_cmd(ch, cx);
                self.complete(true);
            }
            'v' => self.start_visual(VisualKind::Char, cx),
            'V' => self.start_visual(VisualKind::Line, cx),
            ':' => {
                self.begin_cmdline(CmdKind::Ex, cx);
            }
            '*' | '#' => self.search_word(ch == '*', true, cx),
            'm' => self.pending.awaiting = Some(Await::SetMark),
            'q' => {
                if let Some((name, keys)) = self.macro_rec.take() {
                    // The `q` that stops recording is not part of the macro.
                    let mut keys = keys;
                    keys.pop();
                    let text = super::super::encode_keys(&keys);
                    self.regs.yank(Some(name), Reg::chars(text), cx.host, false);
                    self.message = None;
                    self.complete(false);
                } else {
                    self.pending.awaiting = Some(Await::MacroRecord);
                }
            }
            '@' => self.pending.awaiting = Some(Await::MacroPlay),
            '&' => {
                self.repeat_substitute(cx);
                self.complete(false);
            }
            _ => self.cancel_pending(),
        }
    }

    /// `CTRL-O` / `CTRL-I`: walk the jump list `count` entries.
    pub(super) fn jump_list(&mut self, direction: isize, cx: &mut Cx<'_>) {
        let steps = isize::try_from(self.count_or_one()).unwrap_or(isize::MAX);
        match cx.buf.jump_by(direction * steps) {
            Some(at) => {
                cx.buf.cursor = at.min(cx.buf.len());
                self.complete(false);
            }
            None => self.cancel_pending(),
        }
    }

    /// `g;` / `g,`: walk the change list `count` entries.
    pub(super) fn change_list(&mut self, direction: isize, cx: &mut Cx<'_>) {
        let steps = isize::try_from(self.count_or_one()).unwrap_or(isize::MAX);
        match cx.buf.change_by(direction * steps) {
            Some(at) => {
                cx.buf.cursor = at.min(cx.buf.len());
                self.complete(false);
            }
            None => {
                self.message = Some(if direction < 0 {
                    "E662: At start of changelist".into()
                } else {
                    "E663: At end of changelist".into()
                });
                self.cancel_pending();
            }
        }
    }

    /// `x`, `D`, `C`, `s`: shorthand for an operator plus motion.
    pub(super) fn pseudo_op(&mut self, op: Op, motion: Motion, cx: &mut Cx<'_>) {
        self.pending.op = Some(op);
        self.run_motion(motion, cx);
    }

    pub(super) fn enter_insert_cmd(&mut self, ch: char, cx: &mut Cx<'_>) {
        let count = self.count_or_one();
        match ch {
            'i' => {}
            'a' => {
                if cx.buf.char_at(cx.buf.cursor).is_some_and(|c| c != '\n') {
                    cx.buf.cursor = cx.buf.next_offset(cx.buf.cursor);
                }
            }
            'I' => cx.buf.cursor = cx.buf.first_nonblank(cx.buf.line_start(cx.buf.cursor)),
            'A' => cx.buf.cursor = cx.buf.line_end(cx.buf.cursor),
            'o' | 'O' => {
                self.open_line(ch == 'o', cx);
                self.insert.repeat = count;
                return;
            }
            'R' => {
                self.enter_insert(cx, true);
                self.insert.repeat = count;
                return;
            }
            _ => {}
        }
        self.enter_insert(cx, false);
        self.insert.repeat = count;
    }
}
