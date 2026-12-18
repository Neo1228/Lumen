//! The engine: key dispatch, mode changes, undo groups, `.` repeat and macros. The rest of the
//! grammar lives in `normal` (counts, operators, motions), `ops` (what an operator does),
//! `insert` and `cmdline`.

mod cmdline;
mod insert;
mod normal;
mod number;
mod ops;

use super::buffer::{Buffer, Edit};
use super::ex::Substitute;
use super::motion::FindState;
use super::pattern::Pattern;
use super::register::Registers;
use super::{CmdKind, Mode, Options, Selection, VimEvent, VimHost, VimKey, VisualKind};

/// Largest nesting of macros calling macros.
const MAX_MACRO_DEPTH: u32 = 20;
/// Most keys one macro or `.` replay may feed (a macro that calls itself would not end).
const MAX_REPLAY_KEYS: usize = 200_000;
/// Undo groups kept.
const MAX_UNDO: usize = 500;

/// Everything the handlers touch besides the engine itself.
pub(super) struct Cx<'a> {
    pub(super) buf: &'a mut Buffer,
    pub(super) host: &'a mut dyn VimHost,
}

/// One undoable command: its edits, in the order they were made.
#[derive(Clone, Debug)]
struct Group {
    edits: Vec<Edit>,
    /// Cursor when the command that made the first edit started.
    cursor_before: usize,
}

#[derive(Debug, Default)]
struct UndoLog {
    done: Vec<Group>,
    undone: Vec<Group>,
    open: Option<Group>,
}

/// The pending command being typed (`"a3d2w` is register, count, operator, count, motion).
#[derive(Clone, Debug, Default)]
pub(super) struct Pending {
    pub(super) register: Option<char>,
    pub(super) count: Option<usize>,
    pub(super) op: Option<normal::Op>,
    pub(super) op_count: Option<usize>,
    pub(super) awaiting: Option<normal::Await>,
    /// The command's keys without counts and register, for `.`.
    pub(super) keys: Vec<VimKey>,
}

impl Pending {
    pub(super) fn idle(&self) -> bool {
        self.register.is_none()
            && self.count.is_none()
            && self.op.is_none()
            && self.op_count.is_none()
            && self.awaiting.is_none()
    }
}

