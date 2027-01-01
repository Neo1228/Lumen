//! The measured parts of a message: wrapped runs, code blocks and tables.

use super::*;
use crate::view::theme::{FS_BODY as BODY, FS_SMALL as SMALL, prose_measure};

/// Which box a wrapped run lives in: the width it wraps to at a chat width.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Lane {
    /// User bubble text: 80% of the lane minus the bubble's padding.
    Bubble,
    /// Markdown body: the chat width minus the 24 px gutter.
    Prose,
    /// Headings wrap to 88 % of the body lane.
    Heading,
    /// Expanded reasoning text.
    Thought,
    /// System note.
    Note,
}

impl Lane {
    /// Width a word may reach before it is cut (`wrap_inline_to_width`'s `hard_w`): wider than
    /// the soft lane, because a word that fits the box is kept whole.
    pub(super) fn hard(self, chat_w: f32) -> f32 {
        match self {
            Self::Prose | Self::Heading => (chat_w - 2.0).max(self.width(chat_w)),
            _ => self.width(chat_w),
        }
    }

    pub(super) fn width(self, chat_w: f32) -> f32 {
        match self {
            Self::Bubble => (chat_w * 0.80).clamp(140.0, (chat_w - 4.0).max(140.0)) - 30.0,
            Self::Prose => (chat_w - 24.0).clamp(60.0, prose_measure(BODY)),
            Self::Heading => (chat_w - 24.0).clamp(60.0, prose_measure(BODY)) * 0.88,
            Self::Thought => (chat_w - 22.0).min(prose_measure(BODY)),
            Self::Note => (chat_w - 28.0).min(prose_measure(SMALL)),
        }
    }
}

/// Text that wraps: one logical line of a bubble, a paragraph, a list item, a quote.
#[derive(Clone, Copy)]
pub(super) struct Run {
    pub(super) ink: Ink,
    pub(super) lane: Lane,
    /// Space taken left of the text inside the lane (list marker, quote rule).
    pub(super) inset: f32,
    pub(super) line_h: f32,
}

impl Run {
    /// Lines the run takes at `chat_w`.
    pub(super) fn lines(&self, chat_w: f32) -> f32 {
        let avail = (self.lane.width(chat_w) - self.inset).max(BODY * 2.0);
        let hard = (self.lane.hard(chat_w) - self.inset).max(avail);
        let ink = &self.ink;
        if ink.longest <= avail {
            return lines_in(ink.px, ink.slack(), avail);
        }
        // A word wider than the lane takes its own lines (whole while it fits `hard`, cut in
        // `hard`-wide chunks after that); the text around it wraps as usual.
        let own = if ink.longest <= hard {
            1.0
        } else {
            (ink.longest / hard).ceil()
        };
        let rest = ink.px - ink.longest;
        if rest < avail * 0.1 {
            own
        } else {
            own + lines_in(rest, ink.slack(), avail)
        }
    }
}

/// A fenced block: its row count and widest row (unwrapped, the way blocks start), and what the
/// wrap toggle needs: the block's `code.wrap` key (`stable_key`, the one `code_block_items` asks
/// `State::code_wrap` about) and its source, to count the rows when the block is wrapped.
#[derive(Clone)]
pub(super) struct Code {
    pub(super) rows: u32,
    pub(super) widest: f32,
    pub(super) header: bool,
    pub(super) key: Box<str>,
    pub(super) source: Box<str>,
}

/// Whether the fenced block with this `code.wrap` key is switched to wrapped (`State::code_wrap`).
pub(in crate::view::chat) type Wraps<'a> = &'a dyn Fn(&str) -> bool;

impl Code {
    pub(super) fn height(&self, chat_w: f32, wraps: Wraps<'_>) -> f32 {
        let box_w = (chat_w - BLOCK_BORDER_INSET_PX).max(CODE_MIN_W_PX);
        let (scroll_w, pad_x, pad_y, header_h) = if self.header {
            (
                box_w,
                2.0 * CODE_PAD_X_PX,
                CODE_PAD_TOP_PX + CODE_PAD_BOTTOM_PX,
                CODE_HEADER_H_PX,
            )
        } else {
            (
                (box_w - CODE_FLOATING_ACTIONS_W_PX).max(CODE_MIN_W_PX),
                CODE_PAD_START_PX + CODE_PAD_END_PX,
                CODE_PAD_START_PX + CODE_PAD_BOTTOM_PX,
                0.0,
            )
        };
        if wraps(&self.key) {
            // Rows break at the lane (`code_block_items`: `code_chars`); nothing scrolls.
            let chars = (((scroll_w - pad_x) / (CODE_FONT_PX * CODE_CHAR_WIDTH_RATIO))
                .max(CODE_MIN_CHARS)) as usize;
            let rows: usize = self
                .source
                .lines()
                .map(|line| wrap_code_line_count(line, chars))
                .sum();
            return 2.0 * CODE_BORDER_PX + header_h + pad_y + rows.max(1) as f32 * CODE_ROW_H;
        }
        let overflows = self.widest > scroll_w - pad_x + CODE_OVERFLOW_EPS_PX;
        let strip = if overflows { TRACK } else { 0.0 };
        2.0 * CODE_BORDER_PX + header_h + pad_y + self.rows as f32 * CODE_ROW_H + strip
    }
}

