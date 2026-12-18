//! A small backtracking regex engine for find/replace and Vim's `/` and `:s`.
//!
//! Supported (Perl/JS flavour, the one VS Code's find box speaks): literals, `.`, classes
//! `[a-z]` / `[^x]` with `\d \w \s` inside, `\d \D \w \W \s \S`, anchors `^ $` (always per line),
//! `\b \B`, groups `( )` / `(?: )`, alternation `|`, quantifiers `* + ? {n} {n,} {n,m}` with a
//! lazy `?` suffix, escapes `\n \t \r \\ \.`, and a case-insensitive flag. There are no
//! look-arounds or back-references (`Backref` would make matching exponential).
//!
//! Matching runs on an explicit stack with a step budget, so a pathological pattern such as
//! `(a*)*b` fails with [`Error::TooComplex`] instead of hanging the UI thread.

use std::fmt;

/// Longest pattern accepted.
const MAX_PATTERN: usize = 1_000;
/// Instructions a compiled pattern may have (counted repeats expand, so this bounds `{n,m}`).
const MAX_PROGRAM: usize = 10_000;
/// Backtracking steps one `find_at` call may spend.
const STEP_BUDGET: usize = 2_000_000;

/// Why a pattern did not compile or a search gave up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The pattern is malformed; the text says where and why.
    Syntax(String),
    /// The pattern is longer than the engine accepts.
    TooLong,
    /// The pattern expands to more instructions than the engine accepts.
    TooBig,
    /// A search spent its step budget (catastrophic backtracking).
    TooComplex,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(message) => f.write_str(message),
            Self::TooLong => f.write_str("pattern is too long"),
            Self::TooBig => f.write_str("pattern is too large"),
            Self::TooComplex => f.write_str("pattern is too complex for this text"),
        }
    }
}

impl std::error::Error for Error {}

/// One match: the whole span plus the capture groups (`groups[0]` is group 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub start: usize,
    pub end: usize,
    pub groups: Vec<Option<(usize, usize)>>,
}

impl Match {
    pub fn range(&self) -> std::ops::Range<usize> {
        self.start..self.end
    }
}

#[derive(Clone, Debug)]
enum ClassItem {
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Assertion {
    LineStart,
    LineEnd,
    WordBoundary,
    NotWordBoundary,
    WordStart,
    WordEnd,
}

#[derive(Clone, Debug)]
enum Inst {
    Char(char),
    Any,
    Class {
        items: Vec<ClassItem>,
        negated: bool,
    },
    Assert(Assertion),
    /// Try `.0` first, then `.1`.
    Split(usize, usize),
    Jump(usize),
    Save(usize),
    /// Remember the position in `slot` (loop entry) ...
    Mark(usize),
    /// ... and fail when the loop body consumed nothing since.
    Progress(usize),
    Match,
}

#[derive(Clone, Debug)]
enum Node {
    Empty,
    Char(char),
    Any,
    Class {
        items: Vec<ClassItem>,
        negated: bool,
    },
    Assert(Assertion),
    Concat(Vec<Node>),
    Alternate(Vec<Node>),
    Group(Box<Node>, Option<usize>),
    Repeat {
        node: Box<Node>,
        min: u32,
        max: Option<u32>,
        lazy: bool,
    },
}

/// A compiled pattern.
#[derive(Clone, Debug)]
pub struct Regex {
    program: Vec<Inst>,
    groups: usize,
    slots: usize,
    ignore_case: bool,
    /// Literal first character when the pattern must start with one (and is case-sensitive).
    first: Option<char>,
}

impl Regex {
    pub fn new(pattern: &str, ignore_case: bool) -> Result<Self, Error> {
        if pattern.len() > MAX_PATTERN {
            return Err(Error::TooLong);
        }
        let mut parser = Parser {
            chars: pattern.chars().collect(),
            at: 0,
            groups: 0,
        };
        let node = parser.parse_alternation()?;
        if parser.at < parser.chars.len() {
            return Err(Error::Syntax("unmatched `)`".into()));
        }
        let mut compiler = Compiler {
            program: Vec::new(),
            slots: 0,
        };
        compiler.emit(Inst::Save(0))?;
        compiler.compile(&node)?;
        compiler.emit(Inst::Save(1))?;
        compiler.emit(Inst::Match)?;
        let first = match (&compiler.program[1], ignore_case) {
            (Inst::Char(ch), false) => Some(*ch),
            _ => None,
        };
        Ok(Self {
            groups: parser.groups,
            slots: compiler.slots,
            program: compiler.program,
            ignore_case,
            first,
        })
    }

