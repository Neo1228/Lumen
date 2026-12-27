//! Regular expressions for find/replace and workspace search, run by the linear-time `regex`
//! crate: no pattern can backtrack catastrophically.
//!
//! The syntax is the crate's, with the leniency editors have: a `{` that does not start a
//! repeat count is a plain character, `[` inside a class is a plain character, and repeating
//! nothing (`^*`, `a**`) is an error. Look-around and back-references are not supported.
//! `^` and `$` always match per line, before `\r\n` too.

use std::fmt;
use std::ops::Range;

/// Longest pattern accepted, in bytes.
const MAX_PATTERN: usize = 1_000;
/// Most items a pattern may expand to through counted repeats.
const MAX_REPEAT_WEIGHT: usize = 5_000;
/// Most memory one compiled pattern may take.
const SIZE_LIMIT: usize = 2 << 20;
/// Later starts tried inside the last match when searching backwards.
const MAX_OVERLAP_PROBES: usize = 256;

/// Why a pattern did not compile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The pattern is malformed; the text says why.
    Syntax(String),
    /// The pattern is longer than the engine accepts.
    TooLong,
    /// The pattern expands to more than the engine accepts.
    TooBig,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(message) => f.write_str(message),
            Self::TooLong => f.write_str("pattern is too long"),
            Self::TooBig => f.write_str("pattern is too large"),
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
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }
}

/// A compiled pattern.
#[derive(Clone, Debug)]
pub struct Regex {
    inner: ::regex::Regex,
    source: String,
}

impl Regex {
    pub fn new(pattern: &str, ignore_case: bool) -> Result<Self, Error> {
        if pattern.len() > MAX_PATTERN {
            return Err(Error::TooLong);
        }
        Self::compile(translate(pattern)?, ignore_case)
    }

    /// The same pattern, matching only where no word character touches either end.
    pub(super) fn whole_word(&self, ignore_case: bool) -> Result<Self, Error> {
        let source = format!(r"\b{{start-half}}(?:{})\b{{end-half}}", self.source);
        Self::compile(source, ignore_case)
    }

    fn compile(source: String, ignore_case: bool) -> Result<Self, Error> {
        let inner = ::regex::RegexBuilder::new(&source)
            .case_insensitive(ignore_case)
            .multi_line(true)
            .crlf(true)
            .size_limit(SIZE_LIMIT)
            .build()
            .map_err(|error| reason(&error))?;
        Ok(Self { inner, source })
    }

    /// The pattern as the `regex` crate reads it, for handing to another engine of its syntax.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Number of capture groups.
    pub fn group_count(&self) -> usize {
        self.inner.captures_len() - 1
    }

    /// First match that starts at or after byte `from` (moved to a character boundary).
    pub fn find_at(&self, text: &str, from: usize) -> Option<Match> {
        let from = boundary_at(text, from)?;
        let found = self.inner.captures_at(text, from)?;
        let whole = found.get(0)?;
        let groups = (1..found.len())
            .map(|group| found.get(group).map(|m| (m.start(), m.end())))
            .collect();
        Some(Match {
            start: whole.start(),
            end: whole.end(),
            groups,
        })
    }

    /// The span of [`Self::find_at`] without its capture groups, which is cheaper.
    fn span_at(&self, text: &str, from: usize) -> Option<Range<usize>> {
        let from = boundary_at(text, from)?;
        self.inner.find_at(text, from).map(|m| m.range())
    }

    /// Last match that starts before byte `before`, for backwards search.
    pub fn rfind_before(&self, text: &str, before: usize) -> Option<Match> {
        let mut last: Option<Range<usize>> = None;
        let mut from = 0;
        while let Some(found) = self.span_at(text, from) {
            if found.start >= before {
                break;
            }
            from = after(text, &found);
            last = Some(found);
        }
        let mut best = last?;
        // A later match can start inside the last one.
        for _ in 0..MAX_OVERLAP_PROBES {
            match self.span_at(text, next_boundary(text, best.start)) {
                Some(later) if later.start < before => best = later,
                _ => break,
            }
        }
        self.find_at(text, best.start)
    }

    /// Every non-overlapping match, at most `limit` of them.
    pub fn find_all(&self, text: &str, limit: usize) -> Vec<Match> {
        let mut out = Vec::new();
        let mut from = 0;
        while out.len() < limit {
            let Some(found) = self.find_at(text, from) else {
                break;
            };
            from = after(text, &found.range());
            out.push(found);
        }
        out
    }

