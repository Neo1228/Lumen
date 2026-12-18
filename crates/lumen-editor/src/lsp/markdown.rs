//! The Markdown a server puts in hover, signature and completion documentation, reduced to what
//! a small popup draws: fenced code, headings, bullets, rules and paragraphs with inline code,
//! bold, italic and links. Not a full CommonMark parser: no tables, no HTML, no nesting.

use serde_json::Value;

/// How a run of inline text is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Plain,
    Code,
    Bold,
    Italic,
    /// Link text (the target is dropped: a popup cannot follow it).
    Link,
}

/// A run of text in one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

impl Span {
    fn new(text: impl Into<String>, style: Style) -> Self {
        Self {
            text: text.into(),
            style,
        }
    }
}

/// One block of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// A fenced (or `MarkedString` language) code block, one string per line.
    Code {
        language: String,
        lines: Vec<String>,
    },
    Heading(Vec<Span>),
    Bullet(Vec<Span>),
    Paragraph(Vec<Span>),
    Rule,
}

/// Longest document the popups keep (bytes of source text).
const MAX_SOURCE: usize = 8000;

/// Inline spans of one line of Markdown.
pub fn parse_inline(line: &str) -> Vec<Span> {
    let chars: Vec<char> = line.chars().collect();
    let mut spans: Vec<Span> = Vec::new();
    let mut plain = String::new();
    let flush = |plain: &mut String, spans: &mut Vec<Span>| {
        if !plain.is_empty() {
            spans.push(Span::new(std::mem::take(plain), Style::Plain));
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        match ch {
            '\\' if chars.get(i + 1).is_some_and(char::is_ascii_punctuation) => {
                plain.push(chars[i + 1]);
                i += 2;
            }
            '`' => {
                let ticks = chars[i..].iter().take_while(|c| **c == '`').count();
                match find_run(&chars, i + ticks, '`', ticks) {
                    Some(end) => {
                        flush(&mut plain, &mut spans);
                        let body: String = chars[i + ticks..end].iter().collect();
                        spans.push(Span::new(body.trim().to_owned(), Style::Code));
                        i = end + ticks;
                    }
                    None => {
                        plain.extend(std::iter::repeat_n('`', ticks));
                        i += ticks;
                    }
                }
            }
            '*' | '_' if chars.get(i + 1) == Some(&ch) && emphasis_opens(&chars, i, 2) => {
                match find_run(&chars, i + 2, ch, 2) {
                    Some(end) if end > i + 2 => {
                        flush(&mut plain, &mut spans);
                        let body: String = chars[i + 2..end].iter().collect();
                        spans.push(Span::new(body, Style::Bold));
                        i = end + 2;
                    }
                    _ => {
                        plain.push(ch);
                        i += 1;
                    }
                }
            }
            '*' if emphasis_opens(&chars, i, 1) => match find_run(&chars, i + 1, '*', 1) {
                Some(end) if end > i + 1 => {
                    flush(&mut plain, &mut spans);
                    let body: String = chars[i + 1..end].iter().collect();
                    spans.push(Span::new(body, Style::Italic));
                    i = end + 1;
                }
                _ => {
                    plain.push(ch);
                    i += 1;
                }
            },
            '[' => match link_at(&chars, i) {
                Some((text, next)) => {
                    flush(&mut plain, &mut spans);
                    let inner = parse_inline(&text);
                    // A link around inline code keeps the code look.
                    if inner.iter().any(|s| s.style == Style::Code) {
                        spans.extend(inner);
                    } else {
                        spans.push(Span::new(text, Style::Link));
                    }
                    i = next;
                }
                None => {
                    plain.push(ch);
                    i += 1;
                }
            },
            _ => {
                plain.push(ch);
                i += 1;
            }
        }
    }
    flush(&mut plain, &mut spans);
    spans
}

/// Whether an emphasis run of `width` marks at `at` may open: followed by a non-space and not
/// preceded by a letter or digit (so `snake_case` and `2 * 3` stay as they are).
fn emphasis_opens(chars: &[char], at: usize, width: usize) -> bool {
    let after = chars.get(at + width);
    let before = at.checked_sub(1).and_then(|b| chars.get(b));
    after.is_some_and(|c| !c.is_whitespace() && *c != chars[at])
        && before.is_none_or(|c| !c.is_alphanumeric())
}

/// Index of the first run of exactly `count` `mark`s at or after `from`.
fn find_run(chars: &[char], from: usize, mark: char, count: usize) -> Option<usize> {
    let mut i = from;
    while i < chars.len() {
        if chars[i] == mark {
            let run = chars[i..].iter().take_while(|c| **c == mark).count();
            if run == count {
                return Some(i);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    None
}

/// `[text](target)` at `at`: the text and the index after the closing parenthesis.
fn link_at(chars: &[char], at: usize) -> Option<(String, usize)> {
    let mut depth = 0usize;
    let mut close = None;
    for (offset, c) in chars[at..].iter().enumerate() {
        match c {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(at + offset);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let mut paren = 0usize;
    for (offset, c) in chars[close + 1..].iter().enumerate() {
        match c {
            '(' => paren += 1,
            ')' => {
                paren -= 1;
                if paren == 0 {
                    let text: String = chars[at + 1..close].iter().collect();
                    return Some((text, close + 1 + offset + 1));
                }
            }
            _ => {}
        }
    }
    None
}

fn fence_of(line: &str) -> Option<(char, usize, &str)> {
    let trimmed = line.trim_start();
    let mark = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = trimmed.chars().take_while(|c| *c == mark).count();
    (run >= 3).then(|| (mark, run, trimmed[run..].trim()))
}

fn is_rule(line: &str) -> bool {
    let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3
        && compact
            .chars()
            .all(|c| c == compact.chars().next().unwrap_or(' '))
        && matches!(compact.chars().next(), Some('-' | '*' | '_'))
}

/// Parse Markdown source into blocks. Consecutive prose lines of one paragraph are joined.
pub fn parse_markdown(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<String> = Vec::new();
    let mut lines = source.lines();
    let flush = |paragraph: &mut Vec<String>, blocks: &mut Vec<Block>| {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(parse_inline(&paragraph.join(" "))));
            paragraph.clear();
        }
    };
    while let Some(line) = lines.next() {
        if let Some((mark, run, language)) = fence_of(line) {
            flush(&mut paragraph, &mut blocks);
            let mut code = Vec::new();
            for inner in lines.by_ref() {
                if fence_of(inner)
                    .is_some_and(|(m, r, rest)| m == mark && r >= run && rest.is_empty())
                {
                    break;
                }
                code.push(inner.trim_end().to_owned());
            }
            blocks.push(Block::Code {
                language: language
                    .split([' ', ',', '{'])
                    .next()
                    .unwrap_or("")
                    .to_owned(),
                lines: code,
            });
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut paragraph, &mut blocks);
        } else if is_rule(trimmed) && !trimmed.starts_with("* ") {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Rule);
        } else if let Some(title) = heading_of(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Heading(parse_inline(title)));
        } else if let Some(item) = bullet_of(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Bullet(parse_inline(item)));
        } else if paragraph.is_empty()
            && let Some(first) = line.strip_prefix("    ")
        {
            // An indented code block.
            let mut code = vec![first.trim_end().to_owned()];
            loop {
                let mut rest = lines.clone();
                match rest.next().and_then(|next| next.strip_prefix("    ")) {
                    Some(stripped) => {
                        code.push(stripped.trim_end().to_owned());
                        lines = rest;
                    }
                    None => break,
                }
            }
            blocks.push(Block::Code {
                language: String::new(),
                lines: code,
            });
        } else {
            paragraph.push(trimmed.to_owned());
        }
    }
    flush(&mut paragraph, &mut blocks);
    blocks
}

