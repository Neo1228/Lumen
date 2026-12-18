//! Text objects (`:help text-objects`): `iw aw iW aW`, `ip ap`, quotes, brackets, tag blocks.

use std::ops::Range;

use super::buffer::Buffer;
use super::motion::scan_pair;

/// A selected span and whether it covers whole lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Object {
    pub range: Range<usize>,
    pub linewise: bool,
}

fn chars(range: Range<usize>) -> Object {
    Object {
        range,
        linewise: false,
    }
}

/// Select object `kind` (the key after `i`/`a`) around the cursor. `None` when there is none.
pub(super) fn select(buf: &Buffer, kind: char, around: bool, count: usize) -> Option<Object> {
    let count = count.max(1);
    match kind {
        'w' => word(buf, around, count, false),
        'W' => word(buf, around, count, true),
        'p' => paragraph(buf, around, count),
        '"' | '\'' | '`' => quote(buf, kind, around || count >= 2, !around && count >= 2),
        '(' | ')' | 'b' => bracket(buf, '(', ')', around, count),
        '[' | ']' => bracket(buf, '[', ']', around, count),
        '{' | '}' | 'B' => bracket(buf, '{', '}', around, count),
        '<' | '>' => bracket(buf, '<', '>', around, count),
        't' => tag_block(buf, around, count, None),
        _ => None,
    }
}

fn class(ch: char, big: bool) -> u8 {
    if ch == ' ' || ch == '\t' {
        0
    } else if big || ch.is_alphanumeric() || ch == '_' {
        2
    } else {
        1
    }
}

/// The run of characters of one class around `at`, within its line.
fn run(buf: &Buffer, at: usize, big: bool) -> Range<usize> {
    let line_start = buf.line_start(at);
    let line_end = buf.line_end(at);
    let Some(ch) = buf.char_at(at).filter(|_| at < line_end) else {
        return at..at;
    };
    let kind = class(ch, big);
    let mut start = at;
    while start > line_start {
        let before = buf.prev_offset(start);
        if class(buf.char_at(before).unwrap_or(' '), big) == kind {
            start = before;
        } else {
            break;
        }
    }
    let mut end = at;
    while end < line_end {
        let next = buf.next_offset(end);
        end = next;
        if end >= line_end || class(buf.char_at(end).unwrap_or(' '), big) != kind {
            break;
        }
    }
    start..end
}

fn word(buf: &Buffer, around: bool, count: usize, big: bool) -> Option<Object> {
    let line_end = buf.line_end(buf.cursor);
    if buf.cursor >= line_end {
        return None;
    }
    let first = run(buf, buf.cursor, big);
    let starts_on_blank = class(buf.char_at(first.start)?, big) == 0;
    let mut end = first.end;
    if !around {
        // Inner: `count` runs, words and blanks alternating.
        for _ in 1..count {
            if end >= line_end {
                break;
            }
            end = run(buf, end, big).end;
        }
        return Some(chars(first.start..end));
    }
    // Around: `count` units of word + blanks after it (or blanks + word after them).
    let mut had_trailing = false;
    for unit in 0..count {
        if unit > 0 {
            if end >= line_end {
                break;
            }
            end = run(buf, end, big).end;
        }
        if end >= line_end {
            break;
        }
        let next = run(buf, end, big);
        let next_is_blank = class(buf.char_at(next.start).unwrap_or('x'), big) == 0;
        if starts_on_blank || next_is_blank {
            // The part that completes the unit: the word after blanks, the blanks after a word.
            end = next.end;
            had_trailing = next_is_blank;
        }
    }
    let mut start = first.start;
    if !starts_on_blank && !had_trailing {
        // No trailing blanks: take the ones before the word instead.
        let line_start = buf.line_start(start);
        while start > line_start && class(buf.char_at(start - 1).unwrap_or('x'), big) == 0 {
            start -= 1;
        }
    }
    Some(chars(start..end))
}

