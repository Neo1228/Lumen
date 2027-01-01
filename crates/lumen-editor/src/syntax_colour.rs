//! Syntax colours from tree-sitter for the languages whose grammar is linked.
//!
//! A [`Highlighter`] holds one growing text. Appended text is reparsed incrementally (the old
//! tree is edited, tree-sitter reuses what did not change) and only the lines the change touches
//! are coloured again. What a parse costs is counted (bytes the parser read plus nodes walked),
//! and a live text is reparsed only while that total stays within [`WORK_PER_BYTE`] times its
//! length: a construct that makes every reparse expensive (a long unclosed string) backs off on
//! its own, so the work stays linear in the text however many chunks it arrives in.
//!
//! Every parse also has a [`Limit`], on work and on time: tree-sitter's progress callback and
//! the walk over the tree both stop at it, and the text stays on the line tokenizer.

mod classify;
#[cfg(test)]
mod tests;

use crate::structural::Grammar;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tree_sitter::{InputEdit, ParseOptions, ParseState, Parser, Point, Tree};

/// Longest text that is parsed; longer ones stay on the line tokenizer.
pub const MAX_BYTES: usize = 256 * 1024;

/// Work units (bytes read by the parser, steps of the walk) allowed per byte of a live text.
pub const WORK_PER_BYTE: u64 = 16;

/// Bytes handed to the parser at a time, so what it read is counted closely.
const READ_CHUNK: usize = 256;

/// The most one parse may do before it is given up.
#[derive(Clone, Copy, Debug)]
pub struct Limit {
    /// Work units: bytes read by the parser plus steps of the walk.
    pub work: u64,
    pub time: Duration,
}

/// What [`Highlighter::update`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing to do, or not within the budget of a live text.
    Skipped,
    Parsed,
    /// The [`Limit`] passed: the highlighter holds no colours.
    Overrun,
}

/// About how many work units the first parse of `text` takes. Marks make nodes, and brackets
/// that do not pair send the parser into error recovery, so length alone says too little.
#[must_use]
pub fn estimated_work(text: &str) -> u64 {
    let (mut marks, mut open) = (0u64, [0i64; 3]);
    for byte in text.bytes() {
        marks += u64::from(byte.is_ascii_punctuation());
        match byte {
            b'(' => open[0] += 1,
            b')' => open[0] -= 1,
            b'[' => open[1] += 1,
            b']' => open[1] -= 1,
            b'{' => open[2] += 1,
            b'}' => open[2] -= 1,
            _ => {}
        }
    }
    let unpaired: u64 = open.iter().map(|n| n.unsigned_abs()).sum();
    text.len() as u64 + 2 * marks + 32 * unpaired
}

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

    /// Work done since the highlighter was made: bytes the parser read plus steps of the walk.
    #[must_use]
    pub fn work(&self) -> u64 {
        self.spent
    }

    /// About how many work units [`Self::update`] with `text` would take at once: what was
    /// appended, or what the last parse cost when that was more.
    #[must_use]
    pub fn expected_work(&self, text: &str) -> u64 {
        match text.get(self.parsed.len()..) {
            Some(appended) if self.tree.is_some() && text.starts_with(&self.parsed) => {
                estimated_work(appended).max(self.last_cost)
            }
            _ => estimated_work(text),
        }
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
    pub fn update(&mut self, text: &str, live: bool, limit: Limit) -> Outcome {
        if !self.needs_parse(text, live) {
            return Outcome::Skipped;
        }
        if !text.starts_with(&self.parsed) {
            self.forget();
        }
        self.reparse(text, limit)
    }

    fn forget(&mut self) {
        self.tree = None;
        self.parsed.clear();
        self.starts.clear();
        self.lines.clear();
        self.last_cost = 0;
        // A cancelled parse would otherwise be resumed by the next one.
        self.parser.reset();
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

    fn reparse(&mut self, text: &str, limit: Limit) -> Outcome {
        let until = Instant::now() + limit.time;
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
        let read = std::cell::Cell::new(0u64);
        let bytes = text.as_bytes();
        let mut input = |at: usize, _: Point| -> &[u8] {
            let piece = &bytes[at.min(bytes.len())..(at + READ_CHUNK).min(bytes.len())];
            read.set(read.get() + piece.len() as u64);
            piece
        };
        let mut progress = |_: &ParseState| {
            if read.get() > limit.work || Instant::now() >= until {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let options = ParseOptions::new().progress_callback(&mut progress);
        let tree = self
            .parser
            .parse_with_options(&mut input, old_tree.as_ref(), Some(options));
        let read = read.get();
        let Some(tree) = tree else {
            self.spent += read;
            self.forget();
            return Outcome::Overrun;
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
        let stop = classify::Stop {
            steps: limit.work.saturating_sub(read),
            until,
        };
        let (paint, walked) = classify::paint(&tree, text, from_byte, &stop);
        let Some(paint) = paint else {
            self.spent += read + walked;
            self.forget();
            return Outcome::Overrun;
        };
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
        self.last_cost = read + walked;
        self.spent += self.last_cost;
        Outcome::Parsed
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
