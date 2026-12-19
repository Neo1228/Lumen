//! Code folding ranges from indentation blocks and brace pairs. The view draws a chevron on each
//! first line and hides the rest of the range while folded.

use crate::indent::indent_folds;

/// Languages whose braces open and close foldable blocks.
fn brace_folds(language_id: &str) -> bool {
    !matches!(language_id, "markdown" | "plaintext" | "diff")
}

/// Languages with `/* ... */` block comments that can span lines.
fn block_comments(language_id: &str) -> bool {
    matches!(
        language_id,
        "rust"
            | "typescript"
            | "javascript"
            | "c"
            | "cpp"
            | "csharp"
            | "java"
            | "kotlin"
            | "swift"
            | "go"
            | "css"
            | "scss"
            | "php"
            | "json"
            | "json5"
            | "sql"
    )
}

/// Single quotes delimit strings in most languages; in Rust they are also lifetimes (`'a`), so the
/// scanner leaves them alone there.
fn single_quotes_are_strings(language_id: &str) -> bool {
    !matches!(language_id, "rust" | "toml" | "markdown" | "plaintext")
}

/// Walk `lines` and report `(open, close)` line pairs where a brace opened on one line closes on a
/// later line. Braces inside comments and strings are ignored.
pub fn brace_fold_ranges(language_id: &str, lines: &[String]) -> Vec<(usize, usize)> {
    if !brace_folds(language_id) {
        return Vec::new();
    }
    let comment = crate::indent::line_comment(language_id);
    let blocks = block_comments(language_id);
    let single = single_quotes_are_strings(language_id);
    let mut stack: Vec<usize> = Vec::new();
    let mut folded: Vec<(usize, usize)> = Vec::new();
    let mut in_block = false;
    let mut last_content: Option<usize> = None;
    for (line_index, line) in lines.iter().enumerate() {
        if !line.trim().is_empty() {
            last_content = Some(line_index);
        }
        let chars: Vec<char> = line.chars().collect();
        let mut quote: Option<char> = None;
        let mut escaped = false;
        let mut at = 0usize;
        while at < chars.len() {
            let ch = chars[at];
            if in_block {
                if ch == '*' && chars.get(at + 1) == Some(&'/') {
                    in_block = false;
                    at += 2;
                } else {
                    at += 1;
                }
                continue;
            }
            if let Some(open) = quote {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == open {
                    quote = None;
                }
                at += 1;
                continue;
            }
            if blocks && ch == '/' && chars.get(at + 1) == Some(&'*') {
                in_block = true;
                at += 2;
                continue;
            }
            if let Some(leader) = comment {
                let leader_chars: Vec<char> = leader.chars().collect();
                if ch == leader_chars[0]
                    && at + leader_chars.len() <= chars.len()
                    && chars[at..at + leader_chars.len()] == leader_chars[..]
                {
                    break;
                }
            }
            if ch == '"' || ch == '`' {
                quote = Some(ch);
                at += 1;
                continue;
            }
            if ch == '\'' {
                // Character literal `'x'` / `'\n'` / `'\''` is skipped whole; in Rust other
                // single quotes are lifetimes and stay ordinary code, elsewhere they open a string.
                if chars.get(at + 1) == Some(&'\\') && chars.get(at + 3) == Some(&'\'') {
                    at += 4;
                    continue;
                }
                if chars.get(at + 2) == Some(&'\'') {
                    at += 3;
                    continue;
                }
                if single {
                    quote = Some(ch);
                }
                at += 1;
                continue;
            }
            match ch {
                '{' => stack.push(line_index),
                '}' => {
                    if let Some(open) = stack.pop()
                        && line_index > open
                    {
                        folded.push((open, line_index));
                    }
                }
                _ => {}
            }
            at += 1;
        }
    }
    if let Some(end) = last_content {
        for open in stack {
            if end > open {
                folded.push((open, end));
            }
        }
    }
    folded
}

/// Every foldable `(first, last)` line range of a file: indentation blocks plus brace pairs,
/// merged so each starting line has at most one range (the widest). Sorted by first line.
pub fn fold_ranges(language_id: &str, lines: &[String], tab_width: usize) -> Vec<(usize, usize)> {
    let mut by_start: std::collections::BTreeMap<usize, usize> = std::collections::BTreeMap::new();
    for (first, last) in indent_folds(lines, tab_width)
        .into_iter()
        .chain(brace_fold_ranges(language_id, lines))
    {
        if last > first {
            let slot = by_start.entry(first).or_insert(last);
            *slot = (*slot).max(last);
        }
    }
    by_start.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    #[test]
    fn brace_folds_cover_flat_braces_and_ignore_strings_and_comments() {
        let src =
            lines("fn a() {\nlet x = '{';\n// }\nlet y = 1;\n}\nfn b()\n{\n    let z = 2;\n}\n");
        let ranges = brace_fold_ranges("rust", &src);
        assert!(ranges.contains(&(0, 4)), "flat function body: {ranges:?}");
        assert!(ranges.contains(&(6, 8)), "brace on next line: {ranges:?}");
        assert!(
            !ranges.iter().any(|(a, _)| *a == 1 || *a == 2),
            "braces in strings/comments do not fold: {ranges:?}"
        );
    }

    #[test]
    fn fold_ranges_merge_indentation_and_brace_folds() {
        let src = lines("fn a() {\nif x {\nwork();\n}\n}\n");
        let ranges = fold_ranges("rust", &src, 4);
        assert_eq!(ranges, vec![(0, 4), (1, 3)]);
        let flat = lines("a\nb\nc\n");
        assert!(fold_ranges("rust", &flat, 4).is_empty());
        let md = lines("```\n{\n}\n```\n");
        assert!(brace_fold_ranges("markdown", &md).is_empty());
    }
}