fn paragraph(buf: &Buffer, around: bool, count: usize) -> Option<Object> {
    let last = buf.line_count().saturating_sub(1);
    let blank = |line: usize| buf.line_text(buf.offset_of_line(line)).trim().is_empty();
    let mut first = buf.line_of(buf.cursor);
    let kind = blank(first);
    while first > 0 && blank(first - 1) == kind {
        first -= 1;
    }
    let mut end = first;
    let mut want_blank = kind;
    let groups = if around { count * 2 } else { count };
    let mut taken = 0;
    while taken < groups {
        let mut line = end;
        if line > last || blank(line) != want_blank {
            // `ap` at a paragraph with no blank lines after it takes the ones before it (below).
            break;
        }
        while line < last && blank(line + 1) == want_blank {
            line += 1;
        }
        end = line + 1;
        want_blank = !want_blank;
        taken += 1;
    }
    if taken == 0 || (taken < groups && !(around && count == 1 && taken == 1)) {
        return None;
    }
    if around && taken < 2 && !kind {
        while first > 0 && blank(first - 1) {
            first -= 1;
        }
    }
    let start = buf.offset_of_line(first);
    let stop = if end > last {
        buf.len()
    } else {
        buf.offset_of_line(end)
    };
    Some(Object {
        range: start..stop,
        linewise: true,
    })
}

fn quote(buf: &Buffer, quote: char, around: bool, quotes_only: bool) -> Option<Object> {
    let start = buf.line_start(buf.cursor);
    let end = buf.line_end(buf.cursor);
    let line = &buf.text[start..end];
    let mut quotes = Vec::new();
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == quote {
            quotes.push(start + i);
        }
    }
    let cursor = buf.cursor;
    let pair = quotes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| (pair[0], pair[1]))
        .find(|(open, close)| cursor <= *close && (cursor >= *open || *open > cursor))?;
    let (open, close) = pair;
    if !around {
        return Some(chars(open + quote.len_utf8()..close));
    }
    let mut stop = close + quote.len_utf8();
    let mut begin = open;
    if quotes_only {
        // `2i"` includes the quotes but no white space.
        return Some(chars(begin..stop));
    }
    let blank = |at: usize| matches!(buf.char_at(at), Some(' ' | '\t')) && at < end;
    if blank(stop) {
        while blank(stop) {
            stop += 1;
        }
    } else {
        while begin > start && matches!(buf.char_at(begin - 1), Some(' ' | '\t')) {
            begin -= 1;
        }
    }
    Some(chars(begin..stop))
}

fn bracket(buf: &Buffer, open: char, close: char, around: bool, count: usize) -> Option<Object> {
    let here = buf.char_at(buf.cursor);
    let enclosing = if here == Some(open) {
        Some(buf.cursor)
    } else if here == Some(close) {
        scan_pair(buf, buf.cursor, close, open, false)
    } else {
        enclosing_open(buf, buf.cursor, open, close)
    };
    let mut open_at = match enclosing {
        Some(found) => found,
        // Outside every block: Vim 9.1 takes the next opening bracket (`:help ib`), skipping
        // empty inner blocks.
        None => next_block(buf, open, close, around)?,
    };
    for _ in 1..count.max(1) {
        open_at = enclosing_open(buf, open_at, open, close)?;
    }
    block_span(buf, open_at, open, close, around)
}

fn block_span(
    buf: &Buffer,
    open_at: usize,
    open: char,
    close: char,
    around: bool,
) -> Option<Object> {
    let close_at = scan_pair(buf, open_at, open, close, true)?;
    if around {
        return Some(chars(open_at..close_at + close.len_utf8()));
    }
    let mut start = open_at + open.len_utf8();
    let end = close_at;
    if buf.char_at(start) == Some('\n') {
        let close_line = buf.line_start(close_at);
        if buf.text[close_line..close_at].trim().is_empty() && close_line > start {
            start += 1;
            return Some(Object {
                range: start..close_line,
                linewise: true,
            });
        }
    }
    start = start.min(end);
    Some(chars(start..end))
}

/// The first opening bracket after the cursor whose block can be selected.
fn next_block(buf: &Buffer, open: char, close: char, around: bool) -> Option<usize> {
    let from = buf.next_offset(buf.cursor);
    buf.text.get(from..)?.char_indices().find_map(|(i, c)| {
        let at = from + i;
        if c != open {
            return None;
        }
        let object = block_span(buf, at, open, close, around)?;
        (around || !object.range.is_empty()).then_some(at)
    })
}

