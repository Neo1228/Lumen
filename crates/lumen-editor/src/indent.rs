//! Indentation helpers shared by the plain editor and Vim's Insert mode: auto-indent on Enter,
//! indent-unit detection, and block indent/outdent.

/// Leading lines sampled when detecting a file's indentation style.
const DETECT_SAMPLE_LINES: usize = 2000;

/// How a file indents, detected from its own lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndentStyle {
    Tabs,
    Spaces(usize),
}

impl IndentStyle {
    /// One indent step as text.
    pub fn unit(&self) -> String {
        match self {
            Self::Tabs => "\t".into(),
            Self::Spaces(n) => " ".repeat(*n),
        }
    }

    /// Width of one step in columns, given the tab stop.
    pub fn width(&self, tabstop: usize) -> usize {
        match self {
            Self::Tabs => tabstop,
            Self::Spaces(n) => *n,
        }
    }

    /// Detect the style of `text`: the dominant leading whitespace among the first 2000 lines.
    /// Spaces use the most common difference in indentation between neighbouring lines
    /// (2, 3, 4 or 8). Files without indentation get `default`.
    pub fn detect(text: &str, default: Self) -> Self {
        let mut tabs = 0usize;
        let mut spaces = 0usize;
        let mut deltas = [0usize; 9];
        let mut previous = 0usize;
        for line in text.lines().take(DETECT_SAMPLE_LINES) {
            if line.trim().is_empty() {
                continue;
            }
            if line.starts_with('\t') {
                tabs += 1;
                continue;
            }
            let width = line.len() - line.trim_start_matches(' ').len();
            if width > 0 {
                spaces += 1;
            }
            let delta = width.abs_diff(previous);
            if (2..=8).contains(&delta) {
                deltas[delta] += 1;
            }
            previous = width;
        }
        if tabs > spaces {
            return Self::Tabs;
        }
        let best = (2..=8).max_by_key(|n| (deltas[*n], 9 - *n)).unwrap_or(4);
        if spaces == 0 || deltas[best] == 0 {
            return default;
        }
        Self::Spaces(best)
    }
}

fn leading_blank(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

const fn closer_of(open: char) -> Option<char> {
    match open {
        '{' => Some('}'),
        '(' => Some(')'),
        '[' => Some(']'),
        _ => None,
    }
}

/// What Enter inserts at byte `caret` of `text`: a newline, the current line's indent, one more
/// step after an opening bracket (and the closing bracket on its own line when the caret sits
/// between a pair), and after a trailing `:` when `colon_blocks`. Returns the text and the caret
/// offset inside it.
pub fn newline_with_indent(
    text: &str,
    caret: usize,
    unit: &str,
    colon_blocks: bool,
) -> (String, usize) {
    let caret = caret.min(text.len());
    let start = text[..caret].rfind('\n').map_or(0, |at| at + 1);
    let before = &text[start..caret];
    let indent = leading_blank(before);
    let last = before.trim_end().chars().next_back();
    let after = text[caret..].chars().next();
    let opens = last.and_then(closer_of);
    let deeper = opens.is_some() || (colon_blocks && last == Some(':'));
    if let (Some(closer), Some(next)) = (opens, after)
        && closer == next
    {
        let inner = format!("\n{indent}{unit}");
        let caret_at = inner.len();
        return (format!("{inner}\n{indent}"), caret_at);
    }
    let out = if deeper {
        format!("\n{indent}{unit}")
    } else {
        format!("\n{indent}")
    };
    let len = out.len();
    (out, len)
}

/// Leading whitespace to remove when a closing bracket is typed as the first character of a line
/// that only holds indentation: one step (or the whole indent when it is shorter).
pub fn dedent_for_closer(line_before_caret: &str, unit: &str) -> Option<usize> {
    if line_before_caret.is_empty() || !line_before_caret.chars().all(|c| c == ' ' || c == '\t') {
        return None;
    }
    line_before_caret.ends_with(unit).then_some(unit.len())
}

/// Whether `lang` opens blocks with a trailing colon.
pub fn colon_blocks(language_id: &str) -> bool {
    matches!(language_id, "python" | "yaml")
}

/// The line comment leader of a language, if it has one.
pub fn line_comment(language_id: &str) -> Option<&'static str> {
    Some(match language_id {
        "rust" | "typescript" | "javascript" | "go" | "c" | "cpp" | "csharp" | "java" | "swift"
        | "kotlin" | "json5" | "scss" | "php" => "//",
        "python" | "toml" | "yaml" | "shellscript" | "ruby" | "makefile" | "dockerfile"
        | "perl" | "r" | "elixir" => "#",
        "sql" | "lua" | "haskell" => "--",
        "ini" => ";",
        "lisp" | "clojure" => ";;",
        _ => return None,
    })
}