    /// Number of capture groups.
    pub fn group_count(&self) -> usize {
        self.groups
    }

    /// First match that starts at or after byte `from` (clamped to a character boundary).
    pub fn find_at(&self, text: &str, from: usize) -> Result<Option<Match>, Error> {
        let mut start = from.min(text.len());
        while !text.is_char_boundary(start) {
            start += 1;
        }
        let mut budget = STEP_BUDGET;
        loop {
            if let Some(first) = self.first {
                match text[start..].find(first) {
                    Some(offset) => start += offset,
                    None => return Ok(None),
                }
            }
            if let Some(found) = self.match_here(text, start, &mut budget)? {
                return Ok(Some(found));
            }
            match text[start..].chars().next() {
                Some(ch) => start += ch.len_utf8(),
                None => return Ok(None),
            }
        }
    }

    /// Last match that starts before byte `before`, for backwards search.
    pub fn rfind_before(&self, text: &str, before: usize) -> Result<Option<Match>, Error> {
        let mut last = None;
        let mut from = 0;
        while let Some(found) = self.find_at(text, from)? {
            if found.start >= before {
                break;
            }
            from = next_boundary(text, found.start);
            last = Some(found);
        }
        Ok(last)
    }

    /// Every non-overlapping match, at most `limit` of them.
    pub fn find_all(&self, text: &str, limit: usize) -> Result<Vec<Match>, Error> {
        let mut out = Vec::new();
        let mut from = 0;
        while out.len() < limit {
            let Some(found) = self.find_at(text, from)? else {
                break;
            };
            from = if found.end > found.start {
                found.end
            } else {
                next_boundary(text, found.end)
            };
            out.push(found);
            if from > text.len() {
                break;
            }
        }
        Ok(out)
    }

    /// `replacement` with `$1`..`$9`, `\1`..`\9` and `&` / `$0` filled from `found`. Escapes:
    /// `\n` and `\r` a line break, `\t` a tab, `\\`, `\&`; Vim's case modifiers `\U` `\L` (until
    /// `\E` / `\e`) and `\u` `\l` (next character) work too.
    pub fn expand(&self, text: &str, found: &Match, replacement: &str) -> String {
        #[derive(Clone, Copy, PartialEq)]
        enum Case {
            Keep,
            Upper,
            Lower,
        }
        let mut out = String::new();
        let mut mode = Case::Keep;
        let mut once: Option<Case> = None;
        let push = |out: &mut String, piece: &str, mode: Case, once: &mut Option<Case>| {
            for ch in piece.chars() {
                let how = once.take().unwrap_or(mode);
                match how {
                    Case::Keep => out.push(ch),
                    Case::Upper => out.extend(ch.to_uppercase()),
                    Case::Lower => out.extend(ch.to_lowercase()),
                }
            }
        };
        let mut chars = replacement.chars().peekable();
        let group = |index: usize| -> &str {
            if index == 0 {
                return &text[found.start..found.end];
            }
            found
                .groups
                .get(index - 1)
                .copied()
                .flatten()
                .map_or("", |(a, b)| &text[a..b])
        };
        while let Some(ch) = chars.next() {
            match ch {
                '&' => push(&mut out, group(0), mode, &mut once),
                '$' | '\\' => match chars.peek().copied() {
                    Some(digit) if digit.is_ascii_digit() => {
                        chars.next();
                        push(
                            &mut out,
                            group(digit as usize - '0' as usize),
                            mode,
                            &mut once,
                        );
                    }
                    Some(next) if ch == '\\' => {
                        chars.next();
                        match next {
                            'n' | 'r' => out.push('\n'),
                            't' => out.push('\t'),
                            'U' => mode = Case::Upper,
                            'L' => mode = Case::Lower,
                            'E' | 'e' => {
                                mode = Case::Keep;
                                once = None;
                            }
                            'u' => once = Some(Case::Upper),
                            'l' => once = Some(Case::Lower),
                            other => {
                                push(&mut out, other.encode_utf8(&mut [0; 4]), mode, &mut once)
                            }
                        }
                    }
                    Some('$') => {
                        chars.next();
                        out.push('$');
                    }
                    _ => out.push(ch),
                },
                other => push(&mut out, other.encode_utf8(&mut [0; 4]), mode, &mut once),
            }
        }
        out
    }