/// The nearest unmatched `open` before `from`.
fn enclosing_open(buf: &Buffer, from: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in buf.text[..from.min(buf.len())].char_indices().rev() {
        if c == close {
            depth += 1;
        } else if c == open {
            if depth == 0 {
                return Some(i);
            }
            depth -= 1;
        }
    }
    None
}

// ---- tag blocks (`it`, `at`) ----------------------------------------------------------------
//
// A port of Vim's `current_tagblock()` (textobject.c), on byte offsets. Where Vim runs
// `searchpair()` with regular expressions, the same patterns are matched by hand:
//   start tag  `<[^ \t>/!]\+\%(\_s\_[^>]\{-}[^/]>\|$\|\_s\=>\)`
//   end tag    `</[^>]*>`
// and, once a start tag is chosen, its own name decides the pair:
//   start      `<NAME\>\%(\_s\_[^>]\{-}[^/]>\|\_s\?>\)\c`
//   end        `</NAME>\c`
// A position is a byte offset; the line break (or the text end) is the NUL position of its line,
// where Vim's `inc()` / `dec()` can stop.

const fn is_blank(ch: u8) -> bool {
    ch == b' ' || ch == b'\t'
}

/// `[^ \t>/!]`: a character that can start a tag name. Never a line break.
const fn name_byte(ch: u8) -> bool {
    !matches!(ch, b' ' | b'\t' | b'>' | b'/' | b'!' | b'\n')
}

/// `\_[^>]\{-}[^/]>` from `from`: the offset after the first `>` that follows a character other
/// than `/` or a line break, with no other `>` in between.
fn tag_tail(bytes: &[u8], from: usize) -> Option<usize> {
    let mut at = from;
    while at < bytes.len() {
        if bytes[at] != b'/' && bytes[at] != b'\n' && bytes.get(at + 1) == Some(&b'>') {
            return Some(at + 2);
        }
        if bytes[at] == b'>' {
            return None;
        }
        at += 1;
    }
    None
}

/// Whether a start tag in Vim's search pattern begins at `at` (a `<`).
fn is_start_tag(text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    let mut end = at + 1;
    while end < bytes.len() && name_byte(bytes[end]) {
        end += 1;
    }
    if end == at + 1 {
        return false;
    }
    let ws = |i: usize| bytes.get(i).is_some_and(|b| is_blank(*b) || *b == b'\n');
    // `\_s\_[^>]\{-}[^/]>`
    if ws(end) && tag_tail(bytes, end + 1).is_some() {
        return true;
    }
    // `$`
    if end >= bytes.len() || bytes[end] == b'\n' {
        return true;
    }
    // `\_s\=>`
    bytes[end] == b'>' || (ws(end) && bytes.get(end + 1) == Some(&b'>'))
}

/// Whether an end tag `</[^>]*>` begins at `at` (a `<`).
fn is_end_tag(text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    if bytes.get(at + 1) != Some(&b'/') {
        return false;
    }
    bytes[at + 2..]
        .iter()
        .find(|b| **b == b'>' || **b == b'\n')
        .is_some_and(|b| *b == b'>')
}

/// The unclosed start tag before `from`: the nearest `<tag>` with as many end tags as start tags
/// in between (`searchpair()` backwards; every end tag counts, whatever its name).
fn unclosed_start_before(text: &str, from: usize) -> Option<usize> {
    let mut nest = 1usize;
    let mut limit = from.min(text.len());
    while let Some(at) = text[..limit].rfind('<') {
        limit = at;
        if is_end_tag(text, at) {
            nest += 1;
        } else if is_start_tag(text, at) {
            nest -= 1;
            if nest == 0 {
                return Some(at);
            }
        }
    }
    None
}

fn word_byte(ch: Option<&u8>) -> bool {
    ch.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b >= 0x80)
}

/// Whether the start tag `<name ...>` (the pattern of the second search) begins at `at`.
fn is_named_start(text: &str, at: usize, name: &str) -> bool {
    let bytes = text.as_bytes();
    let end = at + 1 + name.len();
    if !text
        .get(at + 1..end)
        .is_some_and(|found| found.eq_ignore_ascii_case(name))
    {
        return false;
    }
    // `\>`: the name ends a word.
    if !(word_byte(bytes.get(end - 1)) && !word_byte(bytes.get(end))) {
        return false;
    }
    match bytes.get(end) {
        // `\_s\_[^>]\{-}[^/]>`
        Some(b) if (is_blank(*b) || *b == b'\n') && tag_tail(bytes, end + 1).is_some() => true,
        // `\_s\?>`
        Some(b'>') => true,
        Some(b) if (is_blank(*b) || *b == b'\n') && bytes.get(end + 1) == Some(&b'>') => true,
        _ => false,
    }
}

