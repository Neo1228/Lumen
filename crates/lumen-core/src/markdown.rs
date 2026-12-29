//! Small markdown subset for the Lumen transcript: headings, paragraphs,
//! bullets, quotes, pipe tables, fenced code blocks, and inline bold/italic/code spans.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    Bullets(Vec<String>),
    /// `1. one` / `2) two` items; `start` is the first item's number.
    Ordered {
        start: usize,
        items: Vec<String>,
    },
    Quote(String),
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Code {
        lang: String,
        source: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub mono: bool,
    pub bold: bool,
    pub italic: bool,
    /// Target of a `[label](target)` link this run belongs to.
    pub link: Option<String>,
}

/// Split a leading `---` ... `---` (or `...`) YAML block off `text`: the block's inner lines and
/// the rest. `None` when the document does not start with a closed front-matter block.
pub fn split_front_matter(text: &str) -> Option<(&str, &str)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let rest = text.strip_prefix("---")?;
    let rest = rest
        .strip_prefix("\r\n")
        .or_else(|| rest.strip_prefix('\n'))?;
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim_end();
        if trimmed == "---" || trimmed == "..." {
            let inner = rest[..offset].trim_end_matches(['\r', '\n']);
            return Some((inner, &rest[offset + line.len()..]));
        }
        offset += line.len();
    }
    None
}

pub fn parse_blocks(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim_end();
        if let Some(rest) = trimmed.strip_prefix("```") {
            let lang = rest.trim().to_owned();
            let mut source = String::new();
            for code_line in lines.by_ref() {
                if code_line.trim_start().starts_with("```") {
                    break;
                }
                if !source.is_empty() {
                    source.push('\n');
                }
                source.push_str(code_line);
            }
            blocks.push(Block::Code { lang, source });
            continue;
        }
        if trimmed.trim().is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            let hashes = trimmed.chars().take_while(|ch| *ch == '#').count();
            let rest = &trimmed[hashes..];
            let text = rest.trim();
            // CommonMark ATX headings: 1-6 hashes followed by whitespace, so `#tag` and
            // `####### seven` stay paragraphs.
            if hashes <= 6 && !text.is_empty() && rest.starts_with(char::is_whitespace) {
                blocks.push(Block::Heading {
                    level: hashes as u8,
                    text: text.to_owned(),
                });
                continue;
            }
        }
        if let Some(quote) = trimmed.strip_prefix('>') {
            let mut text = quote.trim_start().to_owned();
            while let Some(next) = lines.peek() {
                let next_trimmed = next.trim_end();
                if let Some(more) = next_trimmed.strip_prefix('>') {
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(more.trim_start());
                    lines.next();
                } else {
                    break;
                }
            }
            blocks.push(Block::Quote(text));
            continue;
        }
        if trimmed.contains('|')
            && let Some(next) = lines.peek()
            && is_table_separator(next)
        {
            let headers = split_table_row(trimmed);
            lines.next();
            let mut rows = Vec::new();
            while let Some(next_row) = lines.peek() {
                let row_trimmed = next_row.trim_end();
                if row_trimmed.trim().is_empty() || !row_trimmed.contains('|') {
                    break;
                }
                rows.push(split_table_row(row_trimmed));
                lines.next();
            }
            blocks.push(Block::Table { headers, rows });
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let mut items = vec![item.trim().to_owned()];
            while let Some(next) = lines.peek() {
                if let Some(more) = next
                    .trim_end()
                    .strip_prefix("- ")
                    .or_else(|| next.trim_end().strip_prefix("* "))
                {
                    items.push(more.trim().to_owned());
                    lines.next();
                } else {
                    break;
                }
            }
            blocks.push(Block::Bullets(items));
            continue;
        }
        if let Some((start, item)) = ordered_item(trimmed) {
            let mut items = vec![item.to_owned()];
            while let Some(next) = lines.peek() {
                if let Some((_, more)) = ordered_item(next.trim_end()) {
                    items.push(more.to_owned());
                    lines.next();
                } else {
                    break;
                }
            }
            blocks.push(Block::Ordered { start, items });
            continue;
        }
        let mut paragraph = trimmed.trim().to_owned();
        while let Some(next) = lines.peek() {
            let next_trimmed = next.trim_end();
            let starts_table = next_trimmed.contains('|') && {
                let mut look = lines.clone();
                look.next();
                look.next().is_some_and(is_table_separator)
            };
            if next_trimmed.trim().is_empty()
                || starts_table
                || next_trimmed.starts_with("```")
                || next_trimmed.trim_start().starts_with('#')
                || next_trimmed.trim_start().starts_with("- ")
                || next_trimmed.trim_start().starts_with("* ")
                || next_trimmed.trim_start().starts_with('>')
                || ordered_item(next_trimmed).is_some()
            {
                break;
            }
            paragraph.push(' ');
            paragraph.push_str(next_trimmed.trim());
            lines.next();
        }
        blocks.push(Block::Paragraph(paragraph));
    }
    for block in &mut blocks {
        reveal_code_spans(block);
    }
    blocks
}