/// A repeatable change.
#[derive(Clone, Debug)]
pub(super) struct Dot {
    pub(super) register: Option<char>,
    pub(super) count: Option<usize>,
    pub(super) keys: Vec<VimKey>,
    /// A change made from Visual mode repeats on a region of the same size.
    pub(super) visual: Option<VisualShape>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct VisualShape {
    pub(super) kind: VisualKind,
    pub(super) lines: usize,
    pub(super) columns: usize,
    /// A block that was extended with `$`.
    pub(super) to_end: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Visual {
    pub(super) anchor: usize,
    pub(super) kind: VisualKind,
    /// Block mode with `$`: every row extends to its line end.
    pub(super) to_end: bool,
}

#[derive(Clone, Debug, Default)]
pub(super) struct CmdLine {
    pub(super) text: String,
    pub(super) kind: Option<CmdKind>,
    /// The operator waiting for a `/` search motion.
    pub(super) pending: Option<Pending>,
    pub(super) ex_history: Vec<String>,
    pub(super) search_history: Vec<String>,
    pub(super) history_at: Option<usize>,
    /// The command line was opened from Visual mode and returns there.
    pub(super) from_visual: bool,
    /// After `CTRL-R`: 1 waits for a register name, 2 after `CTRL-R CTRL-R`.
    pub(super) awaiting_register: u8,
}

/// The active search.
#[derive(Clone, Debug)]
pub(super) struct SearchState {
    pub(super) pattern: String,
    pub(super) forward: bool,
    pub(super) offset: Option<super::motion::SearchOffset>,
}

/// The Vim engine for one buffer.
#[derive(Debug, Default)]
pub struct Vim {
    pub(super) mode: Mode,
    pub(super) pending: Pending,
    pub(super) regs: Registers,
    pub(super) opts: Options,
    pub(super) goal: Option<usize>,
    pub(super) last_find: Option<FindState>,
    pub(super) search: Option<SearchState>,
    pub(super) no_highlight: bool,
    pub(super) visual: Option<Visual>,
    /// The kind of the last Visual selection and whether the cursor was at its end; the ends
    /// are the `'<` and `'>` marks.
    pub(super) last_visual: Option<(VisualKind, bool)>,
    pub(super) cmdline: CmdLine,
    undo: UndoLog,
    pub(super) insert: insert::Insert,
    pub(super) dot: Option<Dot>,
    pub(super) dot_build: Option<Dot>,
    /// Depth of `.`/macro replay: nothing is recorded and undo groups stay open meanwhile.
    pub(super) replaying: u32,
    /// Depth of `.` itself: what it runs is not recorded as a new repeatable change.
    pub(super) dotting: u32,
    pub(super) macro_rec: Option<(char, Vec<VimKey>)>,
    pub(super) last_macro: Option<char>,
    pub(super) message: Option<String>,
    pub(super) last_sub: Option<Substitute>,
    /// A `:s///c` waiting for `y`, `n`, `a`, `q` or `l`.
    /// Where a motion that continues an earlier one started (`/a/;/b/`), for an operator's span.
    pub(super) motion_origin: Option<usize>,
    /// `CTRL-O` in Insert mode: the insert to go back to after one Normal command, and whether
    /// the cursor stood at the end of its line.
    pub(super) insert_resume: Option<(insert::Insert, bool, usize)>,
    /// The line `U` restores: a mark at its start and its text before the changes.
    pub(super) line_undo: Option<String>,
    pub(super) sub_confirm: Option<Box<cmdline::SubState>>,
    pub(super) events: Vec<VimEvent>,
    replay_budget: usize,
    /// How many times a visual `>` / `<` shifts (its count).
    pub(super) shift_times: usize,
    /// An operator is running on a Visual selection (no linewise promotion).
    pub(super) visual_op: bool,
}

impl Vim {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn options(&self) -> &Options {
        &self.opts
    }

    pub fn options_mut(&mut self) -> &mut Options {
        &mut self.opts
    }

    /// The mode line text (`-- INSERT --` is the host's to draw; this is the bare label).
    pub fn mode_label(&self) -> &'static str {
        self.mode.label()
    }

    /// Message the last command wants shown (taken: a second call returns `None`).
    pub fn take_message(&mut self) -> Option<String> {
        self.message.take()
    }

    /// Keys typed so far in a pending command, as Vim's `showcmd` shows them (`"a2d`).
    pub fn pending_keys(&self) -> String {
        let mut out = String::new();
        if let Some(reg) = self.pending.register {
            out.push('"');
            out.push(reg);
        }
        if let Some(count) = self.pending.count {
            out.push_str(&count.to_string());
        }
        for key in &self.pending.keys {
            out.push_str(&normal::key_text(*key));
        }
        if let Some(count) = self.pending.op_count {
            out.push_str(&count.to_string());
        }
        out
    }

    /// The open command line: its prompt and text.
    pub fn command_line(&self) -> Option<(char, &str)> {
        match self.mode {
            Mode::Command(kind) => Some((kind.prompt(), self.cmdline.text.as_str())),
            _ => None,
        }
    }

    /// The pattern to highlight: the active search while `hlsearch` is on and not cleared, or the
    /// text being typed after `/` with `incsearch`. Returns the Vim pattern and its case flags.
    pub fn highlight_pattern(&self) -> Option<(&str, bool, bool)> {
        let case = (self.opts.ignore_case, self.opts.smart_case);
        if let Mode::Command(kind) = self.mode
            && kind != CmdKind::Ex
            && self.opts.incsearch
            && !self.cmdline.text.is_empty()
        {
            return Some((&self.cmdline.text, case.0, case.1));
        }
        if self.opts.hlsearch && !self.no_highlight {
            let search = self.search.as_ref()?;
            return Some((&search.pattern, case.0, case.1));
        }
        None
    }

    /// The ranges to highlight in `text`: every match of the pattern [`Self::highlight_pattern`]
    /// names, found with Vim's own pattern syntax (`\v`, `\zs`, `\n`, look-arounds), at most `limit`
    /// of them. `None` when nothing is highlighted or the pattern is not valid.
    pub fn highlight_ranges(
        &self,
        text: &str,
        limit: usize,
    ) -> Option<Vec<std::ops::Range<usize>>> {
        let (pattern, _, _) = self.highlight_pattern()?;
        let compiled = self.finder(pattern).ok()?;
        let mut out = Vec::new();
        let mut from = 0;
        while out.len() < limit {
            let Some(found) = compiled.find_at(text, from) else {
                break;
            };
            if found.end > found.start {
                out.push(found.start..found.end);
                from = found.end;
            } else {
                from = found.end + text[found.end..].chars().next().map_or(1, char::len_utf8);
            }
            if from > text.len() {
                break;
            }
        }
        Some(out)
    }

    /// The selection to paint in Visual mode.
    pub fn selection(&self, buf: &Buffer) -> Option<Selection> {
        let visual = self
            .visual
            .filter(|_| matches!(self.mode, Mode::Visual(_)))?;
        Some(Selection {
            kind: visual.kind,
            spans: ops::visual_spans(buf, visual),
        })
    }

    /// Feed one key. Returns what the host must do.
    pub fn key(&mut self, key: VimKey, buf: &mut Buffer, host: &mut dyn VimHost) -> Vec<VimEvent> {
        let mut cx = Cx { buf, host };
        self.replay_budget = MAX_REPLAY_KEYS;
        self.feed(key, &mut cx, true);
        std::mem::take(&mut self.events)
    }

    /// Text arrived from outside (paste, IME commit). Insert and Replace mode type it; Normal and
    /// Visual mode put it before the cursor as `P` would, so pasted text never runs as commands.
    pub fn paste_text(&mut self, text: &str, buf: &mut Buffer, host: &mut dyn VimHost) {
        let mut cx = Cx { buf, host };
        match self.mode {
            Mode::Insert | Mode::Replace => {
                for ch in text.chars() {
                    let key = if ch == '\n' {
                        VimKey::Enter
                    } else {
                        VimKey::Char(ch)
                    };
                    self.feed(key, &mut cx, true);
                }
            }
            Mode::Command(_) => self
                .cmdline
                .text
                .push_str(text.lines().next().unwrap_or_default()),
            _ => {
                if matches!(self.mode, Mode::Visual(_)) {
                    self.feed(VimKey::Escape, &mut cx, false);
                }
                let content = super::Reg::from_clipboard(text.to_owned());
                ops::paste_content(cx.buf, &content, true, 1, true);
                cx.buf.clamp_normal();
                self.after_key_public(&mut cx);
            }
        }
    }

    fn after_key_public(&mut self, cx: &mut Cx<'_>) {
        let before = cx.buf.cursor;
        self.after_key(cx, before);
    }

    /// Let the host edit the buffer (find/replace, formatting, a comment toggle) as one undoable
    /// step of the engine's own history. Leaves Insert/Visual mode first, like Vim's `:` would.
    pub fn external_edit(
        &mut self,
        buf: &mut Buffer,
        host: &mut dyn VimHost,
        edit: impl FnOnce(&mut Buffer),
    ) {
        let mut cx = Cx { buf, host };
        if self.mode != Mode::Normal || !self.pending.idle() {
            self.feed(VimKey::Escape, &mut cx, false);
            self.pending = Pending::default();
        }
        let before = cx.buf.cursor;
        self.close_undo_group();
        edit(cx.buf);
        self.after_key(&mut cx, before);
        self.close_undo_group();
    }

    /// Cmd+Z / Cmd+Shift+Z: undo or redo whatever mode the engine is in.
    pub fn undo_redo(&mut self, redo: bool, buf: &mut Buffer, host: &mut dyn VimHost) {
        let mut cx = Cx { buf, host };
        if self.mode != Mode::Normal || !self.pending.idle() {
            self.feed(VimKey::Escape, &mut cx, false);
            self.pending = Pending::default();
        }
        let key = if redo {
            VimKey::Ctrl('r')
        } else {
            VimKey::Char('u')
        };
        self.feed(key, &mut cx, false);
    }

    /// Fill register `name` (for macros defined outside the engine, and tests).
    pub fn set_register(&mut self, name: char, text: &str, host: &mut dyn VimHost) {
        let content = super::Reg::chars(text);
        self.regs.yank(Some(name), content, host, false);
    }

    /// Text of the unnamed register (what `p` would put), for tests and status displays.
    pub fn unnamed_register(&self) -> Option<&str> {
        self.regs.unnamed_text()
    }

    /// Replace the text from outside (reload, formatter): history that no longer fits is dropped.
    pub fn reset_history(&mut self) {
        self.undo = UndoLog::default();
    }

    pub(super) fn feed(&mut self, key: VimKey, cx: &mut Cx<'_>, record: bool) {
        if record
            && self.replaying == 0
            && let Some((_, keys)) = self.macro_rec.as_mut()
        {
            keys.push(key);
        }
        let before = cx.buf.cursor;
        if self.sub_confirm.is_some() {
            self.sub_confirm_key(key, cx);
            self.after_key(cx, before);
            return;
        }
        match self.mode {
            Mode::Normal => {
                self.normal_key(key, cx);
                // `CTRL-O` in Insert mode: back to typing after the command.
                if self.mode == Mode::Normal
                    && self.pending.idle()
                    && let Some((saved, at_end, line)) = self.insert_resume.take()
                {
                    let last = cx.buf.last_char_of_line(cx.buf.cursor);
                    // Back at the end of the line it was left at, or after `$`: past the last character.
                    let eol = (at_end && cx.buf.line_of(cx.buf.cursor) == line)
                        || self.goal == Some(usize::MAX);
                    if eol
                        && cx.buf.cursor == last
                        && cx.buf.char_at(last).is_some_and(|c| c != '\n')
                    {
                        cx.buf.cursor = cx.buf.line_end(last);
                    }
                    self.insert = saved;
                    self.mode = Mode::Insert;
                }
            }
            Mode::Insert | Mode::Replace => self.insert_key(key, cx),
            Mode::Visual(_) => self.visual_key(key, cx),
            Mode::Command(kind) => self.cmdline_key(key, kind, cx),
        }
        self.after_key(cx, before);
    }

    fn after_key(&mut self, cx: &mut Cx<'_>, before: usize) {
        let edits = cx.buf.drain_journal();
        if !edits.is_empty() {
            self.note_line_change(cx.buf, &edits);
            // `'.` is where the last edit landed; a new undoable change starts a change-list entry.
            let last = edits.last().map_or(before, |edit| edit.at);
            cx.buf.note_change(last, self.undo.open.is_none());
            self.goal = None;
            self.undo.undone.clear();
            self.undo
                .open
                .get_or_insert_with(|| Group {
                    edits: Vec::new(),
                    cursor_before: before,
                })
                .edits
                .extend(edits);
        }
        if matches!(self.mode, Mode::Normal | Mode::Visual(_)) {
            if matches!(self.mode, Mode::Normal) {
                cx.buf.clamp_normal();
                // The cursor of a closed fold rests on its first line.
                if self.pending.idle() && cx.buf.has_folds() {
                    let line = cx.buf.line_of(cx.buf.cursor);
                    if let Some((first, _)) = cx.buf.closed_fold(line).filter(|f| f.0 != line) {
                        let column = self.goal.unwrap_or_else(|| cx.buf.column(cx.buf.cursor));
                        cx.buf.cursor = cx.buf.at_column(cx.buf.offset_of_line(first), column);
                        cx.buf.clamp_normal();
                    }
                }
            } else {
                cx.buf.cursor = cx.buf.cursor.min(cx.buf.len());
            }
            if self.pending.idle() && self.replaying == 0 && self.sub_confirm.is_none() {
                self.close_undo_group();
            }
        }
    }

    /// Remember what a line looked like before the changes that stayed inside it, for `U`.
    fn note_line_change(&mut self, buf: &mut Buffer, edits: &[Edit]) {
        const U_MARK: char = '\u{F900}';
        let single_line = edits
            .iter()
            .all(|e| !e.removed.contains('\n') && !e.inserted.contains('\n'));
        let Some(first) = edits.first() else {
            return;
        };
        if !single_line {
            buf.clear_mark(U_MARK);
            self.line_undo = None;
            return;
        }
        let line_start = buf.line_start(first.at.min(buf.len()));
        let same_line = buf
            .mark(U_MARK)
            .is_some_and(|at| at == line_start && self.line_undo.is_some());
        if same_line {
            return;
        }
        let mut text = buf.line_text(line_start).to_owned();
        for edit in edits.iter().rev() {
            let rel = edit.at.saturating_sub(line_start).min(text.len());
            let end = (rel + edit.inserted.len()).min(text.len());
            if text.is_char_boundary(rel) && text.is_char_boundary(end) {
                text.replace_range(rel..end, &edit.removed);
            }
        }
        buf.set_mark(U_MARK, line_start);
        self.line_undo = Some(text);
    }

    /// `U`: put the line back as it was before the latest changes made in it. `U` itself can be
    /// undone with `U` again.
    pub(super) fn undo_line(&mut self, cx: &mut Cx<'_>) {
        const U_MARK: char = '\u{F900}';
        let (Some(original), Some(at)) = (self.line_undo.take(), cx.buf.mark(U_MARK)) else {
            return;
        };
        let start = cx.buf.line_start(at);
        let current = cx.buf.line_text(start).to_owned();
        cx.buf.replace(start..start + current.len(), &original);
        cx.buf.cursor = start;
        // What `U` replaced is what a second `U` brings back.
        self.line_undo = Some(current);
        cx.buf.set_mark(U_MARK, start);
    }

    fn close_undo_group(&mut self) {
        if let Some(group) = self.undo.open.take() {
            self.undo.done.push(group);
            if self.undo.done.len() > MAX_UNDO {
                self.undo.done.remove(0);
            }
        }
    }

    /// `u`: undo `count` groups.
    pub(super) fn undo(&mut self, count: usize, cx: &mut Cx<'_>) {
        self.close_undo_group();
        let mut applied = 0;
        for _ in 0..count {
            let Some(group) = self.undo.done.pop() else {
                break;
            };
            let at = group.edits.iter().map(|e| e.at).min().unwrap_or(0);
            for edit in group.edits.iter().rev() {
                let end = edit.at + edit.inserted.len();
                cx.buf.replace(edit.at..end, &edit.removed);
            }
            cx.buf.drain_journal();
            let whole_lines = group
                .edits
                .iter()
                .any(|e| e.at == at && e.inserted.ends_with('\n') && e.removed.is_empty());
            cx.buf.cursor = undo_cursor(cx.buf, at, group.cursor_before_in_text(), whole_lines);
            self.undo.undone.push(group);
            applied += 1;
        }
        self.message = Some(if applied == 0 {
            "Already at oldest change".into()
        } else {
            format!(
                "{applied} change{} undone",
                if applied == 1 { "" } else { "s" }
            )
        });
        self.goal = None;
    }

    /// `:undo N`: go to the text as it was after change `N` (0 is the original).
    pub(super) fn undo_to(&mut self, target: usize, cx: &mut Cx<'_>) {
        self.close_undo_group();
        let have = self.undo.done.len();
        if target < have {
            self.undo(have - target, cx);
        } else if target > have {
            self.redo(target - have, cx);
        }
    }

    /// Ctrl-R: redo `count` groups.
    pub(super) fn redo(&mut self, count: usize, cx: &mut Cx<'_>) {
        self.close_undo_group();
        let mut applied = 0;
        for _ in 0..count {
            let Some(group) = self.undo.undone.pop() else {
                break;
            };
            let at = group.edits.iter().map(|e| e.at).min().unwrap_or(0);
            for edit in &group.edits {
                let end = edit.at + edit.removed.len();
                cx.buf.replace(edit.at..end, &edit.inserted);
            }
            cx.buf.drain_journal();
            cx.buf.cursor = undo_cursor(cx.buf, at, group.cursor_before_in_text(), false);
            self.undo.done.push(group);
            applied += 1;
        }
        self.message = Some(if applied == 0 {
            "Already at newest change".into()
        } else {
            format!(
                "{applied} change{} redone",
                if applied == 1 { "" } else { "s" }
            )
        });
        self.goal = None;
    }

    /// Replay `keys` as if typed (for `.` and macros). One undo group covers the whole replay.
    pub(super) fn replay(&mut self, keys: &[VimKey], cx: &mut Cx<'_>) {
        if self.replaying >= MAX_MACRO_DEPTH {
            self.message = Some("E169: Command too recursive".into());
            return;
        }
        self.replaying += 1;
        for key in keys {
            if self.replay_budget == 0 {
                break;
            }
            self.replay_budget -= 1;
            self.feed(*key, cx, false);
        }
        self.replaying -= 1;
        // The undo group stays open: the typed command that started the replay closes it.
    }

    /// `.`: repeat the last change, with `count` replacing its own.
    pub(super) fn repeat_dot(&mut self, count: Option<usize>, cx: &mut Cx<'_>) {
        let Some(dot) = self.dot.clone() else {
            return;
        };
        let count = count.or(dot.count);
        // A numbered register moves on to the next one each time (`"1p...` walks the delete
        // history).
        let register = dot.register.map(|name| {
            if ('1'..'9').contains(&name) {
                char::from(name as u8 + 1)
            } else {
                name
            }
        });
        if let Some(shape) = dot.visual {
            ops::reselect_shape(self, shape, cx);
        }
        let mut keys: Vec<VimKey> = Vec::new();
        if let Some(register) = register {
            keys.push(VimKey::Char('"'));
            keys.push(VimKey::Char(register));
        }
        if dot.visual.is_none()
            && let Some(count) = count
        {
            keys.extend(count.to_string().chars().map(VimKey::Char));
        }
        keys.extend(dot.keys.iter().copied());
        self.dotting += 1;
        self.replay(&keys, cx);
        self.dotting -= 1;
        // The replayed keys re-recorded nothing; the dot stays as it was.
        self.dot = Some(Dot {
            count,
            register,
            ..dot
        });
    }

    /// `@x`: run register `x` as keys.
    pub(super) fn play_macro(&mut self, name: char, count: usize, cx: &mut Cx<'_>) {
        let name = if name == '@' {
            let Some(last) = self.last_macro else {
                self.message = Some("E748: No previously used register".into());
                return;
            };
            last
        } else {
            name
        };
        let Some(text) = self.regs.text(name).map(str::to_owned) else {
            self.message = Some(format!("E748: Register {name} is empty"));
            return;
        };
        self.last_macro = Some(name);
        let keys = decode_keys(&text);
        for _ in 0..count {
            self.replay(&keys, cx);
        }
    }
}

impl Group {
    fn cursor_before_in_text(&self) -> usize {
        self.cursor_before
    }
}

/// Where the cursor lands after undoing or redoing a change that began at `at`: on the first
/// changed line (the line above when whole lines were taken away), in the column it had before
/// the change when that is the same line, else at the first non-blank (`:help undo`).
fn undo_cursor(buf: &Buffer, at: usize, before: usize, whole_lines_removed: bool) -> usize {
    let at = at.min(buf.len());
    let mut line = buf.line_of(at);
    if whole_lines_removed && line > 0 && at == buf.line_start(at) {
        line -= 1;
    }
    let start = buf.offset_of_line(line);
    if buf.line_of(before.min(buf.len())) == line {
        let col = buf.column(before.min(buf.len()));
        return buf.at_column(start, col);
    }
    buf.first_nonblank(start)
}

/// Keys as register text: printable characters as themselves, specials as control characters or
/// the private-use codes macOS uses for function keys.
pub(super) fn encode_keys(keys: &[VimKey]) -> String {
    keys.iter()
        .map(|key| match key {
            VimKey::Char(ch) => *ch,
            VimKey::Ctrl(ch) => char::from(((*ch as u8).to_ascii_lowercase() & 0x1f).max(1)),
            VimKey::Escape => '\x1b',
            VimKey::Enter => '\r',
            VimKey::Backspace => '\x08',
            VimKey::Tab => '\t',
            VimKey::Up => '\u{F700}',
            VimKey::Down => '\u{F701}',
            VimKey::Left => '\u{F702}',
            VimKey::Right => '\u{F703}',
            VimKey::Delete => '\u{F728}',
            VimKey::Home => '\u{F729}',
            VimKey::End => '\u{F72B}',
            VimKey::PageUp => '\u{F72C}',
            VimKey::PageDown => '\u{F72D}',
        })
        .collect()
}

pub(super) fn decode_keys(text: &str) -> Vec<VimKey> {
    text.chars()
        .map(|ch| match ch {
            '\x1b' => VimKey::Escape,
            '\r' | '\n' => VimKey::Enter,
            '\x08' => VimKey::Backspace,
            '\t' => VimKey::Tab,
            '\u{F700}' => VimKey::Up,
            '\u{F701}' => VimKey::Down,
            '\u{F702}' => VimKey::Left,
            '\u{F703}' => VimKey::Right,
            '\u{F728}' => VimKey::Delete,
            '\u{F729}' => VimKey::Home,
            '\u{F72B}' => VimKey::End,
            '\u{F72C}' => VimKey::PageUp,
            '\u{F72D}' => VimKey::PageDown,
            c if (c as u32) < 0x20 => VimKey::Ctrl(char::from(c as u8 + b'a' - 1)),
            c => VimKey::Char(c),
        })
        .collect()
}

impl Vim {
    pub(super) fn finder(&self, pattern: &str) -> Result<Pattern, String> {
        let previous = self
            .last_sub
            .as_ref()
            .map_or("", |sub| sub.replacement.as_str());
        Pattern::new(
            pattern,
            self.opts.ignore_case,
            self.opts.smart_case,
            previous,
        )
    }
}