fn is_named_end(text: &str, at: usize, name: &str) -> bool {
    let end = at + 2 + name.len();
    text.get(at..end)
        .is_some_and(|found| found.starts_with("</") && found[2..].eq_ignore_ascii_case(name))
        && text.as_bytes().get(end) == Some(&b'>')
}

/// The end tag that closes a start tag called `name`, searching forward from `from`.
fn matching_end(text: &str, from: usize, name: &str) -> Option<usize> {
    let mut nest = 1usize;
    let mut at = from;
    while let Some(found) = text.get(at..).and_then(|rest| rest.find('<')) {
        let pos = at + found;
        if is_named_end(text, pos, name) {
            nest -= 1;
            if nest == 0 {
                return Some(pos);
            }
        } else if is_named_start(text, pos, name) {
            nest += 1;
        }
        at = pos + 1;
    }
    None
}

/// Vim's `inc()`: the next position and its code (0: another character of the line, 1: moved to
/// the next line, 2: landed on the line's NUL position), or `None` at the end of the text.
fn inc(text: &str, at: usize) -> Option<(usize, u8)> {
    let bytes = text.as_bytes();
    if at >= bytes.len() {
        return None;
    }
    if bytes[at] == b'\n' {
        return Some((at + 1, 1));
    }
    let next = text[at..]
        .chars()
        .next()
        .map_or(at + 1, |c| at + c.len_utf8());
    let nul = next >= bytes.len() || bytes[next] == b'\n';
    Some((next, if nul { 2 } else { 0 }))
}

/// Vim's `dec()`: the previous character, or the NUL position of the previous line.
fn dec(text: &str, at: usize) -> Option<usize> {
    let before = text[..at].chars().next_back()?;
    Some(at - before.len_utf8())
}

/// Vim's `in_html_tag()`: the cursor is inside a tag (an end tag when `end_tag`).
fn in_html_tag(text: &str, cursor: usize, end_tag: bool) -> bool {
    let bytes = text.as_bytes();
    let line = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let mut at = cursor;
    while at > line {
        if bytes.get(at) == Some(&b'<') {
            break;
        }
        at = dec(text, at).unwrap_or(line);
        if bytes.get(at) == Some(&b'>') {
            break;
        }
    }
    if bytes.get(at) != Some(&b'<') {
        return false;
    }
    let after = bytes.get(at + 1);
    if end_tag {
        return after == Some(&b'/');
    }
    if after == Some(&b'/') {
        return false;
    }
    let mut last = 0u8;
    let mut pos = at;
    loop {
        let Some((next, _)) = inc(text, pos) else {
            return false;
        };
        pos = next;
        let ch = bytes.get(pos).copied().unwrap_or(0);
        if ch == b'>' {
            return last != b'/';
        }
        last = if ch == b'\n' { 0 } else { ch };
    }
}

/// A Visual selection as the tag object sees it: the fixed end and the cursor end, both offsets of
/// characters.
#[derive(Clone, Copy, Debug)]
pub(super) struct VisualSpan {
    pub anchor: usize,
    pub cursor: usize,
}

/// `it` / `at` in Visual mode: Vim searches from the selection and, when the inner text is what
/// is already selected, takes the whole block instead (`:help v_it`).
pub(super) fn select_tag_visual(
    buf: &Buffer,
    around: bool,
    count: usize,
    span: VisualSpan,
) -> Option<Object> {
    tag_block(buf, around, count.max(1), Some(span))
}

