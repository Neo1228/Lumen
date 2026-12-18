//! Row wrapping of source lines in the inspector viewer/editor. One implementation shared by the
//! view (painting rows) and the state (scrolling the caret into view, hit-testing clicks).

/// Longest wrapped row, in characters, for a viewer `width` px wide (13 px mono, 40 px gutter and
/// 24 px of padding).
pub fn max_chars_for(width: f32) -> usize {
    (((width - 24.0 - 40.0) / (13.0 * 0.605)).max(16.0)) as usize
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