/// Show hidden characters inside inline code, so a command quoted in a sentence reads as it runs.
/// The sentence around it is left as written. Fenced blocks are revealed where they are drawn,
/// which keeps their copy button exact.
fn reveal_code_spans(block: &mut Block) {
    let reveal = |line: &mut String| {
        if !line.contains('`') || !crate::visible::has_hidden(line) {
            return;
        }
        let parts: Vec<&str> = line.split('`').collect();
        let mut out = String::with_capacity(line.len());
        for (index, part) in parts.iter().enumerate() {
            if index > 0 {
                out.push('`');
            }
            // Odd parts sit between two backticks; a trailing odd part has no closing one.
            if index % 2 == 1 && index + 1 < parts.len() {
                out.push_str(&crate::visible::reveal(part));
            } else {
                out.push_str(part);
            }
        }
        *line = out;
    };
    match block {
        Block::Heading { text, .. } => reveal(text),
        Block::Paragraph(text) | Block::Quote(text) => reveal(text),
        Block::Bullets(items) | Block::Ordered { items, .. } => items.iter_mut().for_each(reveal),
        Block::Table { headers, rows } => headers
            .iter_mut()
            .chain(rows.iter_mut().flatten())
            .for_each(reveal),
        Block::Code { .. } => {}
    }
}

/// `12. text` or `12) text`: the number and the item text.
fn ordered_item(line: &str) -> Option<(usize, &str)> {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let rest = line[digits..]
        .strip_prefix(". ")
        .or_else(|| line[digits..].strip_prefix(") "))?;
    let item = rest.trim();
    if item.is_empty() {
        return None;
    }
    Some((line[..digits].parse().ok()?, item))
}

fn split_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim().trim_matches('|');
    trimmed
        .split('|')
        .map(|cell| cell.trim().to_owned())
        .collect()
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('-') || !trimmed.contains('|') {
        return false;
    }
    let cells = split_table_row(trimmed);
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let cell = cell.trim();
            !cell.is_empty()
                && cell
                    .chars()
                    .all(|ch| ch == '-' || ch == ':' || ch.is_whitespace())
        })
}

/// One scanned unit of an inline line: a literal char or a `*`/`_` delimiter run.
enum Inline {
    Ch {
        ch: char,
        mono: bool,
        link: u16,
    },
    Delim {
        ch: char,
        /// Run length as written (rule of 3).
        orig: usize,
        /// Delimiter chars not consumed by an emphasis match; they print literally.
        left: usize,
        can_open: bool,
        can_close: bool,
        link: u16,
    },
}

/// `[label](target)` starting at `chars[at]` (a `[`): the index of the closing `]` and `)` and the
/// target. The label may hold code spans but no nested `[`; the target has no whitespace.
pub fn link_at(chars: &[char], at: usize) -> Option<(usize, usize, String)> {
    link_from(chars, at, &mut 0)
}

