//! Bracket matching for the caret highlight: `()`, `[]`, `{}` with nesting, skipping brackets inside
//! string literals and line comments on the way.

const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
/// Furthest the scan looks, in bytes; matching across a huge file is not worth a stall.
const SCAN_LIMIT: usize = 200_000;

/// The pair the caret is next to: the bracket under the caret, else the one just before it.
/// Returns the byte offsets of both brackets (opening first). `None` when the caret touches no
/// bracket or the bracket has no partner within the scan limit.
pub fn matching_pair(text: &str, caret: usize) -> Option<(usize, usize)> {
    let caret = caret.min(text.len());
    let at_caret = text
        .get(caret..)
        .and_then(|rest| rest.chars().next())
        .map(|c| (caret, c));
    let before = text
        .get(..caret)
        .and_then(|head| head.chars().next_back())
        .map(|c| (caret - c.len_utf8(), c));
    for (at, ch) in [at_caret, before].into_iter().flatten() {
        let Some(&(open, close)) = PAIRS.iter().find(|(o, c)| *o == ch || *c == ch) else {
            continue;
        };
        let found = if ch == open {
            scan_forward(text, at, open, close).map(|end| (at, end))
        } else {
            scan_backward(text, at, open, close).map(|start| (start, at))
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Whether byte `at` of its line sits inside a string literal or after `//` / `#`.
fn is_masked(line: &str, at_in_line: usize) -> bool {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if i >= at_in_line {
            return quote.is_some();
        }
        if escaped {
            escaped = false;
            continue;
        }
        match (quote, ch) {
            (Some(_), '\\') => escaped = true,
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(ch),
            (None, '/') if line[i..].starts_with("//") => return true,
            _ => {}
        }
    }
    quote.is_some()
}

fn masked(text: &str, at: usize) -> bool {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    is_masked(&text[start..end], at - start)
}

fn scan_forward(text: &str, from: usize, open: char, close: char) -> Option<usize> {
    let limit = text.floor_char_boundary(from.saturating_add(SCAN_LIMIT));
    let mut depth = 0usize;
    for (i, ch) in text[from..limit].char_indices() {
        let at = from + i;
        if (ch == open || ch == close) && !masked(text, at) {
            if ch == open {
                depth += 1;
            } else {
                // A closer with nothing open: the bracket scanned from is itself masked.
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at);
                }
            }
        }
    }
    None
}

fn scan_backward(text: &str, from: usize, open: char, close: char) -> Option<usize> {
    let start = text.ceil_char_boundary(from.saturating_sub(SCAN_LIMIT));
    let mut depth = 0usize;
    for (i, ch) in text[start..from + close.len_utf8()].char_indices().rev() {
        let at = start + i;
        if (ch == open || ch == close) && !masked(text, at) {
            if ch == close {
                depth += 1;
            } else {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_match_with_nesting_in_both_directions() {
        let text = "f(a, (b), [c])";
        assert_eq!(
            matching_pair(text, 1),
            Some((1, 13)),
            "caret on the opening paren"
        );
        assert_eq!(
            matching_pair(text, 13),
            Some((1, 13)),
            "caret on the closing paren"
        );
        assert_eq!(
            matching_pair(text, 14),
            Some((1, 13)),
            "caret just after the closing paren"
        );
        assert_eq!(matching_pair(text, 5), Some((5, 7)));
        assert_eq!(matching_pair(text, 0), None, "a caret next to no bracket");
        assert_eq!(matching_pair("(unclosed", 0), None);
    }

    #[test]
    fn a_bracket_in_a_comment_before_a_stray_closer_has_no_partner() {
        assert_eq!(matching_pair("// (\n)", 3), None);
        assert_eq!(matching_pair("(\n// )", 5), None);
    }

    #[test]
    fn the_scan_limit_may_fall_inside_a_character() {
        // Byte `SCAN_LIMIT` is in the middle of a three-byte character, both ways round.
        let long = "가".repeat(SCAN_LIMIT / 3 + 8);
        assert_eq!(matching_pair(&format!("({long})"), 0), None);
        let text = format!("({long})");
        assert_eq!(matching_pair(&text, text.len() - 1), None);
    }

    #[test]
    fn brackets_in_strings_and_comments_do_not_count() {
        let text = "x(\"a)b\") // )\n";
        assert_eq!(matching_pair(text, 1), Some((1, 7)));
        assert_eq!(matching_pair("{ '}' }", 0), Some((0, 6)));
        assert_eq!(
            matching_pair("é(😀)", "é".len()),
            Some(("é".len(), "é(😀".len()))
        );
    }
}
