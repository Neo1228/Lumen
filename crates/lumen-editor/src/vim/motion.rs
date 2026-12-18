//! Cursor motions (`:help motion.txt`). A [`Motion`] plus a count and a [`MotionCtx`] resolve to a
//! [`Landing`]: where the cursor ends up and how an operator reads the span (linewise, inclusive).

use super::buffer::Buffer;
use super::pattern::Pattern;

/// A motion key, count not included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    /// `w` / `W`.
    Word {
        big: bool,
    },
    /// `b` / `B`.
    WordBack {
        big: bool,
    },
    /// `e` / `E`.
    WordEnd {
        big: bool,
    },
    /// `ge` / `gE`.
    WordEndBack {
        big: bool,
    },
    /// `0`.
    LineStart,
    /// `^`.
    FirstNonBlank,
    /// `$`.
    LineEnd,
    /// `|`: the count-th column.
    Column,
    /// `gg`: line `count` or the first.
    FileStart,
    /// `G`: line `count` or the last.
    FileEnd,
    /// `f F t T`.
    Find {
        ch: char,
        forward: bool,
        till: bool,
    },
    /// `;` and `,`.
    RepeatFind {
        reverse: bool,
    },
    /// `%`.
    MatchPair,
    /// `[(` `[{` (backward) and `])` `]}` (forward): the count-th unmatched bracket.
    Unmatched {
        open: char,
        close: char,
        forward: bool,
    },
    /// `]]` `][` `[[` `[]`: the next or previous `{` or `}` in column 0.
    Section {
        brace: char,
        forward: bool,
    },
    /// `)` and `(`.
    Sentence {
        forward: bool,
    },
    /// `}`.
    ParagraphForward,
    /// `{`.
    ParagraphBack,
    /// `H`.
    ScreenTop,
    /// `M`.
    ScreenMiddle,
    /// `L`.
    ScreenBottom,
    /// `+` and Enter.
    NextLine,
    /// `-`.
    PrevLine,
    /// `_`.
    ThisLine,
    /// `n` / `N` (and `*` `#`, which set the pattern first).
    SearchNext {
        reverse: bool,
    },
    /// `'x` (linewise) and `` `x `` (exact).
    Mark {
        name: char,
        exact: bool,
        /// False for `g'` and ``g` ``: the jump list is left alone.
        jump: bool,
    },
}

/// The last `f F t T`, kept for `;` and `,`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FindState {
    pub ch: char,
    pub forward: bool,
    pub till: bool,
}

/// The window the host shows, for `H M L` and the page keys: the first logical line on screen and
/// how many screen rows fit. Wrapped lines take several rows, so the host also answers
/// [`super::VimHost::line_rows`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewInfo {
    /// Logical line at the top of the window.
    pub top: usize,
    /// Screen rows the window holds.
    pub rows: usize,
}

impl Default for ViewInfo {
    fn default() -> Self {
        Self { top: 0, rows: 41 }
    }
}

/// The lines `H M L` aim at, measured in screen rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Screen {
    pub top: usize,
    /// Last line shown whole (`L`).
    pub bottom: usize,
    /// Line at the middle of the text on screen (`M`).
    pub middle: usize,
}