/// [`link_at`] within one left-to-right scan of a line. `stop` keeps where the last target search
/// ended, so many unclosed `[a](` do not each read the rest of the line. Start it at 0 and pass
/// increasing `at` values.
pub fn link_from(chars: &[char], at: usize, stop: &mut usize) -> Option<(usize, usize, String)> {
    if at > 0 && chars[at - 1].is_alphanumeric() {
        return None;
    }
    let mut index = at + 1;
    let mut mono = false;
    while let Some(&ch) = chars.get(index) {
        match ch {
            '`' => mono = !mono,
            '[' if !mono => return None,
            ']' if !mono => break,
            _ => {}
        }
        index += 1;
    }
    let close = index;
    if close == at + 1 || chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let from = close + 2;
    if *stop < from {
        *stop = chars[from..]
            .iter()
            .position(|&ch| ch == ')' || ch.is_whitespace())
            .map_or(chars.len(), |found| from + found);
    }
    let end = *stop;
    if end == from || chars.get(end) != Some(&')') {
        return None;
    }
    Some((close, end, chars[from..end].iter().collect()))
}

fn is_punct(ch: char) -> bool {
    ch.is_ascii_punctuation() || (!ch.is_alphanumeric() && !ch.is_whitespace())
}

/// Inline spans: backtick code, `**bold**`, `*italic*`, `_italic_` (CommonMark flanking rules, so
/// `snake_case_name` and `2 * 3 * 4` stay literal; `***both***` is bold and italic).
pub fn inline_spans(line: &str) -> Vec<Span> {
    // Without a code, emphasis or link marker the line is one run, as written.
    if !line.contains(['`', '*', '_', '[']) {
        let run = (!line.is_empty()).then(|| Span {
            text: line.to_owned(),
            mono: false,
            bold: false,
            italic: false,
            link: None,
        });
        return run.into_iter().collect();
    }
    let chars: Vec<char> = line.chars().collect();
    let mut nodes: Vec<Inline> = Vec::with_capacity(chars.len());
    let mut mono = false;
    let mut index = 0usize;
    let mut targets: Vec<String> = Vec::new();
    // Link in force: its target index (1-based), where its label ends and where the whole link ends.
    let mut link = 0u16;
    let (mut label_end, mut link_end) = (0usize, 0usize);
    let mut target_stop = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if link > 0 && index == label_end {
            index = link_end + 1;
            link = 0;
            continue;
        }
        if ch == '`' {
            mono = !mono;
            index += 1;
            continue;
        }
        if !mono
            && link == 0
            && ch == '['
            && targets.len() < usize::from(u16::MAX)
            && let Some((close, end, target)) = link_from(&chars, index, &mut target_stop)
        {
            targets.push(target);
            link = targets.len() as u16;
            (label_end, link_end) = (close, end);
            index += 1;
            continue;
        }
        if mono || (ch != '*' && ch != '_') {
            nodes.push(Inline::Ch { ch, mono, link });
            index += 1;
            continue;
        }
        let mut end = index;
        while chars.get(end) == Some(&ch) {
            end += 1;
        }
        let before = if index == 0 {
            None
        } else {
            chars.get(index - 1).copied()
        };
        let after = chars.get(end).copied();
        let before_ws = before.is_none_or(char::is_whitespace);
        let after_ws = after.is_none_or(char::is_whitespace);
        let before_punct = before.is_some_and(is_punct);
        let after_punct = after.is_some_and(is_punct);
        let left = !after_ws && (!after_punct || before_ws || before_punct);
        let right = !before_ws && (!before_punct || after_ws || after_punct);
        let (can_open, can_close) = if ch == '*' {
            (left, right)
        } else {
            (
                left && (!right || before_punct),
                right && (!left || after_punct),
            )
        };
        nodes.push(Inline::Delim {
            ch,
            orig: end - index,
            left: end - index,
            can_open,
            can_close,
            link,
        });
        index = end;
    }
    let emphasis = resolve_emphasis(&mut nodes);
    collect_spans(&nodes, &targets, &emphasis)
}

