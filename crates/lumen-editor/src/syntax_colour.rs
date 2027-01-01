//! Syntax colours from tree-sitter for the languages whose grammar is linked.
//!
//! A [`Highlighter`] holds one growing text. Appended text is reparsed incrementally (the old
//! tree is edited, tree-sitter reuses what did not change) and only the lines the change touches
//! are coloured again. What a parse costs is counted (bytes the parser read plus nodes walked),
//! and a live text is reparsed only while that total stays within [`WORK_PER_BYTE`] times its
//! length: a construct that makes every reparse expensive (a long unclosed string) backs off on
//! its own, so the work stays linear in the text however many chunks it arrives in.

mod classify;
#[cfg(test)]
mod tests;

use crate::structural::Grammar;
use std::sync::Arc;
use tree_sitter::{InputEdit, ParseOptions, Parser, Point, Tree};

/// Longest text that is parsed; longer ones stay on the line tokenizer.
pub const MAX_BYTES: usize = 256 * 1024;

/// Work units (bytes read by the parser, nodes walked) allowed per byte of a live text.
pub const WORK_PER_BYTE: u64 = 16;

/// Bytes handed to the parser at a time, so what it read is counted closely.
const READ_CHUNK: usize = 256;

/// What a run of a line is. Which keyword or which identifier colour it gets is the
/// painter's choice; text outside every run is plain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Token {
    #[default]
    Plain,
    Comment,
    Str,
    Number,
    Keyword,
    Identifier,
    Function,
    Type,
    Tag,
}

/// Bytes `start..end` of one line are `token`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub start: u32,
    pub end: u32,
    pub token: Token,
}

/// The runs of one line and how many bytes of the line they were computed from.
pub type LineColours = (Arc<[Run]>, usize);

/// The grammar of the languages that take their colours from here, by fence tag or file
/// extension. Every other language stays on the line tokenizer.
#[must_use]
pub fn grammar_for(tag: &str) -> Option<Grammar> {
    Some(match tag.trim().to_ascii_lowercase().as_str() {
        "rs" | "rust" => Grammar::Rust,
        "ts" | "typescript" | "mts" | "cts" => Grammar::TypeScript,
        "tsx" => Grammar::Tsx,
        "py" | "pyi" | "python" => Grammar::Python,
        "go" | "golang" => Grammar::Go,
        _ => return None,
    })
}

/// The coloured lines of one text, reparsed as it grows.
pub struct Highlighter {
    grammar: Grammar,
    parser: Parser,
    tree: Option<Tree>,
    /// The text `tree` and `lines` describe.
    parsed: String,
    /// Byte offset of every line of `parsed`.
    starts: Vec<usize>,
    lines: Vec<Arc<[Run]>>,
    spent: u64,
    last_cost: u64,
}

impl Highlighter {
    /// `None` when the grammar cannot be loaded.
    #[must_use]
    pub fn new(grammar: Grammar) -> Option<Self> {
        let mut parser = Parser::new();
        parser.set_language(&classify::language(grammar)).ok()?;
        Some(Self {
            grammar,
            parser,
            tree: None,
            parsed: String::new(),
            starts: Vec::new(),
            lines: Vec::new(),
            spent: 0,
            last_cost: 0,
        })
    }

    /// The text the colours describe.
    #[must_use]
    pub fn parsed(&self) -> &str {
        &self.parsed
    }

    /// Work done since the highlighter was made: bytes the parser read plus nodes walked.
    #[must_use]
    pub fn work(&self) -> u64 {
        self.spent
    }

    /// Bytes a call to [`Self::update`] with `text` would have to deal with at once: what was
    /// appended, or what the last parse cost when that was more.
    #[must_use]
    pub fn pending_cost(&self, text: &str) -> usize {
        let appended = text.len().saturating_sub(self.parsed.len());
        appended.max(usize::try_from(self.last_cost).unwrap_or(usize::MAX))
    }

    /// Whether [`Self::update`] would parse `text`. A `live` text (still growing) is reparsed
    /// only within the work budget; texts over [`MAX_BYTES`] are left alone.
    #[must_use]
    pub fn needs_parse(&self, text: &str, live: bool) -> bool {
        if text.len() > MAX_BYTES || (self.tree.is_some() && text == self.parsed) {
            return false;
        }
        let budget = WORK_PER_BYTE.saturating_mul(text.len() as u64);
        !(live
            && self.tree.is_some()
            && self.spent + self.last_cost > budget
            && text.starts_with(&self.parsed))
    }