impl Screen {
    /// Lay `view` over `buf`: a line is whole when all its wrapped rows fit; `M` follows
    /// `nv_scroll` in Vim, which adds up the rows of the lines from the top until half of the used
    /// rows are covered.
    pub(super) fn measure(buf: &Buffer, view: ViewInfo, rows_of: impl Fn(&str) -> usize) -> Self {
        let last = buf.line_count().saturating_sub(1);
        let top = view.top.min(last);
        let rows = view.rows.max(1);
        // Heights of the lines from the top; a line takes a row at least, so `rows + 1` of them
        // are enough to tell what fits.
        let mut heights = Vec::new();
        let mut start = buf.offset_of_line(top);
        let mut at_end = false;
        while heights.len() <= rows {
            heights.push(rows_of(buf.line_text(start)).max(1));
            if top + heights.len() > last {
                at_end = true;
                break;
            }
            start = buf.line_end(start) + 1;
        }
        let mut used = 0;
        let mut shown = 0;
        for height in &heights {
            if used + height > rows {
                break;
            }
            used += height;
            shown += 1;
        }
        let shown = shown.max(1);
        let bottom = top + shown - 1;
        // `M` is measured on the rows holding text: all of them unless the text ends first.
        let text_rows = if at_end && shown == heights.len() {
            used
        } else {
            rows
        };
        let half = text_rows.div_ceil(2);
        let mut sum = 0;
        let mut n = 0;
        while top + n < last {
            sum += heights.get(n).copied().unwrap_or(1);
            if sum >= half {
                break;
            }
            n += 1;
        }
        if n > 0 && sum > rows {
            n -= 1;
        }
        Self {
            top,
            bottom,
            middle: top + n,
        }
    }
}

/// The offset after a search pattern (`/pat/e+1`, `/pat/+2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SearchOffset {
    /// `+N` / `-N`: N lines down or up, linewise.
    Line(isize),
    /// `e`, `e+N`: the end of the match.
    End(isize),
    /// `s`, `b`, `s+N`: the start of the match.
    Start(isize),
}

impl SearchOffset {
    /// Parse the text after the closing `/`. `None` for text that is not an offset.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let number = |rest: &str| -> Option<isize> {
            match rest {
                "" => Some(0),
                "+" => Some(1),
                "-" => Some(-1),
                other => other.parse().ok(),
            }
        };
        match text.chars().next()? {
            'e' => number(&text[1..]).map(Self::End),
            's' | 'b' => number(&text[1..]).map(Self::Start),
            '+' | '-' | '0'..='9' => number(text).map(Self::Line),
            _ => None,
        }
    }
}

/// What a motion needs besides the buffer.
pub(super) struct MotionCtx<'a> {
    /// Explicit count, if one was typed.
    pub count: Option<usize>,
    /// Column `j`/`k` aim for; `None` when the cursor column is wanted.
    pub goal: Option<usize>,
    /// Where `H M L` land; measured only for those motions.
    pub screen: Option<Screen>,
    pub last_find: Option<FindState>,
    /// The active search and whether it runs forward.
    pub search: Option<(&'a Pattern, bool)>,
    pub search_offset: Option<SearchOffset>,
    pub wrap_scan: bool,
}

/// Where a motion lands and how an operator reads the span from the cursor to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Landing {
    pub offset: usize,
    pub linewise: bool,
    /// The character at `offset` belongs to the span (`e`, `$`, `f`, `%`).
    pub inclusive: bool,
    /// The motion is a jump (sets the `'` mark).
    pub jump: bool,
    /// The motion keeps the goal column (`j`, `k`).
    pub vertical: bool,
    /// `$`: stay at the line end on later `j`/`k`.
    pub to_end: bool,
    /// A search wrapped around the end of the file.
    pub wrapped: bool,
}

impl Landing {
    pub(super) fn at(offset: usize) -> Self {
        Self {
            offset,
            linewise: false,
            inclusive: false,
            jump: false,
            vertical: false,
            to_end: false,
            wrapped: false,
        }
    }

    pub(super) fn inclusive(offset: usize) -> Self {
        Self {
            inclusive: true,
            ..Self::at(offset)
        }
    }

    fn lines(offset: usize) -> Self {
        Self {
            linewise: true,
            ..Self::at(offset)
        }
    }
}

impl Motion {
    /// Motions that make `d` + this a linewise delete etc.; used by tests and operator rules.
    pub const fn is_linewise(self) -> bool {
        matches!(
            self,
            Self::Up
                | Self::Down
                | Self::FileStart
                | Self::FileEnd
                | Self::ScreenTop
                | Self::ScreenMiddle
                | Self::ScreenBottom
                | Self::NextLine
                | Self::PrevLine
                | Self::ThisLine
                | Self::Mark { exact: false, .. }
        )
    }
}

