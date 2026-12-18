//! Normal- and Visual-mode key handling: `["x][count]{operator}[count]{motion}` and the single
//! commands (`x p u . J r ~ i a o v q @ m ...`).

mod commands;
mod motions;
mod visual;

use super::super::motion::{FindState, Motion};
use super::super::{CmdKind, Mode, VimEvent, VimKey};
use super::{Cx, Dot, Pending, Vim, ops};

/// An operator: acts on the text a motion or object covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::vim) enum Op {
    Delete,
    Change,
    Yank,
    ShiftRight,
    ShiftLeft,
    Indent,
    Lower,
    Upper,
    Toggle,
    Rot13,
    /// `zf`: create a fold over the lines of a motion.
    Fold,
}

impl Op {
    /// The key that, typed again, makes the operator work on lines (`dd`, `>>`, `guu`).
    const fn doubled(self) -> char {
        match self {
            Self::Delete => 'd',
            Self::Change => 'c',
            Self::Yank => 'y',
            Self::ShiftRight => '>',
            Self::ShiftLeft => '<',
            Self::Indent => '=',
            Self::Lower => 'u',
            Self::Upper => 'U',
            Self::Toggle => '~',
            Self::Rot13 => '?',
            // `zf` has no doubled form; `zF` stands for it.
            Self::Fold => '\0',
        }
    }

    fn from_g(ch: char) -> Option<Self> {
        Some(match ch {
            'u' => Self::Lower,
            'U' => Self::Upper,
            '~' => Self::Toggle,
            '?' => Self::Rot13,
            _ => return None,
        })
    }

    /// Operators that change text (so `.` repeats them).
    pub(super) fn changes(self) -> bool {
        self != Self::Yank
    }
}

/// What the pending command waits for next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::vim) enum Await {
    Register,
    G,
    Z,
    Find {
        forward: bool,
        till: bool,
    },
    ReplaceChar,
    SetMark,
    GotoMark {
        exact: bool,
        jump: bool,
    },
    Object {
        around: bool,
    },
    MacroRecord,
    MacroPlay,
    BigZ,
    /// After `[` or `]`.
    Bracket {
        forward: bool,
    },
}

pub(super) fn key_text(key: VimKey) -> String {
    match key {
        VimKey::Char(ch) => ch.to_string(),
        VimKey::Ctrl(ch) => format!("^{}", ch.to_ascii_uppercase()),
        VimKey::Escape => "<Esc>".into(),
        VimKey::Enter => "<CR>".into(),
        other => format!("<{other:?}>"),
    }
}

/// The motion a key stands for, without its argument key.
enum MotionKey {
    Plain(Motion),
    NeedsChar { forward: bool, till: bool },
}

fn motion_key(key: VimKey) -> Option<MotionKey> {
    use Motion::*;
    Some(MotionKey::Plain(match key {
        VimKey::Left | VimKey::Backspace | VimKey::Char('h') => Left,
        VimKey::Right | VimKey::Char('l' | ' ') => Right,
        VimKey::Up | VimKey::Char('k') => Up,
        VimKey::Down | VimKey::Char('j') => Down,
        VimKey::Char('w') => Word { big: false },
        VimKey::Char('W') => Word { big: true },
        VimKey::Char('b') => WordBack { big: false },
        VimKey::Char('B') => WordBack { big: true },
        VimKey::Char('e') => WordEnd { big: false },
        VimKey::Char('E') => WordEnd { big: true },
        VimKey::Char('0') | VimKey::Home => LineStart,
        VimKey::Char('^') => FirstNonBlank,
        VimKey::Char('$') | VimKey::End => LineEnd,
        VimKey::Char('|') => Column,
        VimKey::Char('G') => FileEnd,
        VimKey::Char(';') => RepeatFind { reverse: false },
        VimKey::Char(',') => RepeatFind { reverse: true },
        VimKey::Char('%') => MatchPair,
        VimKey::Char(')') => Sentence { forward: true },
        VimKey::Char('(') => Sentence { forward: false },
        VimKey::Char('}') => ParagraphForward,
        VimKey::Char('{') => ParagraphBack,
        VimKey::Char('H') => ScreenTop,
        VimKey::Char('M') => ScreenMiddle,
        VimKey::Char('L') => ScreenBottom,
        VimKey::Char('+') | VimKey::Enter => NextLine,
        VimKey::Char('-') => PrevLine,
        VimKey::Char('_') => ThisLine,
        VimKey::Char('n') => SearchNext { reverse: false },
        VimKey::Char('N') => SearchNext { reverse: true },
        VimKey::Char('f') => {
            return Some(MotionKey::NeedsChar {
                forward: true,
                till: false,
            });
        }
        VimKey::Char('F') => {
            return Some(MotionKey::NeedsChar {
                forward: false,
                till: false,
            });
        }
        VimKey::Char('t') => {
            return Some(MotionKey::NeedsChar {
                forward: true,
                till: true,
            });
        }
        VimKey::Char('T') => {
            return Some(MotionKey::NeedsChar {
                forward: false,
                till: true,
            });
        }
        _ => return None,
    }))
}

