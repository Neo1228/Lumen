//! Markdown for the Lumen transcript: `CommonMark` blocks and pipe tables (`pulldown-cmark`),
//! and inline bold, italic, code and link spans ([`inline_spans`]). Raw HTML stays text.

use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{
    CodeBlockKind, DefaultBrokenLinkCallback, Event, OffsetIter, Options, Parser, Tag, TagEnd,
};

/// One line of a list: how deep it sits and how it is marked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    /// 0 for the outermost list.
    pub depth: u8,
    /// The number of an ordered item; `None` for a bullet.
    pub number: Option<usize>,
    /// Inline markdown.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    /// A list with the lists nested in it, in reading order.
    List(Vec<ListItem>),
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
    let text = normalize_newlines(text);
    let source = with_list_breaks(&text).0;
    let mut reader = BlockReader::new(&source);
    reader.read();
    let mut blocks = reader.blocks;
    for block in &mut blocks {
        reveal_code_spans(block);
    }
    blocks
}

/// Bytes at the start of a growing text whose blocks no later text can change.
///
/// `CommonMark` never reopens a block once another has started after it, and it rewrites only
/// the last open one (a table or setext underline). So everything before the last top-level
/// block of the complete lines is settled. A partial last line is not looked at: `-` may
/// still turn out to be `-x`, which continues the paragraph above.
#[must_use]
pub fn closed_bytes(text: &str) -> usize {
    let Some(end) = text.rfind('\n') else {
        return 0;
    };
    let (source, added) = with_list_breaks(&text[..=end]);
    let mut depth = 0usize;
    let mut last = 0;
    for (event, range) in Parser::new_ext(&source, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(_) => {
                if depth == 0 {
                    last = range.start;
                }
                depth += 1;
            }
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Rule if depth == 0 => last = range.start,
            _ => {}
        }
    }
    let line = source[..last].rfind('\n').map_or(0, |at| at + 1);
    line - added.partition_point(|&at| at < line)
}

