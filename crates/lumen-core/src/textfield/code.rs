//! Row wrapping of source lines in the inspector viewer/editor. One implementation shared by the
//! view (painting rows) and the state (scrolling the caret into view, hit-testing clicks).

use std::ops::Range;

/// Longest wrapped row, in characters, for a viewer `width` px wide (13 px mono, 40 px gutter and
/// 24 px of padding).
pub fn max_chars_for(width: f32) -> usize {
    (((width - 24.0 - 40.0) / (13.0 * 0.605)).max(16.0)) as usize
}

/// A line longer than this many bytes is "very long": it wraps into fixed-width rows that are
/// found by arithmetic, and it is shown without syntax colours.
pub const LONG_LINE_BYTES: usize = 10_000;

/// Widest row of a very long line, so that one stays drawable with wrapping off.
pub const LONG_ROW_CHARS: usize = 200;

#[must_use]
pub fn is_long_line(line: &str) -> bool {
    line.len() > LONG_LINE_BYTES
}

fn long_limit(max_chars: usize) -> usize {
    max_chars.clamp(8, LONG_ROW_CHARS)
}

/// The rows `rows` of a very long `line` as `(first column, text)`: only these are built.
#[must_use]
pub fn long_line_rows(line: &str, max_chars: usize, rows: Range<usize>) -> Vec<(usize, String)> {
    let limit = long_limit(max_chars);
    let column = rows.start * limit;
    // One byte per char in ASCII text, so the first row is reached without walking to it.
    let mut rest = if line.is_ascii() {
        line.get(column..).unwrap_or("").chars()
    } else {
        let mut chars = line.chars();
        if column > 0 {
            chars.nth(column - 1);
        }
        chars
    };
    rows.map_while(|row| {
        let text: String = rest.by_ref().take(limit).collect();
        (!text.is_empty()).then_some((row * limit, text))
    })
    .collect()
}

/// End (exclusive, in chars) of the row that starts at `start`, preferring a break after
/// whitespace or `, ) } ; ]` in the last third of the row. The one rule behind every wrap
/// function here, so row counts, ranges and strings cannot disagree.
fn row_end(chars: &[char], start: usize, limit: usize) -> usize {
    let hard = start + limit;
    if hard >= chars.len() {
        return chars.len();
    }
    let min_break = start + limit * 2 / 3;
    (min_break..hard)
        .rev()
        .find(|&index| {
            chars[index].is_whitespace() || matches!(chars[index], ',' | ')' | '}' | ';' | ']')
        })
        .map_or(hard, |index| index + 1)
}

/// Split `line` into rows of at most `max_chars` characters, preferring a break after whitespace
/// or `, ) } ; ]` in the last third of the row. Rows tile the line exactly.
pub fn wrap_code_line(line: &str, max_chars: usize) -> Vec<String> {
    if line.is_empty() {
        return vec![String::new()];
    }
    if is_long_line(line) {
        let rows = wrap_code_line_count(line, max_chars);
        return long_line_rows(line, max_chars, 0..rows)
            .into_iter()
            .map(|(_, row)| row)
            .collect();
    }
    let limit = max_chars.max(8);
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let end = row_end(&chars, start, limit);
        out.push(chars[start..end].iter().collect());
        start = end;
    }
    out
}

/// `wrap_code_line(line, max_chars).len()` without building the rows. `scratch` holds the line's
/// chars between calls, so counting thousands of lines allocates once.
pub fn wrap_code_line_count_with(line: &str, max_chars: usize, scratch: &mut Vec<char>) -> usize {
    if is_long_line(line) {
        return line.chars().count().div_ceil(long_limit(max_chars));
    }
    let limit = max_chars.max(8);
    if line.len() <= limit {
        return 1;
    }
    scratch.clear();
    scratch.extend(line.chars());
    let mut rows = 0usize;
    let mut start = 0usize;
    while start < scratch.len() {
        start = row_end(scratch, start, limit);
        rows += 1;
    }
    rows
}

/// `wrap_code_line(line, max_chars).len()` without building the rows.
pub fn wrap_code_line_count(line: &str, max_chars: usize) -> usize {
    wrap_code_line_count_with(line, max_chars, &mut Vec::new())
}

/// Character ranges `(start, end)` of the rows of `line` (same split as [`wrap_code_line`]).
pub fn wrap_code_ranges(line: &str, max_chars: usize) -> Vec<(usize, usize)> {
    if is_long_line(line) {
        let (limit, chars) = (long_limit(max_chars), line.chars().count());
        return (0..chars)
            .step_by(limit)
            .map(|start| (start, (start + limit).min(chars)))
            .collect();
    }
    let mut start = 0usize;
    wrap_code_line(line, max_chars)
        .iter()
        .map(|row| {
            let end = start + row.chars().count();
            let range = (start, end);
            start = end;
            range
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_very_long_line_wraps_into_fixed_rows_that_agree() {
        for line in ["ab, cd ".repeat(3000), "가나 다,".repeat(3000)] {
            for max in [40, 1_000_000] {
                let rows = wrap_code_line(&line, max);
                assert_eq!(rows.concat(), line);
                assert_eq!(rows.len(), wrap_code_line_count(&line, max));
                assert!(rows.iter().all(|row| row.chars().count() <= LONG_ROW_CHARS));
                let ranges = wrap_code_ranges(&line, max);
                assert_eq!(ranges.len(), rows.len());
                assert_eq!(ranges.last().map(|r| r.1), Some(line.chars().count()));
                let some = long_line_rows(&line, max, 3..6);
                let got: Vec<&str> = some.iter().map(|(_, row)| row.as_str()).collect();
                assert_eq!(
                    got,
                    rows[3..6].iter().map(String::as_str).collect::<Vec<_>>()
                );
                assert_eq!(some[0].0, ranges[3].0);
                assert!(long_line_rows(&line, max, rows.len()..rows.len() + 2).is_empty());
            }
        }
    }

    #[test]
    fn rows_tile_the_line_and_counts_agree() {
        let line =
            "let value = compute(first, second, third); // a trailing comment that wraps around";
        for max in [8, 16, 30, 200] {
            let rows = wrap_code_line(line, max);
            assert_eq!(rows.concat(), line, "max {max}");
            assert_eq!(
                rows.len(),
                wrap_code_line_count(line, max),
                "count at {max}"
            );
            let ranges = wrap_code_ranges(line, max);
            assert_eq!(ranges.len(), rows.len());
            assert_eq!(ranges.last().map(|r| r.1), Some(line.chars().count()));
        }
        assert_eq!(wrap_code_line("", 20), [""]);
    }

    #[test]
    fn counting_with_a_scratch_buffer_matches_the_rows_for_wide_chars_too() {
        let mut scratch = Vec::new();
        for line in [
            "",
            "short",
            "fn main() { println!(\"héllo wörld, ünïcode ✓ column\"); } // trailing comment text",
            &"x".repeat(100),
            &"日本語のテキスト ".repeat(12),
        ] {
            for max in [8, 20, 37, 500] {
                assert_eq!(
                    wrap_code_line_count_with(line, max, &mut scratch),
                    wrap_code_line(line, max).len(),
                    "{line:?} at {max}"
                );
            }
        }
    }
}