/// Resolve `motion` from the cursor. `None` means the motion failed (nothing to move to), which
/// also cancels a pending operator.
pub(super) fn resolve(buf: &Buffer, motion: Motion, ctx: &MotionCtx<'_>) -> Option<Landing> {
    let from = buf.cursor;
    let count = ctx.count.unwrap_or(1).max(1);
    match motion {
        Motion::Left => {
            let start = buf.line_start(from);
            let mut at = from;
            for _ in 0..count {
                if at <= start {
                    break;
                }
                at = buf.prev_offset(at);
            }
            (at != from).then(|| Landing::at(at))
        }
        Motion::Right => {
            let last = buf.last_char_of_line(from);
            let end = buf.line_end(from);
            let mut at = from;
            for _ in 0..count {
                if at >= end {
                    break;
                }
                at = buf.next_offset(at);
            }
            // As a motion Normal mode stops on the last character; an operator may reach the end.
            (at != from && (from < last || end > buf.line_start(from)))
                .then(|| Landing::at(at.min(end)))
        }
        Motion::Up | Motion::Down => vertical(buf, motion == Motion::Down, count, ctx),
        Motion::Word { big } => {
            let mut at = from;
            for _ in 0..count {
                let next = word_forward(buf, at, big);
                if next == at {
                    break;
                }
                at = next;
            }
            Some(Landing::at(at))
        }
        Motion::WordBack { big } => {
            let mut at = from;
            for _ in 0..count {
                at = word_back(buf, at, big);
            }
            (at != from).then(|| Landing::at(at))
        }
        Motion::WordEnd { big } => {
            let mut at = from;
            for _ in 0..count {
                at = word_end(buf, at, big);
            }
            Some(Landing::inclusive(at))
        }
        Motion::WordEndBack { big } => {
            let mut at = from;
            for _ in 0..count {
                at = word_end_back(buf, at, big);
            }
            (at != from).then(|| Landing::inclusive(at))
        }
        Motion::LineStart => Some(Landing::at(buf.line_start(from))),
        Motion::FirstNonBlank => Some(Landing::at(buf.first_nonblank(buf.line_start(from)))),
        Motion::LineEnd => {
            let mut line_start = buf.line_start(from);
            for _ in 1..count {
                let end = buf.line_end(line_start);
                if end >= buf.len() || end + 1 > buf.last_line_start() {
                    if end + 1 > buf.last_line_start() && end < buf.len() {
                        line_start = end + 1;
                    }
                    break;
                }
                line_start = end + 1;
            }
            Some(Landing {
                to_end: true,
                ..Landing::inclusive(buf.last_char_of_line(line_start))
            })
        }
        Motion::Column => {
            let start = buf.line_start(from);
            Some(Landing::at(buf.at_column(start, count - 1)))
        }
        Motion::FileStart => {
            let line = ctx.count.map_or(0, |n| n.saturating_sub(1));
            Some(goto_line(buf, line))
        }
        Motion::FileEnd => {
            let line = ctx.count.map_or(usize::MAX, |n| n.saturating_sub(1));
            Some(goto_line(buf, line))
        }
        Motion::Find { ch, forward, till } => {
            find_char(buf, ch, forward, till, count, false).map(Landing::inclusive)
        }
        Motion::RepeatFind { reverse } => {
            let last = ctx.last_find?;
            let forward = last.forward != reverse;
            find_char(buf, last.ch, forward, last.till, count, true).map(Landing::inclusive)
        }
        Motion::MatchPair => {
            if let Some(percent) = ctx.count {
                // `N%`: the line N percent of the way down the file.
                if percent > 100 {
                    return None;
                }
                let lines = buf.line_count();
                let line = (percent * lines).div_ceil(100).max(1) - 1;
                return Some(goto_line(buf, line));
            }
            match_pair(buf, from).map(|at| Landing {
                jump: true,
                ..Landing::inclusive(at)
            })
        }
        Motion::Unmatched {
            open,
            close,
            forward,
        } => unmatched(buf, from, open, close, forward, count).map(|at| Landing {
            jump: true,
            ..Landing::at(at)
        }),
        Motion::Section { brace, forward } => {
            section(buf, from, brace, forward, count).map(|at| Landing {
                jump: true,
                ..Landing::at(at)
            })
        }
        Motion::Sentence { forward } => {
            super::sentence::find(buf, from, forward, count).map(|at| Landing {
                jump: true,
                ..Landing::at(at)
            })
        }
        Motion::ParagraphForward => paragraph(buf, from, true, count).map(|at| Landing {
            jump: true,
            ..Landing::at(at)
        }),
        Motion::ParagraphBack => paragraph(buf, from, false, count).map(|at| Landing {
            jump: true,
            ..Landing::at(at)
        }),
        Motion::ScreenTop | Motion::ScreenMiddle | Motion::ScreenBottom => {
            let screen = ctx.screen?;
            let line = match motion {
                Motion::ScreenTop => (screen.top + count - 1).min(screen.bottom),
                Motion::ScreenBottom => screen.bottom.saturating_sub(count - 1).max(screen.top),
                _ => screen.middle,
            };
            let start = buf.offset_of_line(line);
            Some(Landing {
                jump: true,
                ..Landing::lines(buf.first_nonblank(start))
            })
        }
        Motion::NextLine | Motion::PrevLine | Motion::ThisLine => {
            let line = buf.line_of(from);
            let last = buf.line_count().saturating_sub(1);
            let target = match motion {
                Motion::NextLine => line + count,
                Motion::PrevLine => line.checked_sub(count)?,
                _ => (line + count - 1).min(last),
            };
            if target > last {
                return None;
            }
            Some(Landing::lines(
                buf.first_nonblank(buf.offset_of_line(target)),
            ))
        }
        Motion::SearchNext { reverse } => {
            let (finder, forward) = ctx.search?;
            let forward = forward != reverse;
            let by_end = matches!(ctx.search_offset, Some(SearchOffset::End(_)));
            let mut at = from;
            let mut wrapped = false;
            let mut last = None;
            for _ in 0..count {
                // A character offset moves the place the search starts from the other way, so
                // that `n` does not find the same match again.
                let mut before_start = false;
                let start = match ctx.search_offset {
                    Some(SearchOffset::Start(n) | SearchOffset::End(n)) if n != 0 => {
                        // Moving back past the start of the text puts the search before it.
                        before_start = n > 0 && buf.text[..at].chars().count() < n as usize;
                        shift_chars(buf, at, -n)
                    }
                    _ => at,
                };
                let step = if forward {
                    let after = if before_start {
                        0
                    } else if buf.char_at(start).is_some() {
                        buf.next_offset(start).max(start + 1)
                    } else {
                        start + 1
                    };
                    finder.next_by(&buf.text, after.min(buf.len() + 1), by_end, true)
                } else {
                    finder.previous_by(&buf.text, start, by_end, true)
                };
                let (found, did_wrap) = step?;
                if did_wrap && !ctx.wrap_scan {
                    return None;
                }
                wrapped |= did_wrap;
                at = if by_end {
                    last_char_of(buf, &found)
                } else {
                    found.start
                };
                last = Some(found);
            }
            let found = last?;
            let landing = Landing {
                jump: true,
                wrapped,
                ..Landing::at(found.start)
            };
            Some(match ctx.search_offset {
                None => landing,
                Some(SearchOffset::Start(n)) => Landing {
                    offset: shift_chars(buf, found.start, n),
                    ..landing
                },
                Some(SearchOffset::End(n)) => Landing {
                    offset: shift_chars(buf, buf.prev_offset(found.end.max(1)).max(found.start), n),
                    inclusive: true,
                    ..landing
                },
                Some(SearchOffset::Line(n)) => {
                    let line = buf.line_of(found.start) as isize + n;
                    let line = line.clamp(0, buf.line_count() as isize - 1) as usize;
                    Landing {
                        offset: buf.first_nonblank(buf.offset_of_line(line)),
                        linewise: true,
                        ..landing
                    }
                }
            })
        }
        Motion::Mark { name, exact, jump } => {
            // The `'` mark starts at the first line, as Vim's previous-context mark does.
            let at = buf
                .mark(name)
                .or_else(|| (name == '\'').then_some(0))?
                .min(buf.len());
            let at = if name == '>' && buf.marks.gt_at_line_end {
                buf.line_end(at)
            } else {
                at
            };
            if exact {
                Some(Landing {
                    jump,
                    ..Landing::at(at)
                })
            } else {
                Some(Landing {
                    jump,
                    ..Landing::lines(buf.first_nonblank(buf.line_start(at)))
                })
            }
        }
    }
}