    /// The non-empty match spans, at most `limit` of them.
    pub fn find_ranges(&self, text: &str, limit: usize) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut from = 0;
        while out.len() < limit {
            let Some(found) = self.span_at(text, from) else {
                break;
            };
            from = after(text, &found);
            if !found.is_empty() {
                out.push(found);
            }
        }
        out
    }

    /// `replacement` with its group references filled from `found`: `$1` or `\1`, `${name}`,
    /// `$0` or `$&` for the whole match. `$$` is a dollar sign, `\n` and `\r` a line break,
    /// `\t` a tab; `\U` `\L` (until `\E`) and `\u` `\l` (next character) change case. A
    /// reference to a group the pattern lacks stays as written.
    pub fn expand(&self, text: &str, found: &Match, replacement: &str) -> String {
        let group = |index: usize| -> Option<&str> {
            if index == 0 {
                return Some(&text[found.start..found.end]);
            }
            let span = found.groups.get(index - 1)?;
            Some(span.map_or("", |(a, b)| &text[a..b]))
        };
        let chars: Vec<char> = replacement.chars().collect();
        let digit = |at: usize| chars.get(at).and_then(|c| c.to_digit(10));
        let mut out = Cased::default();
        let mut at = 0;
        while at < chars.len() {
            let ch = chars[at];
            let next = chars.get(at + 1).copied();
            at += 1;
            match (ch, next) {
                ('$', Some('$')) => {
                    out.push("$");
                    at += 1;
                }
                ('$', Some('&')) => {
                    out.push(group(0).unwrap_or_default());
                    at += 1;
                }
                ('$' | '\\', Some('0'..='9')) => {
                    let first = digit(at).unwrap_or_default() as usize;
                    // Two digits when the pattern has that many groups.
                    let two = digit(at + 1)
                        .map(|second| first * 10 + second as usize)
                        .filter(|index| group(*index).is_some());
                    let (index, used) = two.map_or((first, 1), |index| (index, 2));
                    match group(index) {
                        Some(piece) => out.push(piece),
                        None => {
                            out.push(&format!("{ch}{index}"));
                        }
                    }
                    at += used;
                }
                ('$', Some('{' | '<')) => {
                    let close = if next == Some('{') { '}' } else { '>' };
                    let name = chars[at + 1..]
                        .iter()
                        .position(|c| *c == close)
                        .map(|length| chars[at + 1..at + 1 + length].iter().collect::<String>());
                    let index = name.as_deref().and_then(|name| {
                        name.parse::<usize>().ok().or_else(|| {
                            self.inner
                                .capture_names()
                                .position(|known| known == Some(name))
                        })
                    });
                    match (name, index.and_then(group)) {
                        (Some(name), Some(piece)) => {
                            out.push(piece);
                            at += name.chars().count() + 2;
                        }
                        _ => out.push("$"),
                    }
                }
                ('\\', Some(escape)) => {
                    at += 1;
                    match escape {
                        'n' | 'r' => out.text.push('\n'),
                        't' => out.text.push('\t'),
                        'U' => out.mode = Case::Upper,
                        'L' => out.mode = Case::Lower,
                        'E' | 'e' => {
                            out.mode = Case::Keep;
                            out.once = None;
                        }
                        'u' => out.once = Some(Case::Upper),
                        'l' => out.once = Some(Case::Lower),
                        other => out.push(other.encode_utf8(&mut [0; 4])),
                    }
                }
                (other, _) => out.push(other.encode_utf8(&mut [0; 4])),
            }
        }
        out.text
    }
}

#[derive(Clone, Copy, Default)]
enum Case {
    #[default]
    Keep,
    Upper,
    Lower,
}

/// A replacement being built, with the case modifiers in force.
#[derive(Default)]
struct Cased {
    text: String,
    mode: Case,
    once: Option<Case>,
}

impl Cased {
    fn push(&mut self, piece: &str) {
        for ch in piece.chars() {
            match self.once.take().unwrap_or(self.mode) {
                Case::Keep => self.text.push(ch),
                Case::Upper => self.text.extend(ch.to_uppercase()),
                Case::Lower => self.text.extend(ch.to_lowercase()),
            }
        }
    }
}

/// `from` moved forward to a character boundary; `None` past the end.
fn boundary_at(text: &str, from: usize) -> Option<usize> {
    let mut at = from;
    while at < text.len() && !text.is_char_boundary(at) {
        at += 1;
    }
    (at <= text.len()).then_some(at)
}

/// Where the search after `found` starts: an empty match moves on by one character.
fn after(text: &str, found: &Range<usize>) -> usize {
    if found.is_empty() {
        next_boundary(text, found.end)
    } else {
        found.end
    }
}

fn next_boundary(text: &str, at: usize) -> usize {
    text[at.min(text.len())..]
        .chars()
        .next()
        .map_or(text.len() + 1, |ch| at + ch.len_utf8())
}

/// The engine's multi-line report cut to its one-line reason.
fn reason(error: &::regex::Error) -> Error {
    if matches!(error, ::regex::Error::CompiledTooBig(_)) {
        return Error::TooBig;
    }
    let report = error.to_string();
    let line = report
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("error: "))
        .unwrap_or(&report);
    let line = if line.starts_with("look-around") {
        "look-around is not supported"
    } else if line.starts_with("repetition operator missing") {
        "nothing to repeat"
    } else if line.starts_with("incomplete escape sequence") {
        "the pattern ends inside an escape"
    } else {
        line
    };
    Error::Syntax(line.to_owned())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    Nothing,
    Item,
    Assertion,
    Repeat,
    Lazy,
}