fn normalize_newlines(text: &str) -> Cow<'_, str> {
    if text.contains("\r\n") {
        Cow::Owned(text.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// `CommonMark` lets only a list starting at 1 interrupt a paragraph; replies start one at any
/// number right under its introduction. A blank line goes in front of such a line. Returns the
/// text to parse and where in it the added line breaks are.
fn with_list_breaks(text: &str) -> (Cow<'_, str>, Vec<usize>) {
    let may_break = text
        .lines()
        .skip(1)
        .any(|line| ordered_item(line.trim()).is_some_and(|(start, _)| start != 1));
    if !may_break {
        return (Cow::Borrowed(text), Vec::new());
    }
    let mut source = Cow::Borrowed(text);
    let mut added: Vec<usize> = Vec::new();
    // A new list changes what the lines after it are, so read again until nothing moves: the
    // result is then the same for a text and for a tail of it that starts at a block.
    loop {
        let mut breaks = Vec::new();
        let mut reader = BlockReader::new(&source);
        reader.breaks = Some(&mut breaks);
        reader.read();
        if breaks.is_empty() {
            return (source, added);
        }
        let mut out = String::with_capacity(source.len() + breaks.len());
        let mut copied = 0;
        for (before, &at) in breaks.iter().enumerate() {
            out.push_str(&source[copied..at]);
            out.push('\n');
            copied = at;
            for moved in added.iter_mut().filter(|old| **old >= at + before) {
                *moved += 1;
            }
            added.push(at + before);
        }
        added.sort_unstable();
        out.push_str(&source[copied..]);
        source = Cow::Owned(out);
    }
}

/// The lines of a block's source, trimmed and joined by spaces.
fn joined(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(line);
    }
    out
}

/// Turns parser events into [`Block`]s whose texts are slices of the source.
struct BlockReader<'a, 'b> {
    source: &'a str,
    events: OffsetIter<'a, DefaultBrokenLinkCallback>,
    blocks: Vec<Block>,
    /// Items of the list being read that no block holds yet.
    items: Vec<ListItem>,
    /// Next number of each open list, outermost first; `None` for bullets.
    lists: Vec<Option<u64>>,
    /// Inline source of a tight item that is not in it yet.
    inline: Option<Range<usize>>,
    /// Source bytes up to here belong to a block.
    covered: usize,
    /// Where to note the line starts that need a blank line before them.
    breaks: Option<&'b mut Vec<usize>>,
}

impl<'a> BlockReader<'a, '_> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            events: Parser::new_ext(source, Options::ENABLE_TABLES).into_offset_iter(),
            blocks: Vec::new(),
            items: Vec::new(),
            lists: Vec::new(),
            inline: None,
            covered: 0,
            breaks: None,
        }
    }

    fn read(&mut self) {
        while let Some((event, range)) = self.events.next() {
            if self.lists.is_empty() && !matches!(event, Event::End(_)) {
                self.gap(range.start);
                self.covered = self.covered.max(range.end);
            }
            match event {
                Event::Start(Tag::List(start)) => {
                    self.flush_inline();
                    self.lists.push(start);
                }
                Event::End(TagEnd::List(_)) => {
                    self.lists.pop();
                    if self.lists.is_empty() {
                        self.flush_list();
                    }
                }
                Event::Start(Tag::Item) => self.start_item(),
                Event::End(TagEnd::Item) => self.flush_inline(),
                Event::Start(Tag::Paragraph) => {
                    self.skip();
                    self.paragraph(range);
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    let content = self.skip();
                    self.heading(level as u8, range, content);
                }
                Event::Start(Tag::CodeBlock(kind)) => self.code(&kind),
                Event::Start(Tag::BlockQuote(_)) => {
                    self.skip();
                    self.quote(range);
                }
                Event::Start(Tag::HtmlBlock) => {
                    self.skip();
                    let text = joined(&self.source[range]);
                    self.block(Block::Paragraph(text));
                }
                Event::Start(Tag::Table(_)) => self.table(),
                Event::Rule => {
                    let text = self.source[range].trim().to_owned();
                    self.block(Block::Paragraph(text));
                }
                Event::Start(_) => {
                    // An inline span directly in a tight list item.
                    self.skip();
                    self.extend_inline(range);
                }
                Event::End(_) => {}
                _ => self.extend_inline(range),
            }
        }
        self.flush_list();
        self.gap(self.source.len());
    }

    /// Source no event covers (a link reference definition) still shows as written.
    fn gap(&mut self, to: usize) {
        if let Some(missed) = self.source.get(self.covered..to) {
            let text = joined(missed);
            if !text.is_empty() {
                self.blocks.push(Block::Paragraph(text));
            }
        }
        self.covered = self.covered.max(to);
    }

    /// Read past the element just started; the range of what was inside it.
    fn skip(&mut self) -> Option<Range<usize>> {
        let mut depth = 0usize;
        let mut content: Option<Range<usize>> = None;
        for (event, range) in self.events.by_ref() {
            if matches!(event, Event::End(_)) {
                if depth == 0 {
                    break;
                }
                depth -= 1;
                continue;
            }
            if matches!(event, Event::Start(_)) {
                depth += 1;
            }
            content = Some(match content {
                Some(found) => found.start..found.end.max(range.end),
                None => range,
            });
        }
        content
    }

    fn depth(&self) -> u8 {
        u8::try_from(self.lists.len().saturating_sub(1)).unwrap_or(u8::MAX)
    }

    fn start_item(&mut self) {
        let depth = self.depth();
        let number = self.lists.last_mut().and_then(|next| {
            let number = *next;
            *next = number.map(|n| n.saturating_add(1));
            number.and_then(|n| usize::try_from(n).ok())
        });
        self.items.push(ListItem {
            depth,
            number,
            text: String::new(),
        });
    }

    fn extend_inline(&mut self, range: Range<usize>) {
        match &mut self.inline {
            Some(found) => found.end = found.end.max(range.end),
            None => self.inline = Some(range),
        }
    }

    fn flush_inline(&mut self) {
        if let Some(range) = self.inline.take() {
            self.note_breaks(range.clone());
            let text = joined(&self.source[range]);
            self.item_text(text);
        }
    }

    /// Text of the open item. After a block or a nested list it is a paragraph of its own.
    fn item_text(&mut self, text: String) {
        let depth = self.depth();
        match self.items.last_mut() {
            Some(last) if last.depth == depth => {
                if !last.text.is_empty() {
                    last.text.push(' ');
                }
                last.text.push_str(&text);
            }
            _ => {
                self.flush_list();
                self.blocks.push(Block::Paragraph(text));
            }
        }
    }

    fn flush_list(&mut self) {
        if !self.items.is_empty() {
            self.blocks
                .push(Block::List(std::mem::take(&mut self.items)));
        }
    }

    /// Add a block, ending the list read so far if it sits inside one.
    fn block(&mut self, block: Block) {
        self.flush_inline();
        self.flush_list();
        self.blocks.push(block);
    }

    fn note_breaks(&mut self, range: Range<usize>) {
        let Some(breaks) = self.breaks.as_deref_mut() else {
            return;
        };
        let mut at = range.start;
        for (index, line) in self.source[range].split_inclusive('\n').enumerate() {
            if index > 0 && ordered_item(line.trim()).is_some_and(|(start, _)| start != 1) {
                breaks.push(at);
                // The lines after it are that list's.
                break;
            }
            at += line.len();
        }
    }

    fn paragraph(&mut self, range: Range<usize>) {
        self.note_breaks(range.clone());
        let text = joined(&self.source[range]);
        if self.lists.is_empty() {
            self.blocks.push(Block::Paragraph(text));
        } else {
            self.item_text(text);
        }
    }

    fn heading(&mut self, level: u8, range: Range<usize>, content: Option<Range<usize>>) {
        let written = &self.source[range];
        let block = match content {
            Some(content) if written.trim_start().starts_with('#') => Block::Heading {
                level,
                text: joined(&self.source[content]),
            },
            // An underlined "heading" is a paragraph and a rule to a reply.
            _ => Block::Paragraph(joined(written)),
        };
        self.block(block);
    }

    fn code(&mut self, kind: &CodeBlockKind<'_>) {
        let lang = match kind {
            CodeBlockKind::Fenced(info) => info.trim().to_owned(),
            CodeBlockKind::Indented => String::new(),
        };
        let mut source = String::new();
        for (event, _) in self.events.by_ref() {
            match event {
                Event::Text(text) => source.push_str(&text),
                Event::End(TagEnd::CodeBlock) => break,
                _ => {}
            }
        }
        if source.ends_with('\n') {
            source.pop();
        }
        self.block(Block::Code { lang, source });
    }

    fn quote(&mut self, range: Range<usize>) {
        let inner: Vec<&str> = self.source[range]
            .lines()
            .map(|line| {
                let line = line.trim_start();
                line.strip_prefix('>').unwrap_or(line)
            })
            .collect();
        let text = joined(&inner.join("\n"));
        self.block(Block::Quote(text));
    }

    fn table(&mut self) {
        let mut headers = Vec::new();
        let mut rows = Vec::new();
        let mut row = Vec::new();
        let mut after = Vec::new();
        while let Some((event, range)) = self.events.next() {
            match event {
                Event::Start(Tag::TableCell) => {
                    self.skip();
                    row.push(cell_text(&self.source[range]));
                }
                // A line without a pipe ends the table: it is the reply going on.
                Event::Start(Tag::TableRow)
                    if !after.is_empty() || !self.source[range.clone()].contains('|') =>
                {
                    self.skip();
                    after.push(joined(&self.source[range]));
                }
                Event::End(TagEnd::TableHead) => headers = std::mem::take(&mut row),
                Event::End(TagEnd::TableRow) => rows.push(std::mem::take(&mut row)),
                Event::End(TagEnd::Table) => break,
                _ => {}
            }
        }
        self.block(Block::Table { headers, rows });
        if !after.is_empty() {
            self.blocks.push(Block::Paragraph(after.join(" ")));
        }
    }
}