fn heading_of(line: &str) -> Option<&str> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    (1..=6)
        .contains(&hashes)
        .then(|| line[hashes..].strip_prefix(' '))
        .flatten()
        .map(str::trim)
}

fn bullet_of(line: &str) -> Option<&str> {
    for marker in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(marker) {
            return Some(rest.trim());
        }
    }
    None
}

/// Hover or signature contents (`MarkedString`, `MarkupContent` or an array of them) as blocks.
pub fn blocks_from_contents(contents: &Value) -> Vec<Block> {
    fn walk(value: &Value, out: &mut Vec<Block>, budget: &mut usize) {
        if *budget == 0 {
            return;
        }
        match value {
            Value::String(text) => push_markdown(text, out, budget),
            Value::Array(items) => items.iter().for_each(|item| walk(item, out, budget)),
            Value::Object(map) => {
                let Some(text) = map.get("value").and_then(Value::as_str) else {
                    return;
                };
                if let Some(language) = map.get("language").and_then(Value::as_str) {
                    *budget = budget.saturating_sub(text.len());
                    out.push(Block::Code {
                        language: language.to_owned(),
                        lines: text.lines().map(str::to_owned).collect(),
                    });
                } else if map.get("kind").and_then(Value::as_str) == Some("plaintext") {
                    *budget = budget.saturating_sub(text.len());
                    for line in text.lines() {
                        out.push(Block::Paragraph(vec![Span::new(line, Style::Plain)]));
                    }
                } else {
                    push_markdown(text, out, budget);
                }
            }
            _ => {}
        }
    }
    fn push_markdown(text: &str, out: &mut Vec<Block>, budget: &mut usize) {
        let mut end = text.len().min(*budget);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        *budget -= end;
        out.extend(parse_markdown(&text[..end]));
    }
    let mut out = Vec::new();
    let mut budget = MAX_SOURCE;
    walk(contents, &mut out, &mut budget);
    out
}