impl Vim {
    pub(super) fn count_value(&self) -> Option<usize> {
        match (self.pending.count, self.pending.op_count) {
            (None, None) => None,
            (a, b) => Some(
                a.unwrap_or(1)
                    .saturating_mul(b.unwrap_or(1))
                    .min(99_999_999),
            ),
        }
    }

    pub(super) fn count_or_one(&self) -> usize {
        self.count_value().unwrap_or(1)
    }

    /// End the pending command. `repeatable` commands become the `.` command.
    pub(super) fn complete(&mut self, repeatable: bool) {
        if repeatable && self.dotting == 0 {
            let dot = Dot {
                register: self.pending.register,
                count: self.count_value(),
                keys: self.pending.keys.clone(),
                visual: None,
            };
            if matches!(self.mode, Mode::Insert | Mode::Replace) {
                self.dot_build = Some(dot);
            } else {
                self.dot = Some(dot);
            }
        }
        self.pending = Pending::default();
    }

    pub(super) fn cancel_pending(&mut self) {
        self.pending = Pending::default();
    }

    pub(super) fn start_count(&mut self, digit: char) -> bool {
        let value = digit as usize - '0' as usize;
        let slot = if self.pending.op.is_some() {
            &mut self.pending.op_count
        } else {
            &mut self.pending.count
        };
        if digit == '0' && slot.is_none() {
            return false;
        }
        *slot = Some(
            slot.unwrap_or(0)
                .saturating_mul(10)
                .saturating_add(value)
                .min(99_999_999),
        );
        true
    }