/// One table cell: its natural width and its words (a cell wraps inside a narrow column, where
/// the greedy fit of whole words matters more than in prose).
pub(super) struct Cell {
    /// Width the drawn row needs (code spans as chips) and its words as the wrap sees them.
    pub(super) px: f32,
    pub(super) words: Box<[f32]>,
    /// What the column widths are computed from: the text without markup in the proportional
    /// font (`table_column_widths` measures `plain_text`), and its longest word.
    pub(super) plain: f32,
    pub(super) plain_longest: f32,
}

/// A table: `cols` cells per row.
pub(super) struct Table {
    pub(super) cols: usize,
    /// Row-major, header first.
    pub(super) cells: Vec<Cell>,
    /// Result at the last width asked (`(width bits, strip, rows)`): a frame asks it for every
    /// estimated message, and most frames ask again at the same width.
    pub(super) last: Cell2,
}

pub(super) type Cell2 = std::cell::Cell<Option<(u32, f32, f32)>>;

impl Table {
    /// `(height that does not scale with wrapping, wrapped rows)`.
    pub(super) fn height(&self, chat_w: f32) -> (f32, f32) {
        if let Some((bits, strip, rows)) = self.last.get()
            && bits == chat_w.to_bits()
        {
            return (strip, rows);
        }
        let result = self.layout(chat_w);
        self.last.set(Some((chat_w.to_bits(), result.0, result.1)));
        result
    }

    pub(super) fn layout(&self, chat_w: f32) -> (f32, f32) {
        let lane = (chat_w - 2.0).max(160.0);
        let mut natural = vec![4.0 * 10.7_f32; self.cols];
        let mut longest = vec![0.0_f32; self.cols];
        for row in self.cells.chunks(self.cols) {
            for (col, cell) in row.iter().enumerate() {
                natural[col] = natural[col].max(cell.plain + TABLE_CELL_PAD_X + CELL_SLACK);
                longest[col] = longest[col].max(cell.plain_longest + TABLE_CELL_PAD_X + CELL_SLACK);
            }
        }
        let minimum: Vec<f32> = longest
            .iter()
            .zip(&natural)
            .map(|(w, n)| w.min(*n))
            .collect();
        let overflows;
        let columns = if minimum.iter().sum::<f32>() >= lane.max(160.0) {
            overflows = true;
            minimum
        } else {
            let mut columns = distribute_table_widths(&natural, lane.max(160.0));
            let deficit: f32 = columns
                .iter()
                .zip(&minimum)
                .map(|(w, m)| (m - w).max(0.0))
                .sum();
            if deficit > 0.0 {
                let slack: f32 = columns
                    .iter()
                    .zip(&minimum)
                    .map(|(w, m)| (w - m).max(0.0))
                    .sum();
                let take = if slack > 0.0 { deficit / slack } else { 0.0 };
                for (width, min) in columns.iter_mut().zip(&minimum) {
                    *width = if *width < *min {
                        *min
                    } else {
                        *width - (*width - min) * take
                    };
                }
            }
            overflows = columns.iter().sum::<f32>() > lane + 0.5;
            columns
        };
        let mut height = 0.0_f32;
        let space = ASCII_13[0] * SMALL / BODY;
        for row in self.cells.chunks(self.cols) {
            let mut lines = 1.0_f32;
            for (col, cell) in row.iter().enumerate() {
                let text_w = (columns[col] - TABLE_CELL_PAD_X).max(24.0);
                if cell.px > text_w {
                    lines = lines.max(wrap_words(&cell.words, space, text_w));
                }
            }
            height += lines * TABLE_LINE_H + 2.0 * TABLE_PAD_Y + 2.0;
        }
        // Every row carries its collapsed border pixels (one above, one below).
        height = height.max(32.0);
        let strip = if overflows { TRACK + 2.0 } else { 2.0 };
        (strip, height)
    }
}

pub(super) fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('-') || !trimmed.contains('|') {
        return false;
    }
    let mut cells = trimmed.trim_matches('|').split('|').peekable();
    cells.peek().is_some()
        && cells.all(|cell| {
            let cell = cell.trim();
            !cell.is_empty()
                && cell
                    .chars()
                    .all(|ch| ch == '-' || ch == ':' || ch.is_whitespace())
        })
}

/// `12. text` / `12) text`: the digit count and the item text.
pub(super) fn ordered_item(line: &str) -> Option<(usize, &str)> {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let rest = line[digits..]
        .strip_prefix(". ")
        .or_else(|| line[digits..].strip_prefix(") "))?;
    let item = rest.trim();
    (!item.is_empty()).then_some((digits, item))
}

pub(super) fn bullet_item(line: &str) -> Option<&str> {
    line.strip_prefix("- ").or_else(|| line.strip_prefix("* "))
}

pub(super) fn split_row(line: &str) -> Vec<&str> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect()
}

pub(super) fn push_row(cells: &mut Vec<Cell>, row: &[&str], cols: usize) {
    for col in 0..cols {
        let mut words = Vec::new();
        let text = row.get(col).copied().unwrap_or("");
        let ink = ink_words(text, SMALL, Some(&mut words));
        let (plain, plain_longest) = plain_ink(text, SMALL);
        cells.push(Cell {
            px: ink.px,
            words: words.into(),
            plain,
            plain_longest,
        });
    }
}
