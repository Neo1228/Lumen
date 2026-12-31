//! The whole-file fold scan as it was before [`super::FoldScanner`], kept verbatim as the oracle
//! for the equivalence test.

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
pub(super) fn brace_fold_ranges(language_id: &str, lines: &[String]) -> Vec<(usize, usize)> {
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
pub(super) fn fold_ranges(
    language_id: &str,
    lines: &[String],
    tab_width: usize,
) -> Vec<(usize, usize)> {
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

/// Indentation folding: every line that opens a deeper-indented block as `(first, last)`
/// (0-based, inclusive, outermost ranges included) so a view can fold each block. Blank lines
/// belong to the block above them and trailing blank lines are not folded. Runs in O(lines).
fn indent_folds(lines: &[String], tab_width: usize) -> Vec<(usize, usize)> {
    let indent_of = |line: &str| -> usize {
        let mut width = 0usize;
        for ch in line.chars() {
            match ch {
                ' ' => width += 1,
                '\t' => width += tab_width.max(1),
                _ => break,
            }
        }
        width
    };
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut folds: Vec<(usize, usize)> = Vec::new();
    let mut last_content: Option<usize> = None;
    for (index, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let indent = indent_of(line);
        while stack.last().is_some_and(|(_, open)| *open >= indent) {
            if let Some((start, _)) = stack.pop()
                && let Some(end) = last_content
                && end > start
            {
                folds.push((start, end));
            }
        }
        stack.push((index, indent));
        last_content = Some(index);
    }
    while let Some((start, _)) = stack.pop() {
        if let Some(end) = last_content
            && end > start
        {
            folds.push((start, end));
        }
    }
    folds.sort_by_key(|(start, _)| *start);
    folds
}

#[test]
fn indentation_folds_find_blocks_without_blanks() {
    let lines: Vec<String> = "a\n  b\n    c\n  d\n\ne\nf\n  g\n"
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(indent_folds(&lines, 4), vec![(0, 3), (1, 2), (6, 7)]);
    let flat: Vec<String> = "x\ny\n  z\n".lines().map(str::to_owned).collect();
    assert_eq!(indent_folds(&flat, 4), vec![(1, 2)]);
    let tabs: Vec<String> = "a\n\tb\n\tc\n".lines().map(str::to_owned).collect();
    assert_eq!(indent_folds(&tabs, 4), vec![(0, 2)]);
    let empty: Vec<String> = Vec::new();
    assert!(indent_folds(&empty, 4).is_empty());
}