    fn match_here(
        &self,
        text: &str,
        start: usize,
        budget: &mut usize,
    ) -> Result<Option<Match>, Error> {
        enum Frame {
            Branch { pc: usize, pos: usize },
            Restore { slot: usize, old: Option<usize> },
        }
        let mut slots: Vec<Option<usize>> = vec![None; self.groups * 2 + 2 + self.slots];
        let mut stack: Vec<Frame> = Vec::new();
        let (mut pc, mut pos) = (0usize, start);
        loop {
            if *budget == 0 {
                return Err(Error::TooComplex);
            }
            *budget -= 1;
            let advanced = match &self.program[pc] {
                Inst::Match => {
                    let groups = (1..=self.groups)
                        .map(|group| match (slots[group * 2], slots[group * 2 + 1]) {
                            (Some(a), Some(b)) if a <= b => Some((a, b)),
                            _ => None,
                        })
                        .collect();
                    return Ok(Some(Match {
                        start: slots[0].unwrap_or(start),
                        end: slots[1].unwrap_or(pos),
                        groups,
                    }));
                }
                Inst::Char(want) => match text[pos..].chars().next() {
                    Some(have) if self.same(have, *want) => Some(pos + have.len_utf8()),
                    _ => None,
                },
                Inst::Any => match text[pos..].chars().next() {
                    Some(have) if have != '\n' => Some(pos + have.len_utf8()),
                    _ => None,
                },
                Inst::Class { items, negated } => match text[pos..].chars().next() {
                    Some(have) if class_matches(items, have, self.ignore_case) != *negated => {
                        Some(pos + have.len_utf8())
                    }
                    _ => None,
                },
                Inst::Assert(kind) => assertion_holds(*kind, text, pos).then_some(pos),
                Inst::Split(first, second) => {
                    stack.push(Frame::Branch { pc: *second, pos });
                    pc = *first;
                    continue;
                }
                Inst::Jump(target) => {
                    pc = *target;
                    continue;
                }
                Inst::Save(slot) => {
                    stack.push(Frame::Restore {
                        slot: *slot,
                        old: slots[*slot],
                    });
                    slots[*slot] = Some(pos);
                    pc += 1;
                    continue;
                }
                Inst::Mark(slot) => {
                    let slot = self.groups * 2 + 2 + slot;
                    stack.push(Frame::Restore {
                        slot,
                        old: slots[slot],
                    });
                    slots[slot] = Some(pos);
                    pc += 1;
                    continue;
                }
                Inst::Progress(slot) => {
                    if slots[self.groups * 2 + 2 + slot] == Some(pos) {
                        None
                    } else {
                        pc += 1;
                        continue;
                    }
                }
            };
            match advanced {
                Some(next) => {
                    pos = next;
                    pc += 1;
                }
                None => loop {
                    match stack.pop() {
                        None => return Ok(None),
                        Some(Frame::Restore { slot, old }) => slots[slot] = old,
                        Some(Frame::Branch { pc: back, pos: at }) => {
                            pc = back;
                            pos = at;
                            break;
                        }
                    }
                },
            }
        }
    }