/// Offset of the last character of `found` (its start when empty).
fn last_char_of(buf: &Buffer, found: &super::pattern::Match) -> usize {
    if found.end > found.start {
        buf.prev_offset(found.end)
    } else {
        found.start
    }
}

fn shift_chars(buf: &Buffer, from: usize, by: isize) -> usize {
    let mut at = from;
    for _ in 0..by.unsigned_abs() {
        at = if by > 0 {
            buf.next_offset(at)
        } else {
            buf.prev_offset(at)
        };
    }
    at.min(buf.len())
}

fn goto_line(buf: &Buffer, line: usize) -> Landing {
    let start = buf.offset_of_line(line.min(buf.line_count().saturating_sub(1)));
    Landing {
        jump: true,
        ..Landing::lines(buf.first_nonblank(start))
    }
}

fn vertical(buf: &Buffer, down: bool, count: usize, ctx: &MotionCtx<'_>) -> Option<Landing> {
    let line = buf.line_of(buf.cursor);
    let last = buf.line_count().saturating_sub(1);
    let target = if buf.has_folds() {
        // A closed fold counts as one line.
        let mut target = line;
        for step in 0..count {
            if down {
                let fold_last = buf.closed_fold(target).map_or(target, |fold| fold.1);
                if fold_last >= last {
                    if step == 0 {
                        return None;
                    }
                    break;
                }
                target = fold_last + 1;
            } else {
                let fold_first = buf.closed_fold(target).map_or(target, |fold| fold.0);
                if fold_first == 0 {
                    if step == 0 {
                        return None;
                    }
                    break;
                }
                target = fold_first - 1;
            }
        }
        buf.closed_fold(target).map_or(target, |fold| fold.0)
    } else if down {
        if line >= last {
            return None;
        }
        (line + count).min(last)
    } else {
        if line == 0 {
            return None;
        }
        line.saturating_sub(count)
    };
    let start = buf.offset_of_line(target);
    let column = ctx.goal.unwrap_or_else(|| buf.column(buf.cursor));
    let offset = if column == usize::MAX {
        buf.last_char_of_line(start)
    } else {
        buf.at_column(start, column)
            .min(buf.last_char_of_line(start).max(start))
    };
    Some(Landing {
        vertical: true,
        ..Landing::lines(offset)
    })
}