fn cell_text(source: &str) -> String {
    let cell = source.trim();
    let cell = cell.strip_prefix('|').unwrap_or(cell);
    let cell = match cell.strip_suffix('|') {
        Some(rest) if !rest.ends_with('\\') => rest,
        _ => cell,
    };
    cell.trim().replace("\\|", "|")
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
        Block::List(items) => items.iter_mut().for_each(|item| reveal(&mut item.text)),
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

/// Hangul, kana and Han letters.
fn is_cjk(ch: char) -> bool {
    matches!(ch,
        '\u{1100}'..='\u{11FF}'
        | '\u{3040}'..='\u{30FF}'
        | '\u{3130}'..='\u{318F}'
        | '\u{3400}'..='\u{4DBF}'
        | '\u{4E00}'..='\u{9FFF}'
        | '\u{AC00}'..='\u{D7A3}'
        | '\u{F900}'..='\u{FAFF}')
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
        let mut right = !before_ws && (!before_punct || after_ws || after_punct);
        let mut left = left;
        // CJK text joins particles to a word, so `**"강조"**는` has no space to close on.
        // Such a letter beside a `*` run counts as a boundary.
        if ch == '*' {
            right |= !before_ws && after.is_some_and(is_cjk);
            left |= !after_ws && before.is_some_and(is_cjk);
        }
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
        Block::List(items) => items
            .iter()
            .map(|item| inline_plain(&item.text))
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

    fn item(depth: u8, number: Option<usize>, text: &str) -> ListItem {
        ListItem {
            depth,
            number,
            text: text.into(),
        }
    }

    fn code(lang: &str, source: &str) -> Block {
        Block::Code {
            lang: lang.into(),
            source: source.into(),
        }
    }

    fn paragraph(text: &str) -> Block {
        Block::Paragraph(text.into())
    }

    #[test]
    fn a_longer_fence_holds_a_shorter_one() {
        assert_eq!(
            parse_blocks("````md\n```rust\nfn a() {}\n```\n````\nafter"),
            [code("md", "```rust\nfn a() {}\n```"), paragraph("after")]
        );
    }

    #[test]
    fn tildes_fence_code() {
        assert_eq!(
            parse_blocks("~~~sh\n```\nls\n~~~\n\n~~~\r\nopen\r\nto the end"),
            [code("sh", "```\nls"), code("", "open\nto the end")]
        );
    }

    #[test]
    fn nested_lists_keep_their_depth_and_numbers() {
        assert_eq!(
            parse_blocks("- a\n  1. b\n  2. c\n     - d\n- e"),
            [Block::List(vec![
                item(0, None, "a"),
                item(1, Some(1), "b"),
                item(1, Some(2), "c"),
                item(2, None, "d"),
                item(0, None, "e"),
            ])]
        );
        assert_eq!(
            parse_blocks("1. run\n\n   ```sh\n   ls\n   ```\n2. read"),
            [
                Block::List(vec![item(0, Some(1), "run")]),
                code("sh", "ls"),
                Block::List(vec![item(0, Some(2), "read")]),
            ]
        );
    }

    #[test]
    fn ordered_lists_parse_with_their_start_number() {
        assert_eq!(
            parse_blocks("1. one\n2. two\n\n3) three"),
            [
                Block::List(vec![item(0, Some(1), "one"), item(0, Some(2), "two")]),
                Block::List(vec![item(0, Some(3), "three")]),
            ]
        );
        assert_eq!(
            parse_blocks("intro\n7. seven"),
            [
                paragraph("intro"),
                Block::List(vec![item(0, Some(7), "seven")])
            ]
        );
        // A year or version is not a list item.
        assert_eq!(parse_blocks("2024 was long"), [paragraph("2024 was long")]);
    }

    #[test]
    fn what_a_reply_does_not_mean_as_markup_stays_text() {
        assert_eq!(parse_blocks("text\n---"), [paragraph("text ---")]);
        assert_eq!(
            parse_blocks("<div>\n<b>x</b>\n</div>"),
            [paragraph("<div> <b>x</b> </div>")]
        );
        assert_eq!(
            parse_blocks("[a]: https://docs.invalid"),
            [paragraph("[a]: https://docs.invalid")]
        );
        assert_eq!(
            parse_blocks("| a |\n|---|\n| 1 |\nnext"),
            [
                Block::Table {
                    headers: vec!["a".into()],
                    rows: vec![vec!["1".into()]],
                },
                paragraph("next")
            ]
        );
    }

    #[test]
    fn emphasis_closes_against_korean_text() {
        for (line, bold) in [
            ("**강조**는 필요합니다", "강조"),
            ("이것은**강조**입니다", "강조"),
            ("**\"따옴표\"**는 남습니다", "\"따옴표\""),
            ("**함수(function)**를 씁니다", "함수(function)"),
            ("값은**(필수)**입니다", "(필수)"),
        ] {
            let found: Vec<String> = inline_spans(line)
                .into_iter()
                .filter(|span| span.bold)
                .map(|span| span.text)
                .collect();
            assert_eq!(found, [bold], "{line}");
        }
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