/// Closing pair for an opening character: brackets and quotes (VS Code auto-close pairs).
pub const fn pair_for(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        '`' => Some('`'),
        _ => None,
    }
}

/// Whether `ch` closes a pair that [`pair_for`] opens.
pub const fn is_closer(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}' | '"' | '\'' | '`')
}

const fn is_quote(ch: char) -> bool {
    matches!(ch, '"' | '\'' | '`')
}

/// Whether typing `ch` at a caret with no selection should insert its closing pair.
/// `next` is the character after the caret. Quotes close only before whitespace or
/// punctuation; a single quote is not a string delimiter in Rust, JSON, TOML, INI, Markdown or
/// plain text, nor between identifier characters (apostrophes).
pub fn should_auto_close(ch: char, prev: Option<char>, next: Option<char>, language: &str) -> bool {
    let Some(closer) = pair_for(ch) else {
        return false;
    };
    if let Some(next) = next {
        let word = next.is_alphanumeric() || next == '_';
        if word {
            return false;
        }
        if next == closer && is_quote(ch) {
            return false;
        }
        if !matches!(
            next,
            ')' | ']' | '}' | ',' | ';' | ':' | '.' | '"' | '\'' | '`'
        ) && !is_quote(ch)
            && next != closer
            && !next.is_whitespace()
        {
            return false;
        }
    }
    if ch == '\'' {
        if matches!(
            language,
            "rust" | "json" | "toml" | "ini" | "markdown" | "plaintext" | "diff"
        ) {
            return false;
        }
        let ident = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        if ident(prev) || ident(next) {
            return false;
        }
    }
    true
}

/// Whether typing a closing character at `next == Some(ch)` should step over it.
pub const fn skips_over(ch: char, next: Option<char>) -> bool {
    is_closer(ch) && matches!(next, Some(n) if n == ch)
}

/// Whether Backspace between an empty pair deletes both characters.
pub const fn deletes_pair_backspace(prev: Option<char>, next: Option<char>) -> bool {
    matches!(
        (prev, next),
        (Some('('), Some(')'))
            | (Some('['), Some(']'))
            | (Some('{'), Some('}'))
            | (Some('"'), Some('"'))
            | (Some('\''), Some('\''))
            | (Some('`'), Some('`'))
    )
}