/// Character class for word motions: 0 blank, 1 punctuation, 2 keyword. `big` folds 1 into 2.
pub(super) fn class(ch: char, big: bool) -> u8 {
    if ch == ' ' || ch == '\t' || ch == '\n' {
        0
    } else if big || ch.is_alphanumeric() || ch == '_' {
        2
    } else {
        1
    }
}

pub(super) fn word_forward(buf: &Buffer, from: usize, big: bool) -> usize {
    let text = &buf.text;
    let mut at = from;
    if let Some(ch) = buf.char_at(at) {
        if ch == '\n' {
            at += 1;
        } else {
            let kind = class(ch, big);
            while let Some(ch) = buf.char_at(at) {
                if ch == '\n' || class(ch, big) != kind {
                    break;
                }
                at += ch.len_utf8();
            }
        }
    }
    loop {
        match buf.char_at(at) {
            None => return text.len(),
            Some('\n') if at == buf.line_start(at) => return at,
            Some(ch @ (' ' | '\t' | '\n')) => at += ch.len_utf8(),
            Some(_) => return at,
        }
    }
}

fn word_back(buf: &Buffer, from: usize, big: bool) -> usize {
    if from == 0 {
        return 0;
    }
    let mut at = buf.prev_offset(from);
    loop {
        match buf.char_at(at) {
            Some('\n') if at == buf.line_start(at) => return at,
            Some(' ' | '\t' | '\n') if at > 0 => at = buf.prev_offset(at),
            _ => break,
        }
    }
    let Some(ch) = buf.char_at(at) else {
        return at;
    };
    let kind = class(ch, big);
    if kind == 0 {
        return at;
    }
    while at > 0 {
        let before = buf.prev_offset(at);
        match buf.char_at(before) {
            Some(c) if c != '\n' && class(c, big) == kind => at = before,
            _ => break,
        }
    }
    at
}

