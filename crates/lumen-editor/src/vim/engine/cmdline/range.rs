//! Ranges, addresses, searches and command-line splitting.

use super::super::super::Vim;
use super::super::super::buffer::Buffer;
use super::super::super::ex::{self, Address, Base, RangeSpec};
use super::super::ops::Span;

impl Vim {
    /// The 0-based first and last line of `range`. `usize::MAX` means "before the first line"
    /// (`:0put`, `:m0`).
    pub(super) fn resolve_range(
        &mut self,
        range: &RangeSpec,
        name: &str,
        buf: &Buffer,
    ) -> Result<(usize, usize), String> {
        let current = buf.line_of(buf.cursor);
        let last_line = buf.line_count().saturating_sub(1);
        let whole = matches!(
            name,
            "sort" | "global" | "vglobal" | "write" | "retab" | "update"
        );
        let (a, b) = match range {
            RangeSpec::None if whole => (0, last_line),
            RangeSpec::None => (current, current),
            RangeSpec::All => (0, last_line),
            RangeSpec::One(addr) => {
                let line = self.address(addr, current, buf)?;
                (line, line)
            }
            RangeSpec::Pair(a, b, semicolon) => {
                let first = self.address(a, current, buf)?;
                // `;` makes the first line the cursor line for the second address.
                let from = if *semicolon && first != usize::MAX {
                    first
                } else {
                    current
                };
                (first, self.address(b, from, buf)?)
            }
        };
        if a == usize::MAX || b == usize::MAX {
            // Line 0 is only for the commands that put text before the first line.
            if matches!(name, "put" | "read") {
                return Ok((0, 0).map_zero(a, b));
            }
            let fix = |line: usize| if line == usize::MAX { 0 } else { line };
            let (a, b) = (fix(a), fix(b));
            return Ok(if a <= b { (a, b) } else { (b, a) });
        }
        if a > last_line || b > last_line {
            return Err("E16: Invalid range".into());
        }
        let (mut a, mut b) = if a <= b { (a, b) } else { (b, a) };
        // These commands take a closed fold whole.
        if matches!(
            name,
            "delete" | "yank" | ">" | "<" | "move" | "copy" | "t" | "join"
        ) {
            a = buf.closed_fold(a).map_or(a, |fold| fold.0);
            b = buf.closed_fold(b).map_or(b, |fold| fold.1);
        }
        Ok((a, b))
    }

    /// The line `addr` names, counting `.` as line `current`.
    pub(super) fn address(
        &mut self,
        addr: &Address,
        current: usize,
        buf: &Buffer,
    ) -> Result<usize, String> {
        let mut line = match &addr.base {
            Base::Current => current as isize,
            Base::Last => buf.line_count() as isize - 1,
            Base::Line(0) => -1,
            Base::Line(n) => *n as isize - 1,
            Base::Mark(name) => {
                let at = buf.mark(*name).ok_or("E20: Mark not set")?;
                buf.line_of(at) as isize
            }
            Base::Search { pattern, forward } => {
                self.search_line(pattern, *forward, current, buf)? as isize
            }
            Base::LastSearch { forward } => {
                let pattern = self
                    .search
                    .as_ref()
                    .map(|s| s.pattern.clone())
                    .ok_or("E35: No previous regular expression")?;
                self.search_line(&pattern, *forward, current, buf)? as isize
            }
            Base::LastSubstitute => {
                let pattern = self
                    .last_sub
                    .as_ref()
                    .map(|s| s.pattern.clone())
                    .ok_or("E35: No previous regular expression")?;
                self.search_line(&pattern, true, current, buf)? as isize
            }
        };
        line += addr.offset;
        for (pattern, forward) in &addr.then {
            let from = usize::try_from(line).map_err(|_invalid| "E16: Invalid range".to_owned())?;
            line = self.search_line(pattern, *forward, from, buf)? as isize;
        }
        if line == -1 {
            return Ok(usize::MAX);
        }
        usize::try_from(line).map_err(|_overflow| "E16: Invalid range".to_owned())
    }