/// One drawn row of a laid-out document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub spans: Vec<Span>,
    pub kind: LineKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Text,
    /// Part of a code block (drawn monospace as one run).
    Code,
    Heading,
    /// First row of a bullet (the marker is drawn by the view).
    Bullet,
    /// Further rows of a bullet (indented like its text).
    BulletMore,
    Rule,
    /// Space between blocks.
    Gap,
}

/// Lay `blocks` out in rows no wider than `width`; `measure` gives the width of a run in a
/// style. Code rows are cut at the width, never wrapped (a signature is read as a line).
/// At most `max_rows` rows come back, the last ending in an ellipsis when rows were cut.
pub fn layout(
    blocks: &[Block],
    width: f32,
    max_rows: usize,
    measure: &dyn Fn(&str, Style) -> f32,
) -> Vec<Line> {
    let mut rows: Vec<Line> = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        let joins_list = matches!(block, Block::Bullet(_))
            && index > 0
            && matches!(blocks[index - 1], Block::Bullet(_));
        if index > 0 && !joins_list && !matches!(rows.last(), Some(l) if l.kind == LineKind::Gap) {
            rows.push(Line {
                spans: Vec::new(),
                kind: LineKind::Gap,
            });
        }
        match block {
            Block::Code { lines, .. } => {
                for line in lines {
                    let mut text = line.replace('\t', "    ");
                    while measure(&text, Style::Code) > width && text.pop().is_some() {}
                    rows.push(Line {
                        spans: vec![Span::new(text, Style::Code)],
                        kind: LineKind::Code,
                    });
                }
            }
            Block::Heading(spans) => wrap(
                spans,
                width,
                LineKind::Heading,
                LineKind::Heading,
                measure,
                &mut rows,
            ),
            Block::Bullet(spans) => wrap(
                spans,
                width - 14.0,
                LineKind::Bullet,
                LineKind::BulletMore,
                measure,
                &mut rows,
            ),
            Block::Paragraph(spans) => wrap(
                spans,
                width,
                LineKind::Text,
                LineKind::Text,
                measure,
                &mut rows,
            ),
            Block::Rule => rows.push(Line {
                spans: Vec::new(),
                kind: LineKind::Rule,
            }),
        }
        if rows.len() > max_rows {
            break;
        }
    }
    while rows.last().is_some_and(|l| l.kind == LineKind::Gap) {
        rows.pop();
    }
    if rows.len() > max_rows {
        rows.truncate(max_rows);
        if let Some(last) = rows.last_mut() {
            last.spans.push(Span::new("…", Style::Plain));
        }
    }
    rows
}

fn wrap(
    spans: &[Span],
    width: f32,
    first: LineKind,
    more: LineKind,
    measure: &dyn Fn(&str, Style) -> f32,
    rows: &mut Vec<Line>,
) {
    let mut current: Vec<Span> = Vec::new();
    let mut used = 0.0_f32;
    let mut kind = first;
    for span in spans {
        for word in span.text.split_inclusive(' ') {
            let w = measure(word, span.style);
            if used + w > width && !current.is_empty() {
                trim_end(&mut current);
                rows.push(Line {
                    spans: std::mem::take(&mut current),
                    kind,
                });
                kind = more;
                used = 0.0;
            }
            match current.last_mut() {
                Some(last) if last.style == span.style => last.text.push_str(word),
                _ => current.push(Span::new(word, span.style)),
            }
            used += w;
        }
    }
    if !current.is_empty() {
        trim_end(&mut current);
        rows.push(Line {
            spans: current,
            kind,
        });
    }
}

fn trim_end(spans: &mut Vec<Span>) {
    if let Some(last) = spans.last_mut() {
        last.text.truncate(last.text.trim_end().len());
    }
    while spans.last().is_some_and(|s| s.text.is_empty()) {
        spans.pop();
    }
}