    pub(super) fn normal_key(&mut self, key: VimKey, cx: &mut Cx<'_>) {
        if self.pending.idle() {
            self.message = None;
        }
        if matches!(key, VimKey::Escape | VimKey::Ctrl('[')) {
            self.cancel_pending();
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
        self.dispatch(key, cx, false);
    }

    /// A key at the start of a command (or an operator's argument), for Normal and Visual mode.
    pub(super) fn dispatch(&mut self, key: VimKey, cx: &mut Cx<'_>, visual: bool) {
        let op_pending = self.pending.op.is_some();
        if let Some(op) = self.pending.op
            && key == VimKey::Char(op.doubled())
        {
            self.double_op(op, cx);
            return;
        }
        match key {
            VimKey::Char(ch @ ('\'' | '`')) => {
                self.pending.awaiting = Some(Await::GotoMark {
                    exact: ch == '`',
                    jump: true,
                });
            }
            VimKey::Char(ch @ ('/' | '?')) => {
                self.begin_cmdline(
                    if ch == '/' {
                        CmdKind::SearchForward
                    } else {
                        CmdKind::SearchBackward
                    },
                    cx,
                );
            }
            VimKey::Char('"') => {
                self.pending.keys.pop();
                self.pending.awaiting = Some(Await::Register);
            }
            VimKey::Char(ch @ ('*' | '#')) if op_pending => {
                self.search_word(ch == '*', true, cx);
            }
            VimKey::Char('g') => self.pending.awaiting = Some(Await::G),
            VimKey::Char(ch @ ('[' | ']')) => {
                self.pending.awaiting = Some(Await::Bracket { forward: ch == ']' });
            }
            VimKey::Char('z') if !op_pending => self.pending.awaiting = Some(Await::Z),
            VimKey::Char('Z') if !op_pending && !visual => {
                self.pending.awaiting = Some(Await::BigZ)
            }
            VimKey::Char('i' | 'a') if op_pending || visual => {
                self.pending.awaiting = Some(Await::Object {
                    around: key == VimKey::Char('a'),
                });
            }
            VimKey::Char(ch @ ('d' | 'c' | 'y' | '>' | '<' | '=')) => {
                let op = match ch {
                    'd' => Op::Delete,
                    'c' => Op::Change,
                    'y' => Op::Yank,
                    '>' => Op::ShiftRight,
                    '<' => Op::ShiftLeft,
                    _ => Op::Indent,
                };
                if visual {
                    self.visual_operator(op, cx);
                } else {
                    self.operator_key(op, cx);
                }
            }
            _ => {
                if let Some(motion) = motion_key(key) {
                    match motion {
                        MotionKey::Plain(motion) => self.run_motion(motion, cx),
                        MotionKey::NeedsChar { forward, till } => {
                            self.pending.awaiting = Some(Await::Find { forward, till });
                        }
                    }
                } else if op_pending {
                    self.cancel_pending();
                } else if visual {
                    self.visual_command(key, cx);
                } else {
                    self.command(key, cx);
                }
            }
        }
    }

    pub(super) fn operator_key(&mut self, op: Op, cx: &mut Cx<'_>) {
        match self.pending.op {
            None => self.pending.op = Some(op),
            Some(current) if current == op => self.double_op(op, cx),
            Some(_) => self.cancel_pending(),
        }
    }

    /// `dd`, `>>`, `gUU`: the operator on `count` lines.
    pub(super) fn double_op(&mut self, op: Op, cx: &mut Cx<'_>) {
        let count = self.count_or_one();
        let start = cx.buf.line_start(cx.buf.cursor);
        let last = cx.buf.line_count().saturating_sub(1);
        let line = cx.buf.line_of(start);
        // `3dd` on the last line fails; elsewhere the count is clamped (`cursor_down`).
        if line >= last && count > 1 {
            self.cancel_pending();
            return;
        }
        let end_line = (line + count - 1).min(last);
        let end_start = cx.buf.offset_of_line(end_line);
        let end = cx.buf.line_end(end_start);
        let end = (end + 1).min(cx.buf.len());
        let span = ops::Span::lines(start, end);
        let cursor = cx.buf.cursor;
        self.run_op(op, span, cursor, cx);
        self.complete(op.changes());
    }

    pub(super) fn continue_await(&mut self, wait: Await, key: VimKey, cx: &mut Cx<'_>) {
        if wait == Await::Register {
            // The register name is not part of the command `.` repeats.
            self.pending.keys.pop();
        }
        if wait == Await::G
            && let VimKey::Ctrl(ch @ ('a' | 'x')) = key
        {
            if matches!(self.mode, Mode::Visual(_)) {
                self.visual_increment(ch == 'x', true, cx);
            } else {
                self.cancel_pending();
            }
            return;
        }
        let key = match key {
            VimKey::Enter if wait == Await::ReplaceChar => VimKey::Char('\n'),
            VimKey::Enter if wait == Await::Z => VimKey::Char('\r'),
            other => other,
        };
        let VimKey::Char(ch) = key else {
            self.cancel_pending();
            return;
        };
        match wait {
            Await::Register => {
                if super::super::Registers::is_valid(ch) {
                    self.pending.register = Some(ch);
                } else {
                    self.cancel_pending();
                }
            }
            Await::G => self.g_key(ch, cx),
            Await::Bracket { forward } => self.bracket_key(forward, ch, cx),
            Await::Z => self.z_key(ch, cx),
            Await::BigZ => {
                match ch {
                    'Z' => self.events.push(VimEvent::WriteQuit),
                    'Q' => self.events.push(VimEvent::Quit { force: true }),
                    _ => {}
                }
                self.complete(false);
            }
            Await::Find { forward, till } => {
                self.last_find = Some(FindState { ch, forward, till });
                self.run_motion(Motion::Find { ch, forward, till }, cx);
            }
            Await::ReplaceChar => self.replace_chars(ch, cx),
            Await::SetMark => {
                if ch.is_ascii_alphabetic() || matches!(ch, '\'' | '`' | '<' | '>' | '[' | ']') {
                    let at = cx.buf.cursor;
                    cx.buf.set_mark(if ch == '`' { '\'' } else { ch }, at);
                }
                self.complete(false);
            }
            Await::GotoMark { exact, jump } => {
                let name = if ch == '`' { '\'' } else { ch };
                self.run_motion(Motion::Mark { name, exact, jump }, cx);
            }
            Await::Object { around } => self.object_key(ch, around, cx),
            Await::MacroRecord => {
                if ch.is_ascii_alphanumeric() || ch == '"' {
                    self.macro_rec = Some((ch, Vec::new()));
                    self.message = Some(format!("recording @{ch}"));
                }
                self.complete(false);
            }
            Await::MacroPlay if ch == ':' || (ch == '@' && self.last_macro == Some(':')) => {
                // `@:` repeats the last command line, `@@` after it again.
                let count = self.count_or_one();
                self.pending = Pending::default();
                self.last_macro = Some(':');
                if let Some(text) = self.regs.text(':').map(str::to_owned) {
                    for _ in 0..count {
                        self.ex(&text, cx);
                    }
                }
            }
            Await::MacroPlay => {
                let count = self.count_or_one();
                self.pending = Pending::default();
                self.play_macro(ch, count, cx);
            }
        }
    }
}
