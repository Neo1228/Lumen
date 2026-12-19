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
    blocks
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
        bold: u16,
        italic: u16,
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
        bold: u16,
        italic: u16,
        link: u16,
    },
}

/// `[label](target)` starting at `chars[at]` (a `[`): the index of the closing `]` and `)` and the
/// target. The label may hold code spans but no nested `[`; the target has no whitespace.
pub fn link_at(chars: &[char], at: usize) -> Option<(usize, usize, String)> {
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
    let end = chars[close + 2..].iter().position(|&ch| ch == ')')? + close + 2;
    let target: String = chars[close + 2..end].iter().collect();
    if target.is_empty() || target.contains(char::is_whitespace) {
        return None;
    }
    Some((close, end, target))
}

fn is_punct(ch: char) -> bool {
    ch.is_ascii_punctuation() || (!ch.is_alphanumeric() && !ch.is_whitespace())
}

/// Inline spans: backtick code, `**bold**`, `*italic*`, `_italic_` (CommonMark flanking rules, so
/// `snake_case_name` and `2 * 3 * 4` stay literal; `***both***` is bold and italic).
pub fn inline_spans(line: &str) -> Vec<Span> {
    let chars: Vec<char> = line.chars().collect();
    let mut nodes: Vec<Inline> = Vec::with_capacity(chars.len());
    let mut mono = false;
    let mut index = 0usize;
    let mut targets: Vec<String> = Vec::new();
    // Link in force: its target index (1-based), where its label ends and where the whole link ends.
    let mut link = 0u16;
    let (mut label_end, mut link_end) = (0usize, 0usize);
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
            && let Some((close, end, target)) = link_at(&chars, index)
        {
            targets.push(target);
            link = targets.len() as u16;
            (label_end, link_end) = (close, end);
            index += 1;
            continue;
        }
        if mono || (ch != '*' && ch != '_') {
            nodes.push(Inline::Ch {
                ch,
                mono,
                bold: 0,
                italic: 0,
                link,
            });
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
            bold: 0,
            italic: 0,
            link,
        });
        index = end;
    }
    resolve_emphasis(&mut nodes);
    collect_spans(&nodes, &targets)
}

fn resolve_emphasis(nodes: &mut [Inline]) {
    for closer in 0..nodes.len() {
        while let Inline::Delim {
            ch: c_ch,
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
            let found = (0..closer).rev().find(|&at| {
                matches!(
                    nodes[at],
                    Inline::Delim { ch, orig, left, can_open: true, can_close, .. }
                        if ch == c_ch
                            && left > 0
                            && !((can_close || c_open)
                                && (orig + c_orig) % 3 == 0
                                && !(orig % 3 == 0 && c_orig % 3 == 0))
                )
            });
            let Some(opener) = found else { break };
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
            for node in &mut nodes[opener + 1..closer] {
                match node {
                    Inline::Ch { bold, italic, .. } | Inline::Delim { bold, italic, .. } => {
                        if strong {
                            *bold += 1;
                        } else {
                            *italic += 1;
                        }
                    }
                }
                // Delimiters trapped inside a match cannot pair with anything outside it.
                if let Inline::Delim {
                    can_open,
                    can_close,
                    ..
                } = node
                {
                    *can_open = false;
                    *can_close = false;
                }
            }
        }
    }
}