/// Plain text of `blocks` (what a screen reader or the status line gets).
pub fn plain_text(blocks: &[Block]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for block in blocks {
        match block {
            Block::Code { lines, .. } => parts.push(lines.join("\n")),
            Block::Heading(spans) | Block::Paragraph(spans) => parts.push(join_spans(spans)),
            Block::Bullet(spans) => parts.push(format!("- {}", join_spans(spans))),
            Block::Rule => {}
        }
    }
    parts.join("\n")
}

fn join_spans(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn s(text: &str, style: Style) -> Span {
        Span::new(text, style)
    }

    #[test]
    fn inline_marks_become_styled_runs_and_stray_marks_stay() {
        assert_eq!(
            parse_inline("a `b c` **d** *e* [f](http://x) \\_g_ snake_case 2 * 3"),
            vec![
                s("a ", Style::Plain),
                s("b c", Style::Code),
                s(" ", Style::Plain),
                s("d", Style::Bold),
                s(" ", Style::Plain),
                s("e", Style::Italic),
                s(" ", Style::Plain),
                s("f", Style::Link),
                s(" _g_ snake_case 2 * 3", Style::Plain),
            ]
        );
        assert_eq!(
            parse_inline("[`Option`](https://doc/x)"),
            vec![s("Option", Style::Code)]
        );
        assert_eq!(
            parse_inline("unclosed `tick and **bold"),
            vec![s("unclosed `tick and **bold", Style::Plain)]
        );
    }

    #[test]
    fn documents_split_into_code_headings_bullets_rules_and_paragraphs() {
        let blocks = parse_markdown(
            "```rust\nfn x()\n```\n\n---\n\n# Title\nfirst line\nsecond line\n\n- one\n- two `x`\n\n    indented\n    code\n~~~\ntilde\n~~~",
        );
        assert_eq!(blocks.len(), 8, "{blocks:?}");
        assert_eq!(
            blocks[0],
            Block::Code {
                language: "rust".into(),
                lines: vec!["fn x()".into()]
            }
        );
        assert_eq!(blocks[1], Block::Rule);
        assert_eq!(blocks[2], Block::Heading(vec![s("Title", Style::Plain)]));
        assert_eq!(
            blocks[3],
            Block::Paragraph(vec![s("first line second line", Style::Plain)])
        );
        assert_eq!(blocks[4], Block::Bullet(vec![s("one", Style::Plain)]));
        assert_eq!(
            blocks[5],
            Block::Bullet(vec![s("two ", Style::Plain), s("x", Style::Code)])
        );
        assert_eq!(
            blocks[6],
            Block::Code {
                language: String::new(),
                lines: vec!["indented".into(), "code".into()]
            }
        );
        assert_eq!(
            blocks[7],
            Block::Code {
                language: String::new(),
                lines: vec!["tilde".into()]
            }
        );
    }

    #[test]
    fn contents_accept_every_lsp_shape() {
        let blocks = blocks_from_contents(&json!([
            {"language": "rust", "value": "fn a()"},
            "plain **bold**",
            {"kind": "plaintext", "value": "x *y*\nz"},
            {"kind": "markdown", "value": "- item"}
        ]));
        assert_eq!(plain_text(&blocks), "fn a()\nplain bold\nx *y*\nz\n- item");
        assert!(blocks_from_contents(&Value::Null).is_empty());
    }

    #[test]
    fn layout_wraps_prose_cuts_code_and_caps_rows() {
        let measure = |text: &str, _: Style| text.chars().count() as f32;
        let blocks =
            parse_markdown("one two three four\n\n```\nabcdefghijkl\n```\n\n- bullet text here");
        let rows = layout(&blocks, 10.0, 20, &measure);
        let shown: Vec<(LineKind, String)> = rows
            .iter()
            .map(|l| (l.kind, l.spans.iter().map(|s| s.text.as_str()).collect()))
            .collect();
        assert_eq!(
            shown,
            vec![
                (LineKind::Text, "one two".into()),
                (LineKind::Text, "three four".into()),
                (LineKind::Gap, String::new()),
                (LineKind::Code, "abcdefghij".into()),
                (LineKind::Gap, String::new()),
                (LineKind::Bullet, "bullet".into()),
                (LineKind::BulletMore, "text".into()),
                (LineKind::BulletMore, "here".into()),
            ]
        );
        let capped = layout(&blocks, 10.0, 2, &measure);
        assert_eq!(capped.len(), 2);
        assert!(capped[1].spans.last().is_some_and(|span| span.text == "…"));
    }
}