/// Match the delimiter runs. Returns, for each node, one past the last node that the bold
/// (`[0]`) and italic (`[1]`) matches beginning there cover; empty when nothing matched. Ranges,
/// and a stack of openers, keep a line of any shape linear.
fn resolve_emphasis(nodes: &mut [Inline]) -> Vec<[usize; 2]> {
    let mut emphasis = Vec::new();
    // The earlier runs that can still open, `*` and `_` apart.
    let mut openers: [Vec<usize>; 2] = Default::default();
    // For each kind of closer (marker, whether it also opens, length modulo 3): how many of the
    // oldest openers the rule of 3 already refused, which it will do again.
    let mut floors = [[[0usize; 3]; 2]; 2];
    for closer in 0..nodes.len() {
        let Inline::Delim { ch: run, .. } = nodes[closer] else {
            continue;
        };
        let slot = usize::from(run == '_');
        while let Inline::Delim {
            orig: c_orig,
            left: c_left,
            can_open: c_open,
            can_close: true,
            ..
        } = nodes[closer]
        {
            if c_left == 0 {
                break;
            }
            let floor = &mut floors[slot][usize::from(c_open)][c_orig % 3];
            let found = openers[slot][*floor..].iter().rev().copied().find(|&at| {
                matches!(
                    nodes[at],
                    Inline::Delim { orig, can_close, .. }
                        if !((can_close || c_open)
                            && (orig + c_orig) % 3 == 0
                            && !(orig % 3 == 0 && c_orig % 3 == 0))
                )
            });
            let Some(opener) = found else {
                *floor = openers[slot].len();
                break;
            };
            let o_left = match nodes[opener] {
                Inline::Delim { left, .. } => left,
                Inline::Ch { .. } => break,
            };
            let strong = o_left >= 2 && c_left >= 2;
            let used = if strong { 2 } else { 1 };
            if let Inline::Delim { left, .. } = &mut nodes[opener] {
                *left -= used;
            }
            if let Inline::Delim { left, .. } = &mut nodes[closer] {
                *left -= used;
            }
            if emphasis.is_empty() {
                emphasis.resize(nodes.len(), [0; 2]);
            }
            let until = &mut emphasis[opener + 1][usize::from(!strong)];
            *until = closer.max(*until);
            // Runs between the two cannot pair with anything outside the match.
            for stack in &mut openers {
                while stack.last().is_some_and(|&at| at > opener) {
                    stack.pop();
                }
            }
            // A used-up opener is the newest one left.
            if o_left == used {
                openers[slot].pop();
            }
            for (stack, floors) in openers.iter().zip(&mut floors) {
                for floor in floors.iter_mut().flatten() {
                    *floor = stack.len().min(*floor);
                }
            }
        }
        if matches!(
            nodes[closer],
            Inline::Delim { can_open: true, left, .. } if left > 0
        ) {
            openers[slot].push(closer);
        }
    }
    emphasis
}

fn collect_spans(nodes: &[Inline], targets: &[String], emphasis: &[[usize; 2]]) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    // Of the last span: one index compare instead of reading a long target for every char.
    let mut last_link = 0u16;
    let mut push = |text: &str, mono: bool, bold: bool, italic: bool, link: u16| {
        if text.is_empty() {
            return;
        }
        let target = usize::from(link)
            .checked_sub(1)
            .and_then(|at| targets.get(at));
        if let Some(last) = spans.last_mut()
            && last.mono == mono
            && last.bold == bold
            && last.italic == italic
            && (link == last_link || last.link.as_ref() == target)
        {
            last.text.push_str(text);
        } else {
            spans.push(Span {
                text: text.to_owned(),
                mono,
                bold,
                italic,
                link: target.cloned(),
            });
        }
        last_link = link;
    };
    let mut utf8 = [0u8; 4];
    let mut until = [0usize; 2];
    for (index, node) in nodes.iter().enumerate() {
        if let Some(starting) = emphasis.get(index) {
            until = [until[0].max(starting[0]), until[1].max(starting[1])];
        }
        let (bold, italic) = (index < until[0], index < until[1]);
        match node {
            Inline::Ch { ch, mono, link } => {
                push(ch.encode_utf8(&mut utf8), *mono, bold, italic, *link);
            }
            Inline::Delim { ch, left, link, .. } => {
                push(&ch.to_string().repeat(*left), false, bold, italic, *link);
            }
        }
    }
    spans
}

