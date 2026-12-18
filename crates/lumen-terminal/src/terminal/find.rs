//! Search options and the regular-expression mode of the terminal search.
//!
//! The literal mode lives in [`super::search`]. The pattern mode runs the emulation's own
//! DFA search over the grid, so a hit may cross rows the program wrapped and no extra
//! dependency is needed.

use std::fmt;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Direction, Point};
use alacritty_terminal::term::search::{RegexIter, RegexSearch};

use super::emulator::Emulator;
use super::search::{MAX_MATCHES, MatchSegment, TerminalMatch, find_literal};

/// How [`TerminalSession::find_with`](super::TerminalSession::find_with) reads its query.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    /// Characters must match in case (`false`: `a` finds `A`).
    pub case_sensitive: bool,
    /// The query is a regular expression instead of plain text.
    pub regex: bool,
}

/// The query is not a regular expression the search can compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidPattern;

impl fmt::Display for InvalidPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid regular expression")
    }
}

impl std::error::Error for InvalidPattern {}

/// Hits for `query`, oldest first, at most [`MAX_MATCHES`]. An empty query has no hits.
pub(super) fn find_with(
    emu: &Emulator,
    query: &str,
    options: FindOptions,
) -> Result<Vec<TerminalMatch>, InvalidPattern> {
    if !options.regex {
        return Ok(find_literal(emu, query, options.case_sensitive));
    }
    if query.is_empty() {
        return Ok(Vec::new());
    }
    // The engine is case-insensitive unless the pattern has a capital letter; the inline flag
    // makes the option win either way.
    let flag = if options.case_sensitive {
        "(?-i)"
    } else {
        "(?i)"
    };
    let Ok(mut regex) = RegexSearch::new(&format!("{flag}{query}")) else {
        return Err(InvalidPattern);
    };
    let term = &emu.term;
    let start = Point::new(term.topmost_line(), Column(0));
    let end = Point::new(term.bottommost_line(), term.last_column());
    let top = term.topmost_line().0;
    let last_col = u16::try_from(term.columns()).unwrap_or(u16::MAX);
    let mut found = Vec::new();
    for hit in RegexIter::new(start, end, Direction::Right, term, &mut regex) {
        let (from, to) = (*hit.start(), *hit.end());
        // An empty match has no cells to highlight; skipping it also avoids the iterator's
        // one-cell advance being reported as a hit.
        if from == to {
            continue;
        }
        let mut segments = Vec::new();
        for line in from.line.0..=to.line.0 {
            let first = if line == from.line.0 {
                from.column.0
            } else {
                0
            };
            let stop = if line == to.line.0 {
                to.column.0 + 1
            } else {
                usize::from(last_col)
            };
            segments.push(MatchSegment {
                line: usize::try_from(line - top).unwrap_or(0),
                start_col: u16::try_from(first).unwrap_or(u16::MAX),
                end_col: u16::try_from(stop).unwrap_or(u16::MAX).min(last_col),
            });
        }
        let mut segments = segments.into_iter();
        let Some(first) = segments.next() else {
            continue;
        };
        found.push(TerminalMatch {
            line: first.line,
            start_col: first.start_col,
            end_col: first.end_col,
            rest: segments.collect(),
        });
        if found.len() >= MAX_MATCHES {
            break;
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emulator(rows: u16, cols: u16, bytes: &[u8]) -> Emulator {
        let mut emu = Emulator::new(rows, cols);
        emu.feed(bytes);
        emu
    }

    fn lines_and_cols(hits: &[TerminalMatch]) -> Vec<(usize, u16, u16)> {
        hits.iter()
            .map(|hit| (hit.line, hit.start_col, hit.end_col))
            .collect()
    }

    #[test]
    fn literal_search_can_match_case() {
        let emu = emulator(4, 20, b"Foo foo FOO");
        let any = find_with(&emu, "foo", FindOptions::default()).unwrap_or_default();
        assert_eq!(lines_and_cols(&any), vec![(0, 0, 3), (0, 4, 7), (0, 8, 11)]);
        let exact = FindOptions {
            case_sensitive: true,
            regex: false,
        };
        let only = find_with(&emu, "foo", exact).unwrap_or_default();
        assert_eq!(lines_and_cols(&only), vec![(0, 4, 7)]);
    }

    #[test]
    fn patterns_match_screen_cells_and_honour_the_case_option() {
        let emu = emulator(4, 30, b"error 12 and ERROR 345\r\nok");
        let insensitive = FindOptions {
            case_sensitive: false,
            regex: true,
        };
        let hits = find_with(&emu, r"error \d+", insensitive).unwrap_or_default();
        assert_eq!(lines_and_cols(&hits), vec![(0, 0, 8), (0, 13, 22)]);
        let sensitive = FindOptions {
            case_sensitive: true,
            regex: true,
        };
        let hits = find_with(&emu, r"ERROR \d+", sensitive).unwrap_or_default();
        assert_eq!(lines_and_cols(&hits), vec![(0, 13, 22)]);
        let hits = find_with(&emu, r"error \d+", sensitive).unwrap_or_default();
        assert_eq!(lines_and_cols(&hits), vec![(0, 0, 8)]);
    }

    #[test]
    fn zero_width_matches_are_not_reported_as_hits() {
        let emu = emulator(4, 20, b"abc\r\ndef");
        let regex = FindOptions {
            case_sensitive: false,
            regex: true,
        };
        assert_eq!(find_with(&emu, "z*", regex), Ok(Vec::new()));
        assert_eq!(find_with(&emu, "(?:)", regex), Ok(Vec::new()));
    }

    #[test]
    fn a_bad_pattern_is_an_error_and_an_empty_one_has_no_hits() {
        let emu = emulator(4, 20, b"abc");
        let regex = FindOptions {
            case_sensitive: false,
            regex: true,
        };
        assert_eq!(find_with(&emu, "(", regex), Err(InvalidPattern));
        assert_eq!(find_with(&emu, "", regex), Ok(Vec::new()));
    }

    #[test]
    fn a_pattern_hit_reaches_into_scrollback_and_across_a_wrapped_row() {
        let mut bytes = Vec::new();
        for n in 0..12 {
            bytes.extend_from_slice(format!("row{n}\r\n").as_bytes());
        }
        bytes.extend_from_slice(b"0123456789abcdefXYZ");
        let emu = emulator(6, 16, &bytes);
        let regex = FindOptions {
            case_sensitive: false,
            regex: true,
        };
        let old = find_with(&emu, r"row[01] ", regex).unwrap_or_default();
        assert_eq!(old.len(), 2, "{old:?}");
        assert_eq!(old[0].line, 0);
        let wrapped = find_with(&emu, "ef.Y", regex).unwrap_or_default();
        assert_eq!(wrapped.len(), 1);
        assert_eq!(
            wrapped[0].rest.len(),
            1,
            "the hit continues on the next row"
        );
        assert_eq!(wrapped[0].rest[0].line, wrapped[0].line + 1);
    }
}