    fn same(&self, have: char, want: char) -> bool {
        have == want || (self.ignore_case && fold(have) == fold(want))
    }
}

fn fold(ch: char) -> char {
    ch.to_lowercase().next().unwrap_or(ch)
}

fn next_boundary(text: &str, at: usize) -> usize {
    text[at.min(text.len())..]
        .chars()
        .next()
        .map_or(text.len() + 1, |ch| at + ch.len_utf8())
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn class_matches(items: &[ClassItem], ch: char, ignore_case: bool) -> bool {
    let test = |ch: char| {
        items.iter().any(|item| match item {
            ClassItem::Range(a, b) => (*a..=*b).contains(&ch),
            ClassItem::Digit(want) => ch.is_ascii_digit() == *want,
            ClassItem::Word(want) => is_word(ch) == *want,
            ClassItem::Space(want) => ch.is_whitespace() == *want,
        })
    };
    test(ch) || (ignore_case && (test(fold(ch)) || ch.to_uppercase().next().is_some_and(&test)))
}

fn assertion_holds(kind: Assertion, text: &str, pos: usize) -> bool {
    let before = text[..pos].chars().next_back();
    let after = text[pos..].chars().next();
    match kind {
        Assertion::LineStart => before.is_none_or(|ch| ch == '\n'),
        Assertion::LineEnd => after.is_none_or(|ch| ch == '\n'),
        Assertion::WordBoundary => before.is_some_and(is_word) != after.is_some_and(is_word),
        Assertion::NotWordBoundary => before.is_some_and(is_word) == after.is_some_and(is_word),
        Assertion::WordStart => !before.is_some_and(is_word) && after.is_some_and(is_word),
        Assertion::WordEnd => before.is_some_and(is_word) && !after.is_some_and(is_word),
    }
}

struct Parser {
    chars: Vec<char>,
    at: usize,
    groups: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn eat(&mut self, ch: char) -> bool {
        if self.peek() == Some(ch) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn parse_alternation(&mut self) -> Result<Node, Error> {
        let mut branches = vec![self.parse_concat()?];
        while self.eat('|') {
            branches.push(self.parse_concat()?);
        }
        Ok(if branches.len() == 1 {
            branches.remove(0)
        } else {
            Node::Alternate(branches)
        })
    }

    fn parse_concat(&mut self) -> Result<Node, Error> {
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == '|' || ch == ')' {
                break;
            }
            let atom = self.parse_atom()?;
            items.push(self.parse_quantifier(atom)?);
        }
        Ok(match items.len() {
            0 => Node::Empty,
            1 => items.remove(0),
            _ => Node::Concat(items),
        })
    }

    fn parse_quantifier(&mut self, atom: Node) -> Result<Node, Error> {
        let (min, max) = match self.peek() {
            Some('*') => {
                self.at += 1;
                (0, None)
            }
            Some('+') => {
                self.at += 1;
                (1, None)
            }
            Some('?') => {
                self.at += 1;
                (0, Some(1))
            }
            Some('{') => match self.parse_braces() {
                Some(bounds) => bounds,
                None => return Ok(atom),
            },
            _ => return Ok(atom),
        };
        if matches!(atom, Node::Assert(_)) {
            return Err(Error::Syntax("nothing to repeat".into()));
        }
        let lazy = self.eat('?');
        if max.is_some_and(|max| max < min) {
            return Err(Error::Syntax("repeat range is reversed".into()));
        }
        Ok(Node::Repeat {
            node: Box::new(atom),
            min,
            max,
            lazy,
        })
    }

    /// `{n}`, `{n,}` or `{n,m}` at the cursor; `None` (cursor untouched) when it is not one.
    fn parse_braces(&mut self) -> Option<(u32, Option<u32>)> {
        let close = self.chars[self.at..].iter().position(|ch| *ch == '}')? + self.at;
        let body: String = self.chars[self.at + 1..close].iter().collect();
        let bounds = match body.split_once(',') {
            None => {
                let n = body.parse().ok()?;
                (n, Some(n))
            }
            Some((low, "")) => (low.parse().ok()?, None),
            Some((low, high)) => (low.parse().ok()?, Some(high.parse().ok()?)),
        };
        self.at = close + 1;
        Some(bounds)
    }

    fn parse_atom(&mut self) -> Result<Node, Error> {
        let Some(ch) = self.peek() else {
            return Ok(Node::Empty);
        };
        self.at += 1;
        Ok(match ch {
            '.' => Node::Any,
            '^' => Node::Assert(Assertion::LineStart),
            '$' => Node::Assert(Assertion::LineEnd),
            '(' => {
                let capture = if self.chars[self.at..].starts_with(&['?', ':']) {
                    self.at += 2;
                    None
                } else {
                    self.groups += 1;
                    Some(self.groups)
                };
                let inner = self.parse_alternation()?;
                if !self.eat(')') {
                    return Err(Error::Syntax("unclosed `(`".into()));
                }
                Node::Group(Box::new(inner), capture)
            }
            '[' => self.parse_class()?,
            '\\' => self.parse_escape()?,
            '*' | '+' | '?' => return Err(Error::Syntax("nothing to repeat".into())),
            other => Node::Char(other),
        })
    }

    fn parse_escape(&mut self) -> Result<Node, Error> {
        let Some(ch) = self.peek() else {
            return Err(Error::Syntax("trailing `\\`".into()));
        };
        self.at += 1;
        let class = |item| Node::Class {
            items: vec![item],
            negated: false,
        };
        Ok(match ch {
            'd' => class(ClassItem::Digit(true)),
            'D' => class(ClassItem::Digit(false)),
            'w' => class(ClassItem::Word(true)),
            'W' => class(ClassItem::Word(false)),
            's' => class(ClassItem::Space(true)),
            'S' => class(ClassItem::Space(false)),
            'b' => Node::Assert(Assertion::WordBoundary),
            'B' => Node::Assert(Assertion::NotWordBoundary),
            '<' => Node::Assert(Assertion::WordStart),
            '>' => Node::Assert(Assertion::WordEnd),
            'n' => Node::Char('\n'),
            't' => Node::Char('\t'),
            'r' => Node::Char('\r'),
            other => Node::Char(other),
        })
    }

    fn parse_class(&mut self) -> Result<Node, Error> {
        let negated = self.eat('^');
        let mut items = Vec::new();
        let mut first = true;
        loop {
            let Some(ch) = self.peek() else {
                return Err(Error::Syntax("unclosed `[`".into()));
            };
            self.at += 1;
            if ch == ']' && !first {
                break;
            }
            first = false;
            let low = if ch == '\\' {
                let Some(escaped) = self.peek() else {
                    return Err(Error::Syntax("trailing `\\`".into()));
                };
                self.at += 1;
                match escaped {
                    'd' => {
                        items.push(ClassItem::Digit(true));
                        continue;
                    }
                    'w' => {
                        items.push(ClassItem::Word(true));
                        continue;
                    }
                    's' => {
                        items.push(ClassItem::Space(true));
                        continue;
                    }
                    'n' => '\n',
                    't' => '\t',
                    other => other,
                }
            } else {
                ch
            };
            if self.peek() == Some('-') && self.chars.get(self.at + 1).is_some_and(|c| *c != ']') {
                self.at += 1;
                let mut high = self.chars[self.at];
                self.at += 1;
                if high == '\\' {
                    high = self.peek().unwrap_or('\\');
                    self.at += 1;
                }
                if high < low {
                    return Err(Error::Syntax("class range is reversed".into()));
                }
                items.push(ClassItem::Range(low, high));
            } else {
                items.push(ClassItem::Range(low, low));
            }
        }
        Ok(Node::Class { items, negated })
    }
}

struct Compiler {
    program: Vec<Inst>,
    slots: usize,
}

impl Compiler {
    fn emit(&mut self, inst: Inst) -> Result<usize, Error> {
        if self.program.len() >= MAX_PROGRAM {
            return Err(Error::TooBig);
        }
        self.program.push(inst);
        Ok(self.program.len() - 1)
    }

    fn compile(&mut self, node: &Node) -> Result<(), Error> {
        match node {
            Node::Empty => {}
            Node::Char(ch) => {
                self.emit(Inst::Char(*ch))?;
            }
            Node::Any => {
                self.emit(Inst::Any)?;
            }
            Node::Class { items, negated } => {
                self.emit(Inst::Class {
                    items: items.clone(),
                    negated: *negated,
                })?;
            }
            Node::Assert(kind) => {
                self.emit(Inst::Assert(*kind))?;
            }
            Node::Concat(items) => {
                for item in items {
                    self.compile(item)?;
                }
            }
            Node::Alternate(branches) => {
                let mut jumps = Vec::new();
                for (index, branch) in branches.iter().enumerate() {
                    if index + 1 < branches.len() {
                        let split = self.emit(Inst::Split(0, 0))?;
                        self.compile(branch)?;
                        jumps.push(self.emit(Inst::Jump(0))?);
                        let next = self.program.len();
                        self.program[split] = Inst::Split(split + 1, next);
                    } else {
                        self.compile(branch)?;
                    }
                }
                let end = self.program.len();
                for jump in jumps {
                    self.program[jump] = Inst::Jump(end);
                }
            }
            Node::Group(inner, capture) => {
                if let Some(index) = capture {
                    self.emit(Inst::Save(index * 2))?;
                    self.compile(inner)?;
                    self.emit(Inst::Save(index * 2 + 1))?;
                } else {
                    self.compile(inner)?;
                }
            }
            Node::Repeat {
                node,
                min,
                max,
                lazy,
            } => self.compile_repeat(node, *min, *max, *lazy)?,
        }
        Ok(())
    }

    fn compile_repeat(
        &mut self,
        node: &Node,
        min: u32,
        max: Option<u32>,
        lazy: bool,
    ) -> Result<(), Error> {
        for _ in 0..min {
            self.compile(node)?;
        }
        match max {
            None => {
                // L1: split L2, L3 ; L2: mark body progress jump L1 ; L3:
                let slot = self.slots;
                self.slots += 1;
                let head = self.emit(Inst::Split(0, 0))?;
                self.emit(Inst::Mark(slot))?;
                self.compile(node)?;
                self.emit(Inst::Progress(slot))?;
                self.emit(Inst::Jump(head))?;
                let end = self.program.len();
                self.program[head] = if lazy {
                    Inst::Split(end, head + 1)
                } else {
                    Inst::Split(head + 1, end)
                };
            }
            Some(max) => {
                let mut splits = Vec::new();
                for _ in min..max {
                    splits.push(self.emit(Inst::Split(0, 0))?);
                    self.compile(node)?;
                }
                let end = self.program.len();
                for at in splits {
                    self.program[at] = if lazy {
                        Inst::Split(end, at + 1)
                    } else {
                        Inst::Split(at + 1, end)
                    };
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