fn tag_block(
    buf: &Buffer,
    around: bool,
    count: usize,
    visual: Option<VisualSpan>,
) -> Option<Object> {
    let text = buf.text.as_str();
    let bytes = text.as_bytes();
    let here = buf.cursor.min(text.len());
    // `old_start` / `old_end`: what the object must not stay inside of; the cursor start.
    let (mut cursor, old_start, mut old_end, on_cursor) = match visual {
        None => {
            // `decl()`: the character before the cursor.
            let mut before = here;
            if let Some(prev) = dec(text, here) {
                before = prev;
                if bytes[prev] == b'\n' && prev > buf.line_start(prev) {
                    before = dec(text, prev).unwrap_or(prev);
                }
            }
            (here, here, before, true)
        }
        Some(span) if span.anchor == span.cursor => (span.cursor, span.cursor, span.cursor, true),
        Some(span) if span.anchor < span.cursor => (span.anchor, span.anchor, span.cursor, false),
        Some(span) => (span.cursor, span.cursor, span.anchor, false),
    };
    if on_cursor {
        // Skip the indent: a cursor on blanks before the first non-blank moves onto it.
        loop {
            let line = buf.line_start(cursor);
            let indent = bytes[line..].iter().take_while(|b| is_blank(**b)).count();
            if indent < cursor - line + 1 {
                break;
            }
            let Some((next, code)) = inc(text, cursor) else {
                break;
            };
            cursor = next;
            if code != 0 {
                break;
            }
        }
        if in_html_tag(text, cursor, false) {
            // On a start tag: continue from its `>`.
            while bytes.get(cursor) != Some(&b'>') {
                let Some((next, _)) = inc(text, cursor) else {
                    break;
                };
                cursor = next;
            }
        } else if in_html_tag(text, cursor, true) {
            // On an end tag: continue from just before it.
            while bytes.get(cursor) != Some(&b'<') {
                let Some(before) = dec(text, cursor) else {
                    break;
                };
                cursor = before;
            }
            cursor = dec(text, cursor).unwrap_or(cursor);
            old_end = cursor;
        }
    }
    let mut include = around;
    let mut wanted = count;
    loop {
        for _ in 0..wanted {
            cursor = unclosed_start_before(text, cursor)?;
        }
        let start_pos = cursor;
        let name_from = start_pos + 1;
        let name_len = text[name_from..]
            .bytes()
            .take_while(|b| !matches!(b, b'>' | b' ' | b'\t' | b'\n'))
            .count();
        if name_len == 0 {
            return None;
        }
        let name = &text[name_from..name_from + name_len];
        let end_tag = match matching_end(text, name_from, name) {
            Some(end) if end >= old_end => end,
            _ => {
                // No partner, or one before the cursor: try the tag around this one.
                wanted = 1;
                cursor = start_pos;
                continue;
            }
        };
        if include {
            // Up to the `>` that closes the end tag.
            let close = text[end_tag..].find('>').map_or(end_tag, |i| end_tag + i);
            return Some(chars(start_pos..close + 1));
        }
        // Inside: after the start tag's `>` up to the end tag's `<`. A quote of either kind
        // toggles "inside quotes" (no pairing, as in Vim) and a `>` inside quotes does not end
        // the tag. With no closing `>` the start tag stays in the object.
        let mut inner_start = start_pos;
        let mut quoted = false;
        for (i, ch) in text[start_pos + 1..].char_indices() {
            match ch {
                '"' | '\'' => quoted = !quoted,
                '>' if !quoted => {
                    inner_start = start_pos + 1 + i + 1;
                    break;
                }
                _ => {}
            }
        }
        let end_pos = dec(text, end_tag).unwrap_or(end_tag);
        if visual.is_some() && inner_start == old_start && end_pos == old_end {
            // The block's inside is what is selected already: take the whole block.
            include = true;
            cursor = old_start;
            wanted = count;
            continue;
        }
        if end_tag <= inner_start {
            // Nothing between the tags.
            if visual.is_some() {
                // Vim selects the character under the cursor, the `<` of the end tag.
                let stop = text[inner_start..]
                    .chars()
                    .next()
                    .map_or(inner_start, |c| inner_start + c.len_utf8());
                return Some(chars(inner_start..stop));
            }
            return Some(chars(inner_start..inner_start));
        }
        // The end tag's `<` is where the span stops, also at the start of a line: Vim 9.1
        // includes the line break before it.
        return Some(chars(inner_start..end_tag));
    }
}