    /// Colour `text` if [`Self::needs_parse`]; what is not reparsed keeps its colours.
    pub fn update(&mut self, text: &str, live: bool) {
        if !self.needs_parse(text, live) {
            return;
        }
        if !text.starts_with(&self.parsed) {
            self.tree = None;
            self.parsed.clear();
            self.starts.clear();
            self.lines.clear();
        }
        self.reparse(text);
    }

    /// The colours of line `index`; `None` for a line that is not parsed yet.
    #[must_use]
    pub fn line(&self, index: usize) -> Option<LineColours> {
        let start = *self.starts.get(index)?;
        let end = self
            .starts
            .get(index + 1)
            .map_or(self.parsed.len(), |next| next - 1);
        Some((Arc::clone(self.lines.get(index)?), end - start))
    }

    /// Every parsed line, sharing the runs.
    #[must_use]
    pub fn table(&self) -> Vec<Option<LineColours>> {
        (0..self.lines.len())
            .map(|index| self.line(index))
            .collect()
    }

    fn reparse(&mut self, text: &str) {
        let old_len = self.parsed.len();
        let old_end = point_at(&self.starts, old_len);
        let first_new_line = self.starts.len().saturating_sub(1);
        if self.starts.is_empty() {
            self.starts.push(0);
        }
        self.starts.extend(
            text[old_len..]
                .match_indices('\n')
                .map(|(at, _)| old_len + at + 1),
        );
        let mut old_tree = self.tree.take();
        if let Some(tree) = old_tree.as_mut() {
            tree.edit(&InputEdit {
                start_byte: old_len,
                old_end_byte: old_len,
                new_end_byte: text.len(),
                start_position: old_end,
                old_end_position: old_end,
                new_end_position: point_at(&self.starts, text.len()),
            });
        }
        let mut read = 0u64;
        let bytes = text.as_bytes();
        let mut input = |at: usize, _: Point| -> &[u8] {
            let piece = &bytes[at.min(bytes.len())..(at + READ_CHUNK).min(bytes.len())];
            read += piece.len() as u64;
            piece
        };
        let tree =
            self.parser
                .parse_with_options(&mut input, old_tree.as_ref(), None::<ParseOptions<'_>>);
        let Some(tree) = tree else {
            // Only a cancelled parse returns nothing, and no cancellation is set.
            self.starts.clear();
            self.lines.clear();
            self.parsed.clear();
            return;
        };
        let mut from = first_new_line;
        if let Some(old) = old_tree.as_ref() {
            for range in old.changed_ranges(&tree) {
                from = from.min(range.start_point.row);
            }
        } else {
            from = 0;
        }
        text.clone_into(&mut self.parsed);
        self.lines.truncate(from);
        let from_byte = self.starts.get(from).copied().unwrap_or(text.len());
        let (paint, walked) = classify::paint(&tree, text, from_byte);
        for index in from..self.starts.len() {
            let start = self.starts[index];
            let end = self
                .starts
                .get(index + 1)
                .map_or(text.len(), |next| next - 1);
            self.lines
                .push(runs(&paint[start - from_byte..end - from_byte]).into());
        }
        self.tree = Some(tree);
        self.last_cost = read + walked + paint.len() as u64 / 16;
        self.spent += self.last_cost;
    }
}

impl std::fmt::Debug for Highlighter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Highlighter")
            .field("grammar", &self.grammar)
            .field("bytes", &self.parsed.len())
            .field("work", &self.spent)
            .finish_non_exhaustive()
    }
}

/// The position of byte `at`, given the line starts of the text.
fn point_at(starts: &[usize], at: usize) -> Point {
    let row = starts
        .partition_point(|&start| start <= at)
        .saturating_sub(1);
    Point::new(row, at - starts.get(row).copied().unwrap_or(0))
}

/// One line's per-byte tokens as runs, leaving plain text out.
fn runs(paint: &[Token]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for (at, &token) in paint.iter().enumerate() {
        if token == Token::Plain {
            continue;
        }
        let at = u32::try_from(at).unwrap_or(u32::MAX);
        match out.last_mut() {
            Some(run) if run.end == at && run.token == token => run.end += 1,
            _ => out.push(Run {
                start: at,
                end: at.saturating_add(1),
                token,
            }),
        }
    }
    out
}