fn word_end(buf: &Buffer, from: usize, big: bool) -> usize {
    let mut at = buf.next_offset(from);
    while let Some(ch @ (' ' | '\t' | '\n')) = buf.char_at(at) {
        at += ch.len_utf8();
    }
    let Some(ch) = buf.char_at(at) else {
        return buf.prev_offset(buf.len()).max(from);
    };
    let kind = class(ch, big);
    loop {
        let next = buf.next_offset(at);
        match buf.char_at(next) {
            Some(c) if c != '\n' && class(c, big) == kind => at = next,
            _ => return at,
        }
    }
}

fn word_end_back(buf: &Buffer, from: usize, big: bool) -> usize {
    if from == 0 {
        return 0;
    }
    let mut at = from;
    if let Some(ch) = buf.char_at(at)
        && class(ch, big) != 0
    {
        let kind = class(ch, big);
        while at > 0 {
            let before = buf.prev_offset(at);
            match buf.char_at(before) {
                Some(c) if c != '\n' && class(c, big) == kind => at = before,
                _ => break,
            }
        }
    }
    if at == 0 {
        return 0;
    }
    at = buf.prev_offset(at);
    loop {
        match buf.char_at(at) {
            Some('\n') if at == buf.line_start(at) => return at,
            Some(' ' | '\t' | '\n') if at > 0 => at = buf.prev_offset(at),
            _ => return at,
        }
    }
}

fn find_char(
    buf: &Buffer,
    ch: char,
    forward: bool,
    till: bool,
    count: usize,
    repeating: bool,
) -> Option<usize> {
    let start = buf.line_start(buf.cursor);
    let end = buf.line_end(buf.cursor);
    let mut at = buf.cursor;
    // `;` after `t` would stay put on the adjacent match; step over it like Vim's default cpo.
    let mut skip_adjacent = till && repeating && count == 1;
    for _ in 0..count {
        loop {
            at = if forward {
                if at >= end {
                    return None;
                }
                buf.next_offset(at)
            } else {
                if at <= start {
                    return None;
                }
                buf.prev_offset(at)
            };
            if buf.char_at(at) == Some(ch) && at < end.max(at + 1) {
                if skip_adjacent
                    && ((forward && at == buf.next_offset(buf.cursor))
                        || (!forward && at == buf.prev_offset(buf.cursor)))
                {
                    skip_adjacent = false;
                    continue;
                }
                break;
            }
            if at >= end && forward {
                return None;
            }
        }
    }
    if till {
        at = if forward {
            buf.prev_offset(at)
        } else {
            buf.next_offset(at)
        };
    }
    Some(at)
}

const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

/// `%`: the bracket matching the first bracket at or after the cursor on this line.
pub(super) fn match_pair(buf: &Buffer, from: usize) -> Option<usize> {
    let end = buf.line_end(from);
    let (at, ch) = buf.text[from..end]
        .char_indices()
        .map(|(i, c)| (from + i, c))
        .find(|(_, c)| PAIRS.iter().any(|(o, cl)| c == o || c == cl))?;
    let (open, close) = PAIRS.iter().copied().find(|(o, c)| *o == ch || *c == ch)?;
    if ch == open {
        scan_pair(buf, at, open, close, true)
    } else {
        scan_pair(buf, at, close, open, false)
    }
}