    /// The first line after (or before) line `from` that matches `pattern`; wraps around the
    /// buffer when 'wrapscan' is on.
    pub(super) fn search_line(
        &mut self,
        pattern: &str,
        forward: bool,
        from: usize,
        buf: &Buffer,
    ) -> Result<usize, String> {
        let pattern = if pattern.is_empty() {
            self.search
                .as_ref()
                .map(|s| s.pattern.clone())
                .ok_or("E35: No previous regular expression")?
        } else {
            pattern.to_owned()
        };
        let finder = self.finder(&pattern)?;
        let from_start = buf.offset_of_line(from.min(buf.line_count().saturating_sub(1)));
        let from_offset = if forward {
            buf.after_line(from_start)
        } else {
            from_start
        };
        let found = if forward {
            finder.next(&buf.text, from_offset, self.opts.wrapscan)
        } else {
            finder.previous(&buf.text, from_offset, self.opts.wrapscan)
        };
        let (found, _) = found.ok_or_else(|| format!("E486: Pattern not found: {pattern}"))?;
        Ok(buf.line_of(found.start))
    }
}
trait MapZero {
    fn map_zero(self, a: usize, b: usize) -> (usize, usize);
}

impl MapZero for (usize, usize) {
    fn map_zero(self, a: usize, b: usize) -> (usize, usize) {
        let _ = self;
        (
            if a == usize::MAX { usize::MAX } else { a },
            if b == usize::MAX { usize::MAX } else { b },
        )
    }
}

/// Split `/pat/offset` at the first unescaped `delim`.
pub(super) fn split_search(text: &str, delim: char) -> (String, Option<&str>) {
    let mut out = String::new();
    let mut chars = text.char_indices();
    while let Some((at, ch)) = chars.next() {
        if ch == '\\' {
            out.push(ch);
            if let Some((_, next)) = chars.next() {
                out.push(next);
            }
        } else if ch == delim {
            return (out, Some(&text[at + ch.len_utf8()..]));
        } else {
            out.push(ch);
        }
    }
    (out, None)
}

/// Split `line` (a `:s` command with argument `arg`, the end of `line`) after its flags.
pub(super) fn split_substitute_bar<'a>(line: &'a str, arg: &str) -> (&'a str, Option<&'a str>) {
    let Some(delim) = arg.chars().next() else {
        return split_bar(line);
    };
    if delim.is_alphanumeric() || matches!(delim, '&' | '\\' | '"' | '|') || delim.is_whitespace() {
        return split_bar(line);
    }
    let body = &arg[delim.len_utf8()..];
    let (_, after_pattern) = ex::split_delimited(body, delim);
    let (_, flags) = ex::split_delimited(after_pattern, delim);
    // `flags` is a suffix of `line`; the pattern and replacement are before it.
    let start = line.len() - flags.len();
    match split_bar(&line[start..]) {
        (head, Some(tail)) => (&line[..start + head.len()], Some(tail)),
        (_, None) => (line, None),
    }
}

/// Split a command line at its first unescaped `|`.
pub(super) fn split_bar(line: &str) -> (&str, Option<&str>) {
    let mut escaped = false;
    for (at, ch) in line.char_indices() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '|' {
            return (&line[..at], Some(&line[at + 1..]));
        }
    }
    (line, None)
}

pub(super) fn line_span(buf: &Buffer, first: usize, last: usize) -> Span {
    let start = buf.offset_of_line(first);
    let end = buf.after_line(buf.offset_of_line(last));
    Span::lines(start, end)
}

/// `:d x 3` style argument: an optional register and an optional count.
pub(super) fn register_and_count(arg: &str) -> (Option<char>, Option<usize>) {
    let mut register = None;
    let mut count = None;
    for part in arg.split_whitespace() {
        if let Ok(n) = part.parse::<usize>() {
            count = Some(n);
        } else if let Some(ch) = part.chars().next() {
            register = Some(ch);
        }
    }
    (register, count)
}