/// Size of one group so far, and of the item a repeat would copy.
#[derive(Clone, Copy, Default)]
struct Weight {
    total: usize,
    last: usize,
}

impl Weight {
    fn add(&mut self, size: usize) {
        self.total = self.total.saturating_add(size);
        self.last = size;
    }

    fn repeat(&mut self, times: usize) -> Result<(), Error> {
        let copies = self.last.saturating_mul(times.max(1));
        self.total = self.total.saturating_add(copies - self.last.min(copies));
        self.last = copies;
        if self.total > MAX_REPEAT_WEIGHT {
            return Err(Error::TooBig);
        }
        Ok(())
    }
}

/// The user's pattern in the `regex` crate's syntax (see the module notes).
fn translate(pattern: &str) -> Result<String, Error> {
    let chars: Vec<char> = pattern.chars().collect();
    let nothing = || Error::Syntax("nothing to repeat".to_owned());
    let mut out = String::with_capacity(pattern.len());
    let mut open = Vec::new();
    let mut weight = Weight::default();
    let mut last = Last::Nothing;
    let mut at = 0;
    while at < chars.len() {
        let ch = chars[at];
        let start = at;
        at += 1;
        match ch {
            '\\' => {
                let escaped = chars.get(at).copied();
                at += usize::from(escaped.is_some());
                if matches!(escaped, Some('x' | 'u' | 'U' | 'p' | 'P' | 'b'))
                    && chars.get(at) == Some(&'{')
                    && let Some(close) = chars[at..].iter().position(|c| *c == '}')
                {
                    at += close + 1;
                }
                out.extend(&chars[start..at]);
                last = if matches!(escaped, Some('b' | 'B' | '<' | '>' | 'A' | 'z')) {
                    Last::Assertion
                } else {
                    weight.add(1);
                    Last::Item
                };
            }
            '[' => {
                at = copy_class(&chars, start, &mut out);
                weight.add(1);
                last = Last::Item;
            }
            '(' => {
                out.push('(');
                if chars.get(at) == Some(&'?') {
                    let end = chars[at..]
                        .iter()
                        .position(|c| matches!(c, ':' | '>' | ')'))
                        .map_or(chars.len(), |offset| at + offset + 1);
                    out.extend(&chars[at..end]);
                    at = end;
                    // `(?i)` sets flags and opens no group.
                    if chars[end - 1] == ')' {
                        last = Last::Nothing;
                        continue;
                    }
                }
                open.push(weight);
                weight = Weight::default();
                last = Last::Nothing;
            }
            ')' => {
                out.push(')');
                if let Some(mut outer) = open.pop() {
                    outer.add(weight.total.max(1));
                    weight = outer;
                }
                last = Last::Item;
            }
            '|' => {
                out.push('|');
                last = Last::Nothing;
            }
            '^' | '$' => {
                out.push(ch);
                last = Last::Assertion;
            }
            '*' | '+' | '?' => {
                out.push(ch);
                last = match last {
                    Last::Item => Last::Repeat,
                    Last::Repeat if ch == '?' => Last::Lazy,
                    _ => return Err(nothing()),
                };
            }
            '{' => match repeat_count(&chars[start..]) {
                Some((length, times)) => {
                    if last != Last::Item {
                        return Err(nothing());
                    }
                    weight.repeat(times)?;
                    at = start + length;
                    out.extend(&chars[start..at]);
                    last = Last::Repeat;
                }
                None => {
                    out.push_str("\\{");
                    weight.add(1);
                    last = Last::Item;
                }
            },
            other => {
                out.push(other);
                weight.add(1);
                last = Last::Item;
            }
        }
    }
    Ok(out)
}

/// Copy the class opening at `chars[start]`, returning the index after it. An unclosed class is
/// copied as it is, for the engine to report.
fn copy_class(chars: &[char], start: usize, out: &mut String) -> usize {
    out.push('[');
    let mut at = start + 1;
    if chars.get(at) == Some(&'^') {
        out.push('^');
        at += 1;
    }
    if chars.get(at) == Some(&']') {
        out.push_str("\\]");
        at += 1;
    }
    while let Some(&ch) = chars.get(at) {
        at += 1;
        match ch {
            '\\' => {
                out.push('\\');
                if let Some(&escaped) = chars.get(at) {
                    out.push(escaped);
                    at += 1;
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
                    None => out.push_str("\\["),
                }
            }
            '[' | '&' | '~' => {
                out.push('\\');
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    at
}

/// `{n}`, `{n,}` or `{n,m}` at the start of `chars`: its length and how many copies it asks for.
fn repeat_count(chars: &[char]) -> Option<(usize, usize)> {
    let close = chars.iter().position(|ch| *ch == '}')?;
    let body: String = chars[1..close].iter().collect();
    let number = |digits: &str| -> Option<usize> {
        (!digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| digits.parse().unwrap_or(usize::MAX))
    };
    let times = match body.split_once(',') {
        None => number(&body)?,
        Some((low, "")) => number(low)?.saturating_add(1),
        Some((low, high)) => number(low)?.max(number(high)?),
    };
    Some((close + 1, times))
}

#[cfg(test)]
mod tests;
