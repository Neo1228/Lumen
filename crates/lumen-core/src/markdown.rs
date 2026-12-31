//! Markdown for the Lumen transcript: `CommonMark` blocks and pipe tables (`pulldown-cmark`),
//! and inline bold, italic, code and link spans ([`inline_spans`]). Raw HTML stays text.

mod blocks;
mod inline;
#[cfg(test)]
mod tests;

pub use blocks::{closed_bytes, parse_blocks};
pub use inline::{inline_spans, link_at, link_from};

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