/// Walk from `at` (on `same`) to the bracket that balances it.
pub(super) fn scan_pair(
    buf: &Buffer,
    at: usize,
    same: char,
    other: char,
    forward: bool,
) -> Option<usize> {
    let mut depth = 0usize;
    if forward {
        for (i, c) in buf.text[at..].char_indices() {
            if c == same {
                depth += 1;
            } else if c == other {
                depth -= 1;
                if depth == 0 {
                    return Some(at + i);
                }
            }
        }
    } else {
        for (i, c) in buf.text[..at + same.len_utf8()].char_indices().rev() {
            if c == same {
                depth += 1;
            } else if c == other {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
    }
    None
}

fn is_blank_line(buf: &Buffer, start: usize) -> bool {
    buf.line_end(start) == start
}

/// The `count`-th bracket around `from` that has no partner on the way (`[(`, `])`).
fn unmatched(
    buf: &Buffer,
    from: usize,
    open: char,
    close: char,
    forward: bool,
    mut count: usize,
) -> Option<usize> {
    let mut depth = 0usize;
    let mut found = None;
    let hit = |c: char, depth: &mut usize, count: &mut usize| -> bool {
        let (same, other) = if forward {
            (open, close)
        } else {
            (close, open)
        };
        if c == same {
            *depth += 1;
        } else if c == other {
            if *depth == 0 {
                *count -= 1;
                return *count == 0;
            }
            *depth -= 1;
        }
        false
    };
    if forward {
        let start = buf.next_offset(from).min(buf.len());
        for (i, c) in buf.text[start..].char_indices() {
            if hit(c, &mut depth, &mut count) {
                found = Some(start + i);
                break;
            }
        }
    } else {
        for (i, c) in buf.text[..from].char_indices().rev() {
            if hit(c, &mut depth, &mut count) {
                found = Some(i);
                break;
            }
        }
    }
    found
}

/// The `count`-th line start (after or before `from`) whose first character is `brace`.
fn section(buf: &Buffer, from: usize, brace: char, forward: bool, count: usize) -> Option<usize> {
    let last = buf.line_count().saturating_sub(1);
    let mut line = buf.line_of(from);
    for _ in 0..count {
        loop {
            if forward {
                if line >= last {
                    return Some(buf.last_char_of_line(buf.offset_of_line(last)));
                }
                line += 1;
            } else {
                if line == 0 {
                    return Some(0);
                }
                line -= 1;
            }
            if buf.char_at(buf.offset_of_line(line)) == Some(brace) {
                break;
            }
        }
    }
    Some(buf.offset_of_line(line))
}

fn paragraph(buf: &Buffer, from: usize, forward: bool, count: usize) -> Option<usize> {
    let mut line = buf.line_of(from);
    let last = buf.line_count().saturating_sub(1);
    for done in 0..count {
        let remaining = count - done - 1;
        if forward {
            while line < last && is_blank_line(buf, buf.offset_of_line(line)) {
                line += 1;
            }
            while line < last && !is_blank_line(buf, buf.offset_of_line(line)) {
                line += 1;
            }
            if line >= last && !is_blank_line(buf, buf.offset_of_line(line)) {
                // The end of the text: fine for the last count, a failure for an earlier one.
                if remaining > 0 {
                    return None;
                }
                let end = buf.len();
                return Some(if buf.text.ends_with('\n') {
                    end - 1
                } else {
                    end
                });
            }
        } else {
            while line > 0 && is_blank_line(buf, buf.offset_of_line(line)) {
                line -= 1;
            }
            while line > 0 && !is_blank_line(buf, buf.offset_of_line(line)) {
                line -= 1;
            }
            if line == 0 && !is_blank_line(buf, 0) && remaining > 0 {
                return None;
            }
        }
    }
    Some(buf.offset_of_line(line))
}