/// Extend a Visual selection by `count` words (`iw`/`aw` typed with a selection already made):
/// the new place for the cursor. `anchor` is the other end of the selection.
pub(super) fn extend_word(
    buf: &Buffer,
    anchor: usize,
    cursor: usize,
    around: bool,
    count: usize,
    big: bool,
) -> Option<usize> {
    let white = |at: usize| class(buf.char_at(at).filter(|c| *c != '\n').unwrap_or(' '), big) == 0;
    let mut cur = cursor;
    for _ in 0..count.max(1) {
        if cursor >= anchor {
            // Forward: the unit after the cursor (the next line when the cursor ends its line).
            let mut next = buf.next_offset(cur);
            if next > buf.line_end(cur) || buf.char_at(next).is_none_or(|c| c == '\n') {
                next = buf.line_end(cur) + 1;
            }
            if next >= buf.len() {
                return None;
            }
            let first = run(buf, next, big);
            let mut end = first.end;
            if around && end < buf.line_end(next) && white(next) != white(end) {
                // A word takes the blanks after it, blanks take the word after them.
                end = run(buf, end, big).end;
            }
            cur = buf.prev_offset(end.max(next + 1));
        } else {
            // Backward: the unit before the cursor.
            let p = if cur > buf.line_start(cur) {
                buf.prev_offset(cur)
            } else if cur > 0 {
                buf.line_start(cur - 1).max(buf.last_char_of_line(cur - 1))
            } else {
                return None;
            };
            let first = run(buf, p, big);
            let mut start = first.start;
            if around && start > buf.line_start(start) {
                let before = buf.prev_offset(start);
                if white(p) != white(before) {
                    start = run(buf, before, big).start;
                }
            }
            cur = start;
        }
    }
    Some(cur)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(text: &str, cursor: usize, kind: char, around: bool) -> Option<String> {
        let mut buf = Buffer::new(text, 0);
        buf.cursor = cursor;
        select(&buf, kind, around, 1).map(|object| text[object.range].to_owned())
    }

    #[test]
    fn words_blanks_and_aw_trailing_rules() {
        assert_eq!(pick("foo bar baz", 5, 'w', false).as_deref(), Some("bar"));
        assert_eq!(pick("foo bar baz", 5, 'w', true).as_deref(), Some("bar "));
        assert_eq!(
            pick("foo bar", 5, 'w', true).as_deref(),
            Some(" bar"),
            "no trailing blank: take the leading one"
        );
        assert_eq!(pick("foo  bar", 3, 'w', false).as_deref(), Some("  "));
        assert_eq!(pick("a.b c", 0, 'W', false).as_deref(), Some("a.b"));
        assert_eq!(pick("a.b c", 0, 'w', false).as_deref(), Some("a"));
    }

    #[test]
    fn quotes_pick_the_pair_around_or_after_the_cursor() {
        let text = r#"say "hello there" now"#;
        assert_eq!(pick(text, 8, '"', false).as_deref(), Some("hello there"));
        assert_eq!(
            pick(text, 8, '"', true).as_deref(),
            Some("\"hello there\" ")
        );
        assert_eq!(
            pick(text, 0, '"', false).as_deref(),
            Some("hello there"),
            "cursor before the quotes"
        );
        assert_eq!(
            pick(r#"a "x\"y" b"#, 4, '"', false).as_deref(),
            Some(r#"x\"y"#),
            "escaped quote skipped"
        );
        assert_eq!(pick("no quotes", 2, '"', false), None);
    }

    #[test]
    fn brackets_nest_and_include_on_demand() {
        let text = "f(a, (b, c), d)";
        assert_eq!(pick(text, 7, '(', false).as_deref(), Some("b, c"));
        assert_eq!(pick(text, 2, '(', false).as_deref(), Some("a, (b, c), d"));
        assert_eq!(pick(text, 7, '(', true).as_deref(), Some("(b, c)"));
        assert_eq!(
            pick(text, 6, 'b', false).as_deref(),
            Some("b, c"),
            "cursor on the opening paren"
        );
        assert_eq!(
            pick(text, 10, '(', false).as_deref(),
            Some("b, c"),
            "cursor on the closing paren"
        );
        let buf = {
            let mut buf = Buffer::new(text, 7);
            buf.cursor = 7;
            buf
        };
        let outer = select(&buf, '(', false, 2).map(|o| text[o.range].to_owned());
        assert_eq!(
            outer.as_deref(),
            Some("a, (b, c), d"),
            "2i( goes one level out"
        );
        assert_eq!(pick("no brackets", 3, '(', false), None);
    }

    #[test]
    fn inner_block_between_braces_on_their_own_lines_is_linewise() {
        let text = "fn x() {\n    a;\n    b;\n}\n";
        let mut buf = Buffer::new(text, 0);
        buf.cursor = 14;
        let object = select(&buf, '{', false, 1);
        assert_eq!(
            object
                .as_ref()
                .map(|o| (&text[o.range.clone()], o.linewise)),
            Some(("    a;\n    b;\n", true))
        );
    }

    fn tag(text: &str, cursor: usize, around: bool, count: usize) -> Option<String> {
        let mut buf = Buffer::new(text, 0);
        buf.cursor = cursor;
        select(&buf, 't', around, count).map(|object| text[object.range].to_owned())
    }

    #[test]
    fn tag_blocks_pick_inner_and_around_with_counts_and_nesting() {
        let text = "<div><p>hello</p> <b>world</b></div>";
        let hello = text.find("llo").unwrap_or(0);
        assert_eq!(tag(text, hello, false, 1).as_deref(), Some("hello"));
        assert_eq!(tag(text, hello, true, 1).as_deref(), Some("<p>hello</p>"));
        assert_eq!(
            tag(text, hello, false, 2).as_deref(),
            Some("<p>hello</p> <b>world</b>"),
            "2it is one level out"
        );
        assert_eq!(tag(text, hello, true, 2).as_deref(), Some(text));
        assert_eq!(tag(text, hello, false, 3), None, "no third level");
        // On the tags themselves.
        assert_eq!(
            tag(text, 0, false, 1).as_deref(),
            Some("<p>hello</p> <b>world</b>")
        );
        let close_p = text.find("</p>").unwrap_or(0);
        assert_eq!(tag(text, close_p, false, 1).as_deref(), Some("hello"));
        // Between sibling blocks the parent is meant.
        let between = text.find(' ').unwrap_or(0);
        assert_eq!(
            tag(text, between, false, 1).as_deref(),
            Some("<p>hello</p> <b>world</b>")
        );
    }

    #[test]
    fn tag_blocks_skip_void_and_self_closing_tags_and_ignore_case() {
        let text = "<p>a<br>b<br/>c<img src=\"x\"/>d</p>";
        assert_eq!(
            tag(text, 3, false, 1).as_deref(),
            Some("a<br>b<br/>c<img src=\"x\"/>d")
        );
        assert_eq!(tag("<A>x</a>", 3, false, 1).as_deref(), Some("x"));
        assert_eq!(tag("no tags here", 3, false, 1), None);
        assert_eq!(tag("<p>unclosed", 4, false, 1), None);
    }

    #[test]
    fn tag_blocks_take_the_line_break_before_a_closing_tag_and_quote_the_start_tag() {
        let text = "<div>\n  <p>x</p>\n</div>\n";
        assert_eq!(
            tag(text, 10, false, 1).as_deref(),
            Some("x"),
            "the inner paragraph"
        );
        assert_eq!(
            tag(text, 1, false, 1).as_deref(),
            Some("\n  <p>x</p>\n"),
            "Vim 9.1 keeps both line breaks"
        );
        assert_eq!(
            tag("<a title=\">\">q</a>", 13, false, 1).as_deref(),
            Some("q"),
            "a `>` inside quotes does not end the start tag"
        );
        assert_eq!(
            tag("<a></a>", 1, false, 1).as_deref(),
            Some(""),
            "empty block"
        );
    }

    #[test]
    fn paragraphs_take_blank_lines_only_for_around() {
        let text = "a\nb\n\nc\n\n\nd\n";
        let mut buf = Buffer::new(text, 0);
        buf.cursor = 0;
        let inner = select(&buf, 'p', false, 1).map(|o| text[o.range].to_owned());
        assert_eq!(inner.as_deref(), Some("a\nb\n"));
        let around = select(&buf, 'p', true, 1).map(|o| text[o.range].to_owned());
        assert_eq!(around.as_deref(), Some("a\nb\n\n"));
        buf.cursor = text.find('d').unwrap_or(0);
        let last = select(&buf, 'p', true, 1).map(|o| text[o.range].to_owned());
        assert_eq!(
            last.as_deref(),
            Some("\n\nd\n"),
            "last paragraph takes the blanks before it"
        );
    }
}
