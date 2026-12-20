//! Searching a terminal's history and finding links in what is on screen.
//!
//! Functions over the emulator's grid. Rows are read as `(char, first cell, cell width)` runs so
//! a match maps back to screen columns even when wide (CJK, emoji) characters take two cells,
//! and rows the program wrapped are joined so a hit or a URL may cross the wrap.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Flags, Hyperlink};

use super::emulator::Emulator;

/// A run of cells on one row of the visible screen. `end_col` is exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalSpan {
    pub row: u16,
    pub start_col: u16,
    pub end_col: u16,
}

/// The part of a search hit on one document line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchSegment {
    pub line: usize,
    pub start_col: u16,
    pub end_col: u16,
}

/// A search hit. `line` counts from the oldest scrollback row (`0`) through the live screen, so
/// it stays valid only until new rows scroll in (a search refreshes its hits then). A hit
/// crossing a wrapped row continues in `rest`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalMatch {
    pub line: usize,
    pub start_col: u16,
    pub end_col: u16,
    pub rest: Vec<MatchSegment>,
}

impl TerminalMatch {
    /// Every piece of the hit, first row first.
    pub fn segments(&self) -> impl Iterator<Item = MatchSegment> + '_ {
        std::iter::once(MatchSegment {
            line: self.line,
            start_col: self.start_col,
            end_col: self.end_col,
        })
        .chain(self.rest.iter().copied())
    }
}

/// A URL printed on screen, or an OSC 8 hyperlink. One span per screen row it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalLink {
    pub target: String,
    pub spans: Vec<TerminalSpan>,
}

/// Most hits [`find_all`] returns: a query like `e` in a full scrollback must stay cheap.
pub(super) const MAX_MATCHES: usize = 1_000;
/// URL schemes recognised as links.
const SCHEMES: [&str; 3] = ["https://", "http://", "file://"];
/// Characters that end a URL, and that are dropped from its end when they trail it.
const URL_STOP: &[char] = &['<', '>', '"', '\'', '`', '|', '\\', '^', '{', '}'];
const URL_TRAILING: &[char] = &['.', ',', ';', ':', '!', '?', ')', ']', '*'];

/// One character of a row, the cells it covers and the hyperlink it carries.
#[derive(Clone)]
struct Glyph {
    ch: char,
    col: u16,
    width: u16,
    link: Option<Hyperlink>,
}

/// A glyph of a logical (unwrapped) line with the row it was on.
#[derive(Clone)]
struct Placed {
    glyph: Glyph,
    /// Document line (search) or viewport row (links).
    row: usize,
}

/// The characters of grid line `line`, empty cells as spaces.
fn row_glyphs(emu: &Emulator, line: Line) -> Vec<Glyph> {
    let row = &emu.term.grid()[line];
    let mut glyphs = Vec::with_capacity(emu.term.columns());
    for col in 0..emu.term.columns() {
        let cell = &row[Column(col)];
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        let width = if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        glyphs.push(Glyph {
            ch: cell.c,
            col: u16::try_from(col).unwrap_or(u16::MAX),
            width,
            link: cell.extra.is_some().then(|| cell.hyperlink()).flatten(),
        });
    }
    glyphs
}

/// Whether the program wrapped grid line `line` onto the next one.
fn is_wrapped(emu: &Emulator, line: Line) -> bool {
    let last = emu.term.last_column();
    emu.term.grid()[line][last].flags.contains(Flags::WRAPLINE)
}

fn fold(ch: char) -> char {
    ch.to_lowercase().next().unwrap_or(ch)
}