/// What a line of inline markdown looks like once drawn: span texts without the markers.
pub fn inline_plain(line: &str) -> String {
    inline_spans(line)
        .into_iter()
        .map(|span| span.text)
        .collect()
}

/// Text of one block as shown and copied: inline markers removed, bullet items and table rows on
/// their own lines (table cells tab-separated), code as drawn (hidden characters shown).
pub fn block_plain(block: &Block) -> String {
    match block {
        Block::Heading { text, .. } | Block::Paragraph(text) | Block::Quote(text) => {
            inline_plain(text)
        }
        Block::Bullets(items) | Block::Ordered { items, .. } => items
            .iter()
            .map(|item| inline_plain(item))
            .collect::<Vec<_>>()
            .join("\n"),
        Block::Table { headers, rows } => std::iter::once(headers)
            .chain(rows.iter())
            .map(|row| {
                row.iter()
                    .map(|cell| inline_plain(cell))
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Block::Code { source, .. } => crate::visible::reveal(source).into_owned(),
    }
}

/// Plain text of a whole message (blocks joined by a blank line) and the char offset where each
/// block starts in it. Text selection addresses a message by char offsets into this string.
pub fn plain_message(blocks: &[Block]) -> (String, Vec<usize>) {
    let mut text = String::new();
    let mut starts = Vec::with_capacity(blocks.len());
    let mut chars = 0usize;
    for (index, block) in blocks.iter().enumerate() {
        if index > 0 {
            text.push_str("\n\n");
            chars += 2;
        }
        starts.push(chars);
        let plain = block_plain(block);
        chars += plain.chars().count();
        text.push_str(&plain);
    }
    (text, starts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_is_split_only_when_closed_at_the_top() {
        let cases = [
            ("---\ntitle: a\n---\n# Hi\n", Some(("title: a", "# Hi\n"))),
            ("---\r\ntitle: a\r\n---\r\nbody", Some(("title: a", "body"))),
            ("---\n---\nbody", Some(("", "body"))),
            ("---\ntitle: a\n...\nbody", Some(("title: a", "body"))),
            ("---\ntitle: a\nno end", None),
            ("# Title\n---\nx\n---\n", None),
            ("----\nx\n---\n", None),
        ];
        for (text, want) in cases {
            assert_eq!(split_front_matter(text), want, "{text:?}");
        }
    }

    #[test]
    fn adversarial_inline_lines_stay_linear() {
        let n = 100_000;
        let started = std::time::Instant::now();
        // Each of these reread the line, or a long target, once per marker.
        for line in [
            "[a](".repeat(n),
            "a* ".repeat(n),
            format!("{}x{}", "*a ".repeat(n), " b*".repeat(n)),
            format!("{}{}", "*a ".repeat(n), "a**a ".repeat(n)),
            format!("{}{}", "_a ".repeat(n), "b* ".repeat(n)),
            format!("[{}]({})", "x".repeat(n), "y".repeat(n)),
        ] {
            assert!(!inline_spans(&line).is_empty());
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(60),
            "took {:?}",
            started.elapsed()
        );
        let nested = inline_spans("*a *b c* d* [e](f) [g](h [i](");
        let text: String = nested.iter().map(|span| span.text.as_str()).collect();
        assert_eq!(text, "a b c d e [g](h [i](");
    }

    #[test]
    fn ordered_lists_parse_with_their_start_number() {
        assert_eq!(
            parse_blocks("1. one\n2. two\n\n3) three"),
            vec![
                Block::Ordered {
                    start: 1,
                    items: vec!["one".into(), "two".into()]
                },
                Block::Ordered {
                    start: 3,
                    items: vec!["three".into()]
                },
            ]
        );
        assert_eq!(
            parse_blocks("intro\n7. seven"),
            vec![
                Block::Paragraph("intro".into()),
                Block::Ordered {
                    start: 7,
                    items: vec!["seven".into()]
                },
            ]
        );
        // A year or version is not a list item.
        assert_eq!(
            parse_blocks("2024 was long"),
            vec![Block::Paragraph("2024 was long".into())]
        );
    }

    #[test]
    fn links_become_labelled_spans_with_a_target() {
        let spans = inline_spans("see [the notes](https://docs.invalid/a) now");
        let texts: Vec<_> = spans
            .iter()
            .map(|s| (s.text.as_str(), s.link.as_deref()))
            .collect();
        assert_eq!(
            texts,
            [
                ("see ", None),
                ("the notes", Some("https://docs.invalid/a")),
                (" now", None)
            ]
        );
        let code = inline_spans("[`Cargo.toml`](Cargo.toml:3)");
        assert!(code[0].mono && code[0].text == "Cargo.toml");
        let bold = inline_spans("[**go**](src/a.rs)");
        assert!(bold[0].bold && bold[0].link.as_deref() == Some("src/a.rs"));
    }

    #[test]
    fn brackets_that_are_not_links_stay_literal() {
        for text in [
            "a[0](b)",
            "[x] (y)",
            "[](u)",
            "[x]()",
            "[a [b]](u)",
            "[x](a b)",
            "[open",
        ] {
            let joined = inline_plain(text);
            assert_eq!(joined, text, "{text}");
            assert!(
                inline_spans(text).iter().all(|s| s.link.is_none()),
                "{text}"
            );
        }
    }

    fn plain(text: &str) -> Vec<(String, bool, bool, bool)> {
        inline_spans(text)
            .into_iter()
            .map(|s| (s.text, s.mono, s.bold, s.italic))
            .collect()
    }

    #[test]
    fn underscore_and_star_italics() {
        assert_eq!(plain("_Stopped_"), [("Stopped".into(), false, false, true)]);
        assert_eq!(
            plain("a *b* c"),
            [
                ("a ".into(), false, false, false),
                ("b".into(), false, false, true),
                (" c".into(), false, false, false)
            ]
        );
    }

    #[test]
    fn nested_and_code_emphasis() {
        assert_eq!(plain("***both***"), [("both".into(), false, true, true)]);
        assert_eq!(
            plain("**a _b_ c**"),
            [
                ("a ".into(), false, true, false),
                ("b".into(), false, true, true),
                (" c".into(), false, true, false)
            ]
        );
        assert_eq!(
            plain("`a_b_` _x_"),
            [
                ("a_b_".into(), true, false, false),
                (" ".into(), false, false, false),
                ("x".into(), false, false, true)
            ]
        );
    }

    #[test]
    fn parses_quotes_and_tables() {
        let blocks = parse_blocks(
            "> quoted **text**\n\n| Name | Value |\n| --- | ---: |\n| a | 1 |\n| b | 2 |\n",
        );
        assert!(matches!(&blocks[0], Block::Quote(text) if text == "quoted **text**"));
        assert!(
            matches!(&blocks[1], Block::Table { headers, rows } if headers.len() == 2 && rows.len() == 2)
        );
    }

    #[test]
    fn randomized_markdown_never_panics_and_stays_fast() {
        let alphabet: Vec<char> = "#`*_-+>|.:[]() 1\n\t~é日本語\\".chars().collect();
        let mut state = 0x0bad_5eed_1234_9876_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let started = std::time::Instant::now();
        for _ in 0..1_500 {
            let len = (next() % 180) as usize;
            let input: String = (0..len)
                .map(|_| alphabet[(next() as usize) % alphabet.len()])
                .collect();
            let blocks = parse_blocks(&input);
            let (_text, starts) = plain_message(&blocks);
            assert_eq!(starts.len(), blocks.len());
            let _ = inline_spans(&input);
            let _ = inline_plain(&input);
        }
        // Emphatic delimiter runs with no opener stay bounded.
        let adversarial = "a* ".repeat(500);
        let _ = inline_spans(&adversarial);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "markdown parser took {:?}",
            started.elapsed()
        );
    }
}