/// Indentation folding: every line that opens a deeper-indented block as `(first, last)`
/// (0-based, inclusive, outermost ranges included) so a view can fold each block. Blank lines
/// belong to the block above them and trailing blank lines are not folded. Runs in O(lines).
pub fn indent_folds(lines: &[String], tab_width: usize) -> Vec<(usize, usize)> {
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

/// Toggle line comments over whole lines. When every non-blank line already starts (after its
/// indent) with `leader`, the leader is removed, otherwise it is added at the least common
/// indent. Returns the new text for `lines_text` (lines joined by `\n`, no final break).
pub fn toggle_comment(lines_text: &str, leader: &str) -> String {
    let lines: Vec<&str> = lines_text.split('\n').collect();
    let marker = format!("{leader} ");
    let all_commented = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .all(|l| l.trim_start().starts_with(leader));
    let any_code = lines.iter().any(|l| !l.trim().is_empty());
    if !any_code {
        return lines_text.to_owned();
    }
    let common = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| leading_blank(l).len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|line| {
            if line.trim().is_empty() {
                return (*line).to_owned();
            }
            if all_commented {
                let indent = leading_blank(line);
                let rest = &line[indent.len()..];
                let rest = rest
                    .strip_prefix(&marker)
                    .or_else(|| rest.strip_prefix(leader))
                    .unwrap_or(rest);
                format!("{indent}{rest}")
            } else {
                format!("{}{marker}{}", &line[..common], &line[common..])
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_keeps_indent_and_opens_blocks() {
        assert_eq!(
            newline_with_indent("    foo", 7, "  ", false),
            ("\n    ".into(), 5)
        );
        assert_eq!(
            newline_with_indent("  if x {", 8, "  ", false),
            ("\n    ".into(), 5)
        );
        let (text, caret) = newline_with_indent("fn a() {}", 8, "    ", false);
        assert_eq!(text, "\n    \n");
        assert_eq!(caret, 5, "caret on the inner line, closer on its own line");
        assert_eq!(newline_with_indent("def f():", 8, "    ", true).0, "\n    ");
        assert_eq!(newline_with_indent("def f():", 8, "    ", false).0, "\n");
    }

    #[test]
    fn indent_style_is_detected_from_the_file() {
        assert_eq!(
            IndentStyle::detect("a\n\tb\n\t\tc\n", IndentStyle::Spaces(4)),
            IndentStyle::Tabs
        );
        assert_eq!(
            IndentStyle::detect("a\n  b\n    c\n  d\n", IndentStyle::Spaces(4)),
            IndentStyle::Spaces(2)
        );
        assert_eq!(
            IndentStyle::detect("a\n    b\n        c\n", IndentStyle::Spaces(2)),
            IndentStyle::Spaces(4)
        );
        assert_eq!(
            IndentStyle::detect("flat\n", IndentStyle::Spaces(4)),
            IndentStyle::Spaces(4)
        );
    }

    #[test]
    fn comment_toggle_adds_at_the_common_indent_and_removes_when_all_are_commented() {
        let code = "    a\n      b\n\n    c";
        let commented = toggle_comment(code, "//");
        assert_eq!(commented, "    // a\n    //   b\n\n    // c");
        assert_eq!(toggle_comment(&commented, "//"), code);
        assert_eq!(
            toggle_comment("x\n// y", "//"),
            "// x\n// // y",
            "mixed lines get commented"
        );
        assert_eq!(line_comment("rust"), Some("//"));
        assert_eq!(line_comment("markdown"), None);
        assert_eq!(line_comment("sql"), Some("--"));
        assert_eq!(line_comment("ini"), Some(";"));
        assert_eq!(line_comment("shellscript"), Some("#"));
    }

    #[test]
    fn auto_close_pairs_respect_context_and_rust_lifetimes() {
        assert!(should_auto_close('(', Some(' '), None, "rust"));
        assert!(should_auto_close('{', None, Some('\n'), "rust"));
        assert!(should_auto_close('"', None, None, "rust"));
        assert!(
            !should_auto_close('(', Some('a'), Some('b'), "rust"),
            "before a word"
        );
        assert!(
            !should_auto_close('"', None, Some('"'), "rust"),
            "closing quote skips"
        );
        assert!(
            !should_auto_close('\'', None, None, "rust"),
            "single quote is never a pair in Rust"
        );
        assert!(
            !should_auto_close('\'', Some('a'), Some(' '), "javascript"),
            "apostrophe after a word is not a quote pair"
        );
        assert!(should_auto_close('\'', None, Some(' '), "javascript"));
        assert!(skips_over(')', Some(')')));
        assert!(!skips_over('(', Some('(')));
        assert!(deletes_pair_backspace(Some('('), Some(')')));
        assert!(deletes_pair_backspace(Some('"'), Some('"')));
        assert!(!deletes_pair_backspace(Some('('), Some(']')));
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
}