fn collect_spans(nodes: &[Inline], targets: &[String]) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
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
            && last.link.as_ref() == target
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
    };
    let mut utf8 = [0u8; 4];
    for node in nodes {
        match node {
            Inline::Ch {
                ch,
                mono,
                bold,
                italic,
                link,
            } => push(
                ch.encode_utf8(&mut utf8),
                *mono,
                *bold > 0,
                *italic > 0,
                *link,
            ),
            Inline::Delim {
                ch,
                left,
                bold,
                italic,
                link,
                ..
            } => push(
                &ch.to_string().repeat(*left),
                false,
                *bold > 0,
                *italic > 0,
                *link,
            ),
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
/// their own lines (table cells tab-separated), code verbatim.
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
        Block::Code { source, .. } => source.clone(),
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

pub fn wrap_text(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(1);
    let mut lines = Vec::new();
    for logical in text.lines() {
        if logical.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in logical.split_whitespace() {
            if current.chars().count() + word.chars().count() + 1 > limit && !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if word.chars().count() > limit {
                let mut chunk = String::new();
                for ch in word.chars() {
                    if chunk.chars().count() >= limit {
                        lines.push(std::mem::take(&mut chunk));
                    }
                    chunk.push(ch);
                }
                current = chunk;
            } else {
                if !current.is_empty() {
                    current.push(' ');
                }
                current.push_str(word);
            }
        }
        if !current.is_empty() || logical.trim().is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn heading_levels_follow_the_hash_count() {
        let blocks = parse_blocks("# One\n\n## Two\n\n### Three\n\n#tag\n\n####### Seven");
        let got: Vec<(u8, &str)> = blocks
            .iter()
            .filter_map(|block| match block {
                Block::Heading { level, text } => Some((*level, text.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(got, [(1, "One"), (2, "Two"), (3, "Three")]);
    }

    #[test]
    fn parses_heading_bullets_and_code() {
        let blocks = parse_blocks(
            "intro\n\n## Fix\n\n- one `code`\n- **two**\n\n```ts\nconst x = 1;\n```\n",
        );
        assert_eq!(blocks.len(), 4);
        assert!(matches!(blocks[0], Block::Paragraph(_)));
        assert!(matches!(blocks[1], Block::Heading { level: 2, .. }));
        assert!(matches!(&blocks[2], Block::Bullets(items) if items.len() == 2));
        assert!(matches!(&blocks[3], Block::Code { lang, .. } if lang == "ts"));
    }

    #[test]
    fn inline_spans_keep_code_and_bold() {
        let spans = inline_spans("use `stream.ts` and **25 seconds**");
        assert!(spans.iter().any(|s| s.mono && s.text == "stream.ts"));
        assert!(spans.iter().any(|s| s.bold && s.text == "25 seconds"));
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
    fn snake_case_and_spaced_stars_stay_literal() {
        assert_eq!(
            plain("snake_case_word"),
            [("snake_case_word".into(), false, false, false)]
        );
        assert_eq!(
            plain("2 * 3 * 4"),
            [("2 * 3 * 4".into(), false, false, false)]
        );
        assert_eq!(
            plain("_unclosed"),
            [("_unclosed".into(), false, false, false)]
        );
        assert_eq!(
            plain("__init__ x"),
            [
                ("init".into(), false, true, false),
                (" x".into(), false, false, false)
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
    fn plain_message_joins_blocks_and_reports_block_starts() {
        let blocks =
            parse_blocks("# Title\n\nsome **bold** and _it_\n\n- a\n- `b`\n\n```\ncode\n```");
        let (text, starts) = plain_message(&blocks);
        assert_eq!(text, "Title\n\nsome bold and it\n\na\nb\n\ncode");
        assert_eq!(starts, [0, 7, 25, 30]);
        for (block, start) in blocks.iter().zip(&starts) {
            let plain = block_plain(block);
            let at: String = text
                .chars()
                .skip(*start)
                .take(plain.chars().count())
                .collect();
            assert_eq!(at, plain);
        }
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
    fn table_starts_directly_after_paragraph_without_blank_line() {
        let blocks = parse_blocks("intro text\n| A | B |\n| --- | --- |\n| 1 | 2 |\n");
        assert!(matches!(&blocks[0], Block::Paragraph(text) if text == "intro text"));
        assert!(
            matches!(&blocks[1], Block::Table { headers, rows } if headers.len() == 2 && rows.len() == 1)
        );
    }

    #[test]
    fn wraps_long_text() {
        let lines = wrap_text("a b c d e f g", 5);
        assert!(lines.len() >= 2);
        assert!(lines.iter().all(|l| l.chars().count() <= 5));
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
            for line in input.lines().take(4) {
                let wrapped = wrap_text(line, 1 + (next() % 12) as usize);
                assert!(!wrapped.is_empty());
            }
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
