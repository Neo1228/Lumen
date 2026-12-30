//! The Markdown a server puts in hover, signature and completion documentation, reduced to what
//! a small popup draws: fenced code, headings, bullets, rules and paragraphs with inline code,
//! bold, italic and links. Read by `pulldown-cmark`; tables and raw HTML show as text.

use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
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

/// Spans of one block being read, and the inline marks open around the next run.
#[derive(Default)]
struct Reader {
    blocks: Vec<Block>,
    spans: Vec<Span>,
    marks: Vec<Style>,
    /// Next number of each open list, outermost first; `None` for bullets.
    lists: Vec<Option<u64>>,
    /// The spans belong to a list item that has no block yet.
    item: bool,
    heading: bool,
}

impl Reader {
    fn push(&mut self, text: &str, style: Style) {
        match self.spans.last_mut() {
            Some(last) if last.style == style && style != Style::Code => last.text.push_str(text),
            _ => self.spans.push(Span::new(text, style)),
        }
    }

    /// Text in the look of the marks around it: a link wins over bold and italic.
    fn text(&mut self, text: &str) {
        let style = if self.marks.contains(&Style::Link) {
            Style::Link
        } else {
            self.marks.last().copied().unwrap_or(Style::Plain)
        };
        self.push(text, style);
    }

    /// End the block the spans belong to.
    fn flush(&mut self) {
        let spans = std::mem::take(&mut self.spans);
        let bullet = std::mem::take(&mut self.item) && self.lists.last() == Some(&None);
        if spans.is_empty() {
            return;
        }
        self.blocks.push(if self.heading {
            Block::Heading(spans)
        } else if bullet {
            Block::Bullet(spans)
        } else {
            Block::Paragraph(spans)
        });
    }
}

/// Parse Markdown source into blocks: `CommonMark`, raw HTML kept as text, nested lists flat.
pub fn parse_markdown(source: &str) -> Vec<Block> {
    let mut reader = Reader::default();
    let mut events = Parser::new(source);
    while let Some(event) = events.next() {
        match event {
            Event::Start(Tag::Paragraph) => {}
            Event::Start(Tag::Heading { .. }) => {
                reader.flush();
                reader.heading = true;
            }
            Event::End(TagEnd::Heading(_)) => {
                reader.flush();
                reader.heading = false;
            }
            Event::Start(Tag::List(start)) => {
                reader.flush();
                reader.lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                reader.lists.pop();
            }
            Event::Start(Tag::Item) => {
                reader.flush();
                reader.item = true;
                if let Some(Some(number)) = reader.lists.last_mut() {
                    let marker = format!("{number}. ");
                    *number = number.saturating_add(1);
                    reader.push(&marker, Style::Plain);
                }
            }
            Event::End(TagEnd::Paragraph | TagEnd::Item) => reader.flush(),
            Event::End(TagEnd::HtmlBlock) => {
                if let Some(last) = reader.spans.last_mut() {
                    last.text.truncate(last.text.trim_end().len());
                }
                reader.flush();
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                reader.flush();
                let language = match &kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split([' ', ',', '{']).next().unwrap_or("").to_owned()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                let mut code = String::new();
                for event in events.by_ref() {
                    match event {
                        Event::Text(text) => code.push_str(&text),
                        Event::End(TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                }
                reader.blocks.push(Block::Code {
                    language,
                    lines: code
                        .lines()
                        .map(|line| line.trim_end().to_owned())
                        .collect(),
                });
            }
            Event::Rule => {
                reader.flush();
                reader.blocks.push(Block::Rule);
            }
            Event::Start(Tag::Emphasis) => reader.marks.push(Style::Italic),
            Event::Start(Tag::Strong) => reader.marks.push(Style::Bold),
            Event::Start(Tag::Link { .. }) => reader.marks.push(Style::Link),
            Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Link) => {
                reader.marks.pop();
            }
            // Code keeps its look inside a link or emphasis.
            Event::Code(code) => reader.push(&code, Style::Code),
            Event::Text(text) | Event::InlineHtml(text) => reader.text(&text),
            Event::Html(html) => reader.text(&html.replace('\n', " ")),
            Event::SoftBreak | Event::HardBreak => reader.text(" "),
            _ => {}
        }
    }
    reader.flush();
    reader.blocks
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

    /// The runs of a one-paragraph document.
    fn inline(line: &str) -> Vec<Span> {
        match parse_markdown(line).into_iter().next() {
            Some(Block::Paragraph(spans)) => spans,
            other => panic!("not a paragraph: {other:?}"),
        }
    }

    #[test]
    fn inline_marks_become_styled_runs_and_stray_marks_stay() {
        assert_eq!(
            inline("a `b c` **d** *e* [f](http://x) \\_g_ snake_case 2 * 3"),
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
            inline("[`Option`](https://doc/x)"),
            vec![s("Option", Style::Code)]
        );
        assert_eq!(
            inline("unclosed `tick and **bold"),
            vec![s("unclosed `tick and **bold", Style::Plain)]
        );
    }

    #[test]
    fn documents_split_into_code_headings_bullets_rules_and_paragraphs() {
        let blocks = parse_markdown(
            "```rust\nfn x()\n```\n\n---\n\n# Title\nfirst line\nsecond line\n\n- one\n- two `x`\n\nafter\n\n    indented\n    code\n~~~\ntilde\n~~~",
        );
        assert_eq!(blocks.len(), 9, "{blocks:?}");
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
        // Unindented, so it ends the list; the indented code after it is not the item's text.
        assert_eq!(blocks[6], Block::Paragraph(vec![s("after", Style::Plain)]));
        assert_eq!(
            blocks[7],
            Block::Code {
                language: String::new(),
                lines: vec!["indented".into(), "code".into()]
            }
        );
        assert_eq!(
            blocks[8],
            Block::Code {
                language: String::new(),
                lines: vec!["tilde".into()]
            }
        );
    }

    #[test]
    fn fences_and_nested_lists_follow_commonmark() {
        let code = |language: &str, lines: &[&str]| Block::Code {
            language: language.into(),
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
        };
        assert_eq!(
            parse_markdown("````md\n```rust\n```\n````\n~~~\n```\n~~~"),
            vec![code("md", &["```rust", "```"]), code("", &["```"])]
        );
        let bullet = |text: &str| Block::Bullet(vec![s(text, Style::Plain)]);
        assert_eq!(
            parse_markdown("- a\n  - b\n- c\n\n2. d"),
            vec![
                bullet("a"),
                bullet("b"),
                bullet("c"),
                Block::Paragraph(vec![s("2. d", Style::Plain)]),
            ]
        );
        assert_eq!(
            plain_text(&parse_markdown("a <b>x</b>\n\n<div>\ny\n</div>")),
            "a <b>x</b>\n<div> y </div>"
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