/// Join the rows `lines` into logical lines: rows the program wrapped continue the previous
/// one, a row that ends a line drops its blank padding. `row_of` names a row for [`Placed`].
fn logical_lines(emu: &Emulator, lines: impl Iterator<Item = (Line, usize)>) -> Vec<Vec<Placed>> {
    let mut out = Vec::new();
    let mut current: Vec<Placed> = Vec::new();
    for (line, row) in lines {
        let mut glyphs = row_glyphs(emu, line);
        let wrapped = is_wrapped(emu, line);
        if !wrapped {
            while glyphs
                .last()
                .is_some_and(|glyph| glyph.ch == ' ' && glyph.link.is_none())
            {
                glyphs.pop();
            }
        }
        current.extend(glyphs.into_iter().map(|glyph| Placed { glyph, row }));
        if !wrapped {
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Every case-insensitive occurrence of `query` in the scrollback and the live screen, oldest
/// first, at most [`MAX_MATCHES`].
pub(super) fn find_all(emu: &Emulator, query: &str) -> Vec<TerminalMatch> {
    find_literal(emu, query, false)
}

/// [`find_all`] with the case rule chosen: `case_sensitive` compares characters as they are.
pub(super) fn find_literal(
    emu: &Emulator,
    query: &str,
    case_sensitive: bool,
) -> Vec<TerminalMatch> {
    let key = |ch: char| if case_sensitive { ch } else { fold(ch) };
    let needle: Vec<char> = query.chars().map(key).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let top = emu.term.topmost_line().0;
    let bottom = emu.term.bottommost_line().0;
    let rows = (top..=bottom).map(|line| (Line(line), usize::try_from(line - top).unwrap_or(0)));
    let mut found = Vec::new();
    'lines: for logical in logical_lines(emu, rows) {
        let text: Vec<char> = logical.iter().map(|placed| key(placed.glyph.ch)).collect();
        let mut start = 0;
        while start + needle.len() <= text.len() {
            if text[start..start + needle.len()] == needle[..] {
                found.push(match_from(&logical[start..start + needle.len()]));
                if found.len() >= MAX_MATCHES {
                    break 'lines;
                }
                start += needle.len();
            } else {
                start += 1;
            }
        }
    }
    found
}

fn match_from(glyphs: &[Placed]) -> TerminalMatch {
    let mut segments: Vec<MatchSegment> = Vec::new();
    for placed in glyphs {
        let end = placed.glyph.col + placed.glyph.width;
        match segments.last_mut() {
            Some(segment) if segment.line == placed.row => segment.end_col = end,
            _ => segments.push(MatchSegment {
                line: placed.row,
                start_col: placed.glyph.col,
                end_col: end,
            }),
        }
    }
    let first = segments.remove(0);
    TerminalMatch {
        line: first.line,
        start_col: first.start_col,
        end_col: first.end_col,
        rest: segments,
    }
}

/// Links on the viewed screen: OSC 8 hyperlinks first, then printed URLs. Rows the program
/// wrapped (not rows it ended) are joined, so a URL longer than the terminal is one link with a
/// span per row.
pub(super) fn find_links(emu: &Emulator) -> Vec<TerminalLink> {
    let offset = i32::try_from(emu.offset()).unwrap_or(i32::MAX);
    let rows = (0..emu.rows()).map(|row| (Line(i32::from(row) - offset), usize::from(row)));
    let mut links = Vec::new();
    for logical in logical_lines(emu, rows) {
        links.extend(links_in_line(&logical));
    }
    links
}

fn links_in_line(line: &[Placed]) -> Vec<TerminalLink> {
    let mut links = Vec::new();
    // Characters an OSC 8 link already covers are not scanned for URLs again.
    let mut covered = vec![false; line.len()];
    let mut index = 0;
    while index < line.len() {
        let Some(link) = &line[index].glyph.link else {
            index += 1;
            continue;
        };
        let mut end = index;
        while end < line.len() && line[end].glyph.link.as_ref() == Some(link) {
            covered[end] = true;
            end += 1;
        }
        links.push(link_from(line, index, end, link.uri().to_owned()));
        index = end;
    }
    let text: Vec<char> = line.iter().map(|placed| placed.glyph.ch).collect();
    let mut index = 0;
    while index < text.len() {
        let Some(scheme_len) = scheme_at(&text, index).filter(|_| !covered[index]) else {
            index += 1;
            continue;
        };
        let mut end = index + scheme_len;
        while end < text.len()
            && !covered[end]
            && !text[end].is_whitespace()
            && !text[end].is_control()
            && !URL_STOP.contains(&text[end])
        {
            end += 1;
        }
        while end > index + scheme_len && URL_TRAILING.contains(&text[end - 1]) {
            // A closing bracket belongs to the URL when its opener does (`/wiki/Rust_(language)`).
            if matches!(text[end - 1], ')' | ']') {
                let (open, close) = if text[end - 1] == ')' {
                    ('(', ')')
                } else {
                    ('[', ']')
                };
                let opened = text[index..end].iter().filter(|&&c| c == open).count();
                let closed = text[index..end].iter().filter(|&&c| c == close).count();
                if opened >= closed {
                    break;
                }
            }
            end -= 1;
        }
        if end > index + scheme_len {
            let target: String = text[index..end].iter().collect();
            for slot in covered.iter_mut().take(end).skip(index) {
                *slot = true;
            }
            links.push(link_from(line, index, end, target));
        }
        index = end.max(index + 1);
    }
    file_links_in_line(line, &covered, &mut links);
    links
}

/// Characters that delimit a path token in terminal output.
fn path_stop(ch: char) -> bool {
    ch.is_whitespace()
        || ch.is_control()
        || matches!(
            ch,
            '"' | '\'' | '`' | '<' | '>' | '|' | '\\' | '^' | '{' | '}'
        )
}

/// Add `path:line` (and `path:line:column`) links, e.g. `crates/app.rs:42:7`.
fn file_links_in_line(line: &[Placed], covered: &[bool], links: &mut Vec<TerminalLink>) {
    let text: Vec<char> = line.iter().map(|placed| placed.glyph.ch).collect();
    let mut index = 0;
    while index < text.len() {
        if covered[index] || path_stop(text[index]) || matches!(text[index], '(' | '[') {
            index += 1;
            continue;
        }
        let start = index;
        while index < text.len() && !covered[index] && !path_stop(text[index]) {
            index += 1;
        }
        let mut end = index;
        while end > start
            && matches!(
                text[end - 1],
                '.' | ',' | ';' | '!' | '?' | ')' | ']' | '*' | ':'
            )
        {
            end -= 1;
        }
        if end > start && !covered[start..end].iter().any(|flag| *flag) {
            let token: String = text[start..end].iter().collect();
            if is_path_with_line(&token) {
                links.push(link_from(line, start, end, token));
            }
        }
    }
}

/// Whether `token` ends with `:line` or `:line:column` after a path-like prefix.
fn is_path_with_line(token: &str) -> bool {
    if token.contains("://") {
        return false;
    }
    let mut rest = token;
    let Some((prefix, last)) = rest.rsplit_once(':') else {
        return false;
    };
    if last.is_empty() || !last.chars().all(|ch| ch.is_ascii_digit()) {
        return false;
    }
    rest = prefix;
    if let Some((prefix, middle)) = rest.rsplit_once(':')
        && !middle.is_empty()
        && middle.chars().all(|ch| ch.is_ascii_digit())
    {
        rest = prefix;
    }
    !rest.is_empty()
        && (rest.contains('/') || rest.contains('.'))
        && !rest.starts_with("://")
        && rest.chars().all(|ch| !ch.is_whitespace())
}

/// Length of the URL scheme starting at `at`, matched case-insensitively.
fn scheme_at(text: &[char], at: usize) -> Option<usize> {
    SCHEMES.iter().find_map(|scheme| {
        let wanted: Vec<char> = scheme.chars().collect();
        let window = text.get(at..at + wanted.len())?;
        window
            .iter()
            .zip(&wanted)
            .all(|(have, want)| fold(*have) == *want)
            .then_some(wanted.len())
    })
}

fn link_from(line: &[Placed], start: usize, end: usize, target: String) -> TerminalLink {
    let mut spans: Vec<TerminalSpan> = Vec::new();
    for placed in &line[start..end] {
        let (first, last) = (placed.glyph.col, placed.glyph.col + placed.glyph.width);
        let row = u16::try_from(placed.row).unwrap_or(u16::MAX);
        match spans.last_mut() {
            Some(span) if span.row == row => span.end_col = last,
            _ => spans.push(TerminalSpan {
                row,
                start_col: first,
                end_col: last,
            }),
        }
    }
    TerminalLink { target, spans }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emulator(rows: u16, cols: u16, bytes: &[u8]) -> Emulator {
        let mut emu = Emulator::new(rows, cols);
        emu.feed(bytes);
        emu
    }

    fn hit(line: usize, start_col: u16, end_col: u16) -> TerminalMatch {
        TerminalMatch {
            line,
            start_col,
            end_col,
            rest: Vec::new(),
        }
    }

    #[test]
    fn search_is_case_insensitive_and_reports_screen_columns() {
        let emu = emulator(4, 20, b"Hello hello\r\nxx HELLO");
        assert_eq!(
            find_all(&emu, "hello"),
            vec![hit(0, 0, 5), hit(0, 6, 11), hit(1, 3, 8)]
        );
        assert!(find_all(&emu, "").is_empty());
        assert!(find_all(&emu, "absent").is_empty());
    }

    #[test]
    fn search_covers_scrollback_oldest_first() {
        let mut emu = Emulator::new(3, 10);
        for n in 0..12 {
            emu.feed(format!("row{n:02}\r\n").as_bytes());
        }
        let hits = find_all(&emu, "row0");
        // rows 00..09 matched; every hit's line is its position in scrollback + screen.
        assert_eq!(hits.len(), 10);
        assert_eq!(hits[0].line, 0);
        assert!(hits.windows(2).all(|pair| pair[0].line < pair[1].line));
        let last = find_all(&emu, "row11");
        assert_eq!(last.len(), 1);
        assert_eq!(last[0].line, emu.history() + 1);
    }

    #[test]
    fn wide_characters_count_two_columns() {
        let emu = emulator(2, 20, "가나다 abc".as_bytes());
        let hits = find_all(&emu, "abc");
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].start_col, hits[0].end_col), (7, 10));
        let ko = find_all(&emu, "나");
        assert_eq!((ko[0].start_col, ko[0].end_col), (2, 4));
    }

    #[test]
    fn a_hit_may_cross_a_wrapped_row() {
        // 14 characters on a 10-column terminal wrap after the 10th.
        let emu = emulator(4, 10, b"0123456789abcd");
        let hits = find_all(&emu, "89ab");
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(
            (hits[0].line, hits[0].start_col, hits[0].end_col),
            (0, 8, 10)
        );
        assert_eq!(
            hits[0].rest,
            vec![MatchSegment {
                line: 1,
                start_col: 0,
                end_col: 2
            }]
        );
    }

    #[test]
    fn hit_count_is_capped() {
        let mut emu = Emulator::new(5, 100);
        for _ in 0..1500 {
            emu.feed(b"eeeeeeeeee\r\n");
        }
        assert_eq!(find_all(&emu, "e").len(), MAX_MATCHES);
    }

    fn targets(emu: &Emulator) -> Vec<String> {
        find_links(emu)
            .into_iter()
            .map(|link| link.target)
            .collect()
    }

    #[test]
    fn urls_are_found_and_trailing_punctuation_is_dropped() {
        let emu = emulator(
            5,
            80,
            b"see https://docs.invalid/a?b=1, and (http://x.test/p). \"https://q.test/\"\r\n\
              wiki https://en.wikipedia.org/wiki/Rust_(language). done\r\nfile:///tmp/a.log: error",
        );
        assert_eq!(
            targets(&emu),
            vec![
                "https://docs.invalid/a?b=1",
                "http://x.test/p",
                "https://q.test/",
                "https://en.wikipedia.org/wiki/Rust_(language)",
                "file:///tmp/a.log",
            ]
        );
    }

    #[test]
    fn link_spans_point_at_the_cells_of_the_url() {
        let emu = emulator(3, 40, b"go: https://a.test/x now");
        let links = find_links(&emu);
        assert_eq!(links.len(), 1);
        assert_eq!(
            links[0].spans,
            vec![TerminalSpan {
                row: 0,
                start_col: 4,
                end_col: 20
            }]
        );
    }

    #[test]
    fn a_wrapped_url_is_one_link_with_a_span_per_row() {
        // 38 characters on a 20-column terminal: the program does not print a newline.
        let emu = emulator(4, 20, b"https://docs.invalid/very/long/path/xy");
        let links = find_links(&emu);
        assert_eq!(links.len(), 1, "{links:?}");
        assert_eq!(links[0].target, "https://docs.invalid/very/long/path/xy");
        assert_eq!(links[0].spans.len(), 2);
        assert_eq!(
            links[0].spans[0],
            TerminalSpan {
                row: 0,
                start_col: 0,
                end_col: 20
            }
        );
        assert_eq!(links[0].spans[1].row, 1);
    }

    #[test]
    fn a_url_does_not_continue_across_a_real_line_break() {
        let emu = emulator(3, 20, b"https://a.test/ab\r\ncd");
        assert_eq!(targets(&emu), vec!["https://a.test/ab"]);
    }

    #[test]
    fn bare_schemes_and_other_text_are_not_links() {
        let emu = emulator(3, 40, b"https:// and ftp://x.test and plain.com");
        assert!(targets(&emu).is_empty());
    }

    #[test]
    fn osc8_hyperlinks_carry_their_own_target_and_cells() {
        // `ESC ] 8 ; ; URI ST text ESC ] 8 ; ; ST`: the label is not a URL, the target is.
        let emu = emulator(
            3,
            40,
            b"open \x1b]8;;https://docs.test/page\x1b\\the docs\x1b]8;;\x1b\\ now",
        );
        let links = find_links(&emu);
        assert_eq!(links.len(), 1, "{links:?}");
        assert_eq!(links[0].target, "https://docs.test/page");
        assert_eq!(
            links[0].spans,
            vec![TerminalSpan {
                row: 0,
                start_col: 5,
                end_col: 13
            }]
        );
    }

    #[test]
    fn an_osc8_label_that_looks_like_a_url_is_one_link_to_the_osc8_target() {
        let emu = emulator(
            3,
            60,
            b"\x1b]8;;https://real.test/\x1b\\https://fake.test/\x1b]8;;\x1b\\",
        );
        assert_eq!(targets(&emu), vec!["https://real.test/"]);
    }
}
