//! Block parsing: `CommonMark` events turned into [`Block`]s.

use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{
    CodeBlockKind, DefaultBrokenLinkCallback, Event, OffsetIter, Options, Parser, Tag, TagEnd,
};

use super::{Block, ListItem};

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
    let mut read = 0;
    for (event, range) in Parser::new_ext(&source, Options::ENABLE_TABLES).into_offset_iter() {
        if depth == 0 && matches!(event, Event::Start(_) | Event::Rule) {
            // A link definition belongs to the paragraph it starts, which is still open.
            last = definition(&source, read..range.start).unwrap_or(range.start);
        }
        read = read.max(read_to(&event, &range));
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let line = source[..last].rfind('\n').map_or(0, |at| at + 1);
    line - added.partition_point(|&at| at < line)
}

/// How far `event` accounts for the source. The range of a list takes in link definitions after
/// its last item, which no event names.
fn read_to(event: &Event<'_>, range: &Range<usize>) -> usize {
    match event {
        Event::Start(Tag::List(_) | Tag::Item) => range.start,
        Event::End(TagEnd::List(_) | TagEnd::Item) => 0,
        _ => range.end,
    }
}

/// Where a link definition starts in `range`, a stretch of `source` that no event accounts for.
fn definition(source: &str, range: Range<usize>) -> Option<usize> {
    let mut at = range.start;
    for line in source.get(range)?.split_inclusive('\n') {
        let starts = at == 0 || source[..at].ends_with('\n');
        if starts && line.trim_start().starts_with('[') {
            return Some(at);
        }
        at += line.len();
    }
    None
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
        #[cfg(test)]
        super::tests::count_events(&source);
        // A chain found from one paragraph can reach into the next one.
        breaks.sort_unstable();
        breaks.dedup();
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

/// Markers that change delimiter line by line (`5.`, `6)`, `7.`) each continue the list item
/// above, and reading again would find one of them per pass. Note them all from the line at `from`,
/// which gets a break: the items and plain continuation lines under it.
fn chained_breaks(source: &str, from: usize, breaks: &mut Vec<usize>) {
    let mut at = from;
    // Delimiter and content column of the item above.
    let mut above = None;
    for line in source[from..].split_inclusive('\n') {
        let text = line.trim_start();
        let indent = line.len() - text.len();
        if let Some((start, item)) = ordered_item(text.trim_end()) {
            let rest = text.trim_start_matches(|ch: char| ch.is_ascii_digit());
            let delimiter = rest.chars().next();
            if let Some((before, column)) = above {
                // Deeper is a list inside that item.
                if indent >= column {
                    break;
                }
                if start != 1 && delimiter != Some(before) {
                    breaks.push(at);
                }
            }
            let column = indent + text.trim_end().len() - item.len();
            above = delimiter.map(|delimiter| (delimiter, column));
        } else if !is_continuation(text.trim_end()) {
            break;
        }
        at += line.len();
    }
}

/// A line that can only carry on the paragraph above it.
fn is_continuation(line: &str) -> bool {
    let mut chars = line.chars();
    match chars.next() {
        None | Some('#' | '>' | '<' | '|' | '=') => false,
        Some('`' | '~') => !line.starts_with("```") && !line.starts_with("~~~"),
        Some('-' | '+' | '*' | '_') => {
            chars.next().is_some_and(|next| !next.is_whitespace())
                && !line.chars().all(|ch| matches!(ch, '-' | '*' | '_' | ' '))
        }
        Some(first) => !first.is_ascii_digit(),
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
    /// How far the events of the open list account for the source.
    list_read: usize,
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
            list_read: 0,
            breaks: None,
        }
    }

    fn read(&mut self) {
        while let Some((event, range)) = self.events.next() {
            if self.lists.is_empty() && !matches!(event, Event::End(_)) {
                self.gap(range.start);
                self.covered = self.covered.max(range.end);
                self.list_read = range.start;
            }
            self.list_read = self.list_read.max(read_to(&event, &range));
            match event {
                Event::Start(Tag::List(start)) => {
                    self.flush_inline();
                    self.lists.push(start);
                }
                Event::End(TagEnd::List(_)) => {
                    self.lists.pop();
                    if self.lists.is_empty() {
                        self.flush_list();
                        let after = self.list_read..range.end;
                        self.covered = definition(self.source, after).unwrap_or(range.end);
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
                chained_breaks(self.source, at, breaks);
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
        let written = &self.source[range.clone()];
        let block = match content {
            Some(content) if written.trim_start().starts_with('#') => Block::Heading {
                level,
                text: joined(&self.source[content]),
            },
            // An underlined "heading" is a paragraph and a rule to a reply. A list in it stays
            // one: while `- next` arrives, its `-` underlines the items above for a moment.
            _ => {
                self.note_breaks(range);
                Block::Paragraph(joined(written))
            }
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
