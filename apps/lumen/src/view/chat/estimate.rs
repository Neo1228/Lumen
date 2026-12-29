//! Height estimates for transcript messages nobody has measured at the current width.
//!
//! A message far from the viewport only matters for the scroll extent, so `TranscriptLayout`
//! lays out a window around the viewport and estimates the rest. A bad estimate costs a wrong
//! scrollbar and a total that drifts while the user scrolls (the anchored first row hides the
//! drift on screen), so the estimate follows the layout code instead of a single
//! `bytes / width` curve:
//!
//! 1. **Shape** (width independent, scanned once per message text and memoised): the fixed
//!    pixels of the message (toggles, spacing, actions, code rows), its wrapped runs (paragraphs,
//!    list items, quotes, bubble lines: natural width in px from per-glyph advances; ASCII uses
//!    the embedded table below, other glyphs measure through the same font system as the layout
//!    so the host's fallback faces are counted at their own advance), fenced code blocks (row count,
//!    widest row) and tables (cell widths). The scan mirrors `markdown::parse_blocks` and the
//!    block builders in `blocks.rs`, `code_block.rs`, `table.rs`, `messages.rs`.
//! 2. **Height at a width**: fixed part + wrapped runs at their lane (greedy word wrap: a run of
//!    natural width `px` in a lane of `avail` takes about `px / (avail - slack) + 0.5` lines,
//!    where `slack` is half an average word) + table rows (column widths from the same
//!    `distribute_table_widths` the table builder calls) + the scroll track of code and tables
//!    that overflow.
//! 3. **Calibration** (learned `k` per kind): the *wrapped* part is multiplied by a factor learned
//!    from the messages that were measured exactly (`exact wrapped px / modelled wrapped px`,
//!    per role and Latin / wide script), shrunk toward 1 until enough pixels were seen and
//!    clamped to `SCALE_RANGE`, so one odd message cannot throw every estimate off.
//!
//! Heights of fixed structure (toggles, tool rows, spacers, code rows) are arithmetic, not
//! learned: they do not scale with a width ratio.

use crate::state::{Msg, RoleKind};
use crate::view::chat::code::stable_key;
use crate::view::chat::code_block::{SCROLLBAR_STRIP, wrap_key};
use crate::view::chat::metrics::{
    BLOCK_BORDER_INSET_PX, CODE_BORDER_PX, CODE_CHAR_WIDTH_RATIO, CODE_FLOATING_ACTIONS_W_PX,
    CODE_FONT_PX, CODE_HEADER_H_PX, CODE_MIN_CHARS, CODE_MIN_W_PX, CODE_OVERFLOW_EPS_PX,
    CODE_PAD_BOTTOM_PX, CODE_PAD_END_PX, CODE_PAD_START_PX, CODE_PAD_TOP_PX, CODE_PAD_X_PX,
    CODE_ROW_H_PX, INLINE_CODE_EXTRA_W_PX,
};
use crate::view::chat::table::{CELL_PAD_X, CELL_PAD_Y, CELL_SLACK, LINE_H as TABLE_ROW_LINE_H};
use crate::view::text::{distribute_table_widths, text_width, wrap_code_line_count};
use crate::view::theme::{FS_BODY as BODY, FS_LABEL as LABEL, FS_SMALL as SMALL};
use crate::view::widgets::META_TOGGLE_H;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Advance of printable ASCII (`0x20..=0x7e`) in the embedded sans at 13 px (measured with
/// `glyph_width_table` in `view/tests/transcript/estimate.rs`).
#[rustfmt::skip]
const ASCII_13: [f32; 95] = [
    3.25, 2.77, 4.50, 6.21, 8.18, 10.43, 8.06, 2.31, 3.56, 3.56, 5.59, 7.25,
    2.61, 5.45, 2.61, 4.90, 8.75, 4.49, 8.05, 7.97, 7.99, 8.14, 7.71, 7.07,
    7.85, 7.71, 3.86, 3.86, 7.07, 7.02, 7.07, 7.27, 11.78, 8.68, 8.74, 9.14,
    9.17, 7.71, 7.42, 9.10, 9.02, 3.26, 7.38, 8.07, 7.16, 11.15, 9.41, 9.61,
    8.20, 9.53, 8.74, 8.32, 7.30, 8.96, 8.54, 12.16, 7.88, 7.74, 7.07, 4.51,
    5.91, 4.51, 5.54, 7.24, 3.22, 7.16, 7.61, 6.97, 7.61, 7.17, 4.09, 7.60,
    7.48, 2.92, 3.25, 7.04, 3.34, 11.15, 7.30, 7.32, 7.61, 7.61, 4.42, 6.63,
    4.26, 7.48, 6.97, 10.65, 7.10, 6.98, 6.78, 5.06, 3.43, 5.06, 6.80,
];
/// Monospace advance at 12 px (and of a CJK glyph in a code row): Menlo on macOS,
/// embedded JetBrains Mono elsewhere.
#[cfg(target_os = "macos")]
const MONO_12: f32 = 7.225;
#[cfg(not(target_os = "macos"))]
const MONO_12: f32 = 7.2;
const MONO_WIDE_12: f32 = 12.0;
/// Inline `code` chip padding (`span_width`).
const CHIP_PAD: f32 = INLINE_CODE_EXTRA_W_PX;

const LINE_H: f32 = 20.0;
const CODE_ROW_H: f32 = CODE_ROW_H_PX;
const TABLE_LINE_H: f32 = TABLE_ROW_LINE_H;
const TABLE_PAD_Y: f32 = CELL_PAD_Y;
const TABLE_CELL_PAD_X: f32 = 2.0 * CELL_PAD_X;
const TRACK: f32 = SCROLLBAR_STRIP;
/// Lines of a wrapped run beyond `px / avail`: the half line a greedy wrap adds on average.
const LINE_EXTRA: f32 = 0.5;
/// Learned factor limits, and how many modelled px a prior of 1.0 is worth.
const SCALE_RANGE: (f32, f32) = (0.7, 1.5);
const PRIOR_PX: f64 = 8000.0;

/// Natural width of a piece of text and what the wrap needs to know about it.
#[derive(Clone, Copy, Default)]
struct Ink {
    px: f32,
    /// Part of `px` that is CJK / Hangul.
    wide: f32,
    words: u32,
    /// Widest run of non-space glyphs (a URL, a Chinese sentence): it breaks only when it is
    /// wider than the hard width of the lane.
    longest: f32,
}

impl Ink {
    fn add(&mut self, other: Ink) {
        self.px += other.px;
        self.wide += other.wide;
        self.words += other.words;
        self.longest = self.longest.max(other.longest);
    }

    /// Greedy wrap loses about half an average word at each line end; a text that is one long
    /// word (URL, base64) breaks anywhere and loses nothing.
    fn slack(&self) -> f32 {
        if self.words <= 1 {
            0.0
        } else {
            (self.px / self.words as f32 * 0.55).clamp(3.0, 40.0)
        }
    }
}

fn is_wide(ch: char) -> bool {
    matches!(
        u32::from(ch),
        0x1100..=0x11ff
            | 0x3130..=0x318f
            | 0xac00..=0xd7a3
            | 0x2e80..=0x9fff
            | 0xf900..=0xfaff
            | 0xfe30..=0xfe4f
            | 0xff00..=0xff60
            | 0xffe0..=0xffe6
            | 0x1f300..=0x1faff
            | 0x20000..=0x3ffff
    )
}

/// Advance of a non-ASCII glyph at body size, measured once per thread through the same
/// font system the layout uses. A host without a CJK fallback picks a different face (and
/// different advance) than macOS; measuring here keeps the estimate matched to what is drawn.
fn measured_advance(ch: char) -> f32 {
    thread_local! {
        static ADVANCES: RefCell<HashMap<char, f32>> = RefCell::new(HashMap::new());
    }
    ADVANCES.with(|cache| {
        if let Some(width) = cache.borrow().get(&ch).copied() {
            return width;
        }
        let mut buffer = [0u8; 4];
        let width = text_width(ch.encode_utf8(&mut buffer), BODY, false);
        cache.borrow_mut().insert(ch, width);
        width
    })
}

fn glyph(ch: char, scale: f32) -> (f32, bool) {
    let code = u32::from(ch);
    if (0x20..=0x7e).contains(&code) {
        return (ASCII_13[(code - 0x20) as usize] * scale, false);
    }
    if code <= 0x1f || code == 0x7f {
        return (0.0, false);
    }
    (measured_advance(ch) * scale, is_wide(ch))
}

/// Natural width of inline markdown at `size`: `` `code` `` spans are monospace chips, `*`
/// emphasis markers print nothing, whitespace separates words.
fn ink(text: &str, size: f32) -> Ink {
    ink_words(text, size, None)
}

/// `ink`, also listing the width of every word (`split_inline_words`: whitespace separates
/// words except inside a backtick span).
fn ink_words(text: &str, size: f32, words: Option<&mut Vec<f32>>) -> Ink {
    ink_words_plain(&without_link_targets(text), size, words)
}

/// `[label](target)` as `label`: the target takes no room on the line.
fn without_link_targets(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("](") {
        return std::borrow::Cow::Borrowed(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    // One shared search position keeps many unclosed `[a](` linear.
    let mut stop = 0usize;
    while index < chars.len() {
        if chars[index] == '['
            && let Some((close, end, _)) = crate::markdown::link_from(&chars, index, &mut stop)
        {
            out.extend(&chars[index + 1..close]);
            index = end + 1;
            continue;
        }
        out.push(chars[index]);
        index += 1;
    }
    std::borrow::Cow::Owned(out)
}

fn ink_words_plain(text: &str, size: f32, mut words: Option<&mut Vec<f32>>) -> Ink {
    let scale = size / BODY;
    let mut out = Ink::default();
    let mut mono = false;
    let mut in_word = false;
    let mut word_start = 0.0_f32;
    for ch in text.chars() {
        match ch {
            '`' => {
                mono = !mono;
                if mono {
                    out.px += CHIP_PAD;
                }
                if !in_word {
                    out.words += 1;
                    in_word = true;
                    word_start = out.px;
                }
            }
            '*' if !mono => {}
            _ if ch.is_whitespace() && !mono => {
                if in_word {
                    out.longest = out.longest.max(out.px - word_start);
                    if let Some(list) = words.as_deref_mut() {
                        list.push(out.px - word_start);
                    }
                }
                let (width, _) = glyph(' ', scale);
                out.px += width;
                in_word = false;
            }
            _ => {
                if !in_word {
                    out.words += 1;
                    in_word = true;
                    word_start = out.px;
                }
                if mono {
                    out.px += (if is_wide(ch) { MONO_WIDE_12 } else { MONO_12 }) * scale;
                } else {
                    let (width, wide) = glyph(ch, scale);
                    out.px += width;
                    if wide {
                        out.wide += width;
                    }
                }
            }
        }
    }
    if in_word {
        out.longest = out.longest.max(out.px - word_start);
        if let Some(list) = words {
            list.push(out.px - word_start);
        }
    }
    out
}

fn mono_px(line: &str, size: f32) -> f32 {
    let scale = size / SMALL;
    line.chars()
        .take(8000)
        .map(|ch| (if is_wide(ch) { MONO_WIDE_12 } else { MONO_12 }) * scale)
        .sum()
}

/// Which box a wrapped run lives in: the width it wraps to at a chat width.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lane {
    /// User bubble text: `max-w-[80%]` minus its padding.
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
    fn hard(self, chat_w: f32) -> f32 {
        match self {
            Self::Prose | Self::Heading => (chat_w - 2.0).max(self.width(chat_w)),
            _ => self.width(chat_w),
        }
    }

    fn width(self, chat_w: f32) -> f32 {
        match self {
            Self::Bubble => (chat_w * 0.80).clamp(140.0, (chat_w - 4.0).max(140.0)) - 30.0,
            Self::Prose => (chat_w - 24.0).max(60.0),
            Self::Heading => (chat_w - 24.0).max(60.0) * 0.88,
            Self::Thought => chat_w - 22.0,
            Self::Note => chat_w - 28.0,
        }
    }
}

/// Text that wraps: one logical line of a bubble, a paragraph, a list item, a quote.
#[derive(Clone, Copy)]
struct Run {
    ink: Ink,
    lane: Lane,
    /// Space taken left of the text inside the lane (list marker, quote rule).
    inset: f32,
    line_h: f32,
}

impl Run {
    /// Lines the run takes at `chat_w`.
    fn lines(&self, chat_w: f32) -> f32 {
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

fn lines_in(px: f32, slack: f32, avail: f32) -> f32 {
    if px <= avail {
        return 1.0;
    }
    let effective = (avail - slack.min(avail * 0.3)).max(1.0);
    (px / effective + LINE_EXTRA).max(2.0)
}

/// A fenced block: its row count and widest row (unwrapped, the way blocks start), and what the
/// wrap toggle needs: the block's `code.wrap` key (`stable_key`, the one `code_block_items` asks
/// `State::code_wrap` about) and its source, to count the rows when the block is wrapped.
#[derive(Clone)]
struct Code {
    rows: u32,
    widest: f32,
    header: bool,
    key: Box<str>,
    source: Box<str>,
}

/// Whether the fenced block with this `code.wrap` key is switched to wrapped (`State::code_wrap`).
pub(super) type Wraps<'a> = &'a dyn Fn(&str) -> bool;

impl Code {
    fn height(&self, chat_w: f32, wraps: Wraps<'_>) -> f32 {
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
struct Cell {
    /// Width the drawn row needs (code spans as chips) and its words as the wrap sees them.
    px: f32,
    words: Box<[f32]>,
    /// What the column widths are computed from: the text without markup in the proportional
    /// font (`table_column_widths` measures `plain_text`), and its longest word.
    plain: f32,
    plain_longest: f32,
}

/// Width of `text` with markup removed, in the proportional font, and its longest
/// whitespace-separated word.
fn plain_ink(text: &str, size: f32) -> (f32, f32) {
    let scale = size / BODY;
    let (mut px, mut longest, mut word) = (0.0_f32, 0.0_f32, 0.0_f32);
    for ch in text.chars() {
        if ch == '`' || ch == '*' {
            continue;
        }
        let (width, _) = glyph(ch, scale);
        px += width;
        if ch.is_whitespace() {
            longest = longest.max(word);
            word = 0.0;
        } else {
            word += width;
        }
    }
    (px, longest.max(word))
}

/// Lines a greedy wrap puts `words` into, `avail` wide; a word wider than `avail` is cut.
fn wrap_words(words: &[f32], space: f32, avail: f32) -> f32 {
    let (mut lines, mut line) = (1.0_f32, 0.0_f32);
    for &word in words {
        let fits = if line > 0.0 {
            line + space + word
        } else {
            word
        };
        if fits <= avail {
            line = fits;
            continue;
        }
        if line > 0.0 {
            lines += 1.0;
        }
        if word <= avail {
            line = word;
        } else {
            let chunks = (word / avail).ceil();
            lines += chunks - 1.0;
            line = word - (chunks - 1.0) * avail;
        }
    }
    lines
}

/// A table: `cols` cells per row.
struct Table {
    cols: usize,
    /// Row-major, header first.
    cells: Vec<Cell>,
    /// Result at the last width asked (`(width bits, strip, rows)`): a frame asks it for every
    /// estimated message, and most frames ask again at the same width.
    last: Cell2,
}

type Cell2 = std::cell::Cell<Option<(u32, f32, f32)>>;

impl Table {
    /// `(height that does not scale with wrapping, wrapped rows)`.
    fn height(&self, chat_w: f32) -> (f32, f32) {
        if let Some((bits, strip, rows)) = self.last.get()
            && bits == chat_w.to_bits()
        {
            return (strip, rows);
        }
        let result = self.layout(chat_w);
        self.last.set(Some((chat_w.to_bits(), result.0, result.1)));
        result
    }

    fn layout(&self, chat_w: f32) -> (f32, f32) {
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

/// Role and script of a message: the unit calibration is learned in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    UserLatin,
    UserWide,
    AssistantLatin,
    AssistantWide,
    Note,
}

const KINDS: usize = 5;

impl Kind {
    fn index(self) -> usize {
        self as usize
    }
}

/// Width-independent description of a message (see the module comment).
pub(super) struct Shape {
    kind: Kind,
    fixed: f32,
    runs: Vec<Run>,
    codes: Vec<Code>,
    tables: Vec<Table>,
    /// Collapsed long user prompt: the body clamps at `max-h-44` and adds its fold button.
    foldable: bool,
    /// Blank-line body height folded into `fixed` when a user prompt is built.
    user_blank: f32,
}

/// Height model of a message at a width: what is arithmetic, what wraps.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Parts {
    pub(super) fixed: f32,
    pub(super) wrapped: f32,
}

impl Shape {
    pub(super) fn kind(&self) -> Kind {
        self.kind
    }

    /// Heights at `chat_w`; `actions` is the hover action row a settled turn carries.
    pub(super) fn parts(&self, chat_w: f32, actions: bool, wraps: Wraps<'_>) -> Parts {
        let mut fixed = self.fixed + if actions { 28.0 } else { 0.0 };
        let mut wrapped = 0.0;
        for run in &self.runs {
            wrapped += run.lines(chat_w) * run.line_h;
        }
        if self.foldable && wrapped + self.user_blank > crate::view::chat::messages::USER_FOLD_MAX_H
        {
            let excess = wrapped + self.user_blank - crate::view::chat::messages::USER_FOLD_MAX_H;
            let cut = excess.min(wrapped);
            wrapped -= cut;
            let hidden_blank = (excess - cut).min(self.user_blank);
            fixed -= hidden_blank;
            fixed += crate::view::chat::messages::USER_FOLD_BTN_H;
        }
        for code in &self.codes {
            fixed += code.height(chat_w, wraps);
        }
        for table in &self.tables {
            let (strip, rows) = table.height(chat_w);
            fixed += strip;
            wrapped += rows;
        }
        Parts { fixed, wrapped }
    }

    pub(super) fn of(msg: &Msg, expanded: bool, streaming: bool) -> Self {
        let mut builder = Builder::default();
        let foldable = msg.role == RoleKind::User && !expanded;
        let kind = match msg.role {
            RoleKind::User => {
                builder.user(&msg.text, msg.images.len());
                Kind::UserLatin
            }
            RoleKind::System => {
                builder.note(&msg.text);
                Kind::Note
            }
            RoleKind::Assistant => {
                builder.assistant(msg, expanded, streaming);
                Kind::AssistantLatin
            }
        };
        let (px, wide) = builder.runs.iter().fold((0.0, 0.0), |(px, wide), run| {
            (px + run.ink.px, wide + run.ink.wide)
        });
        let is_wide = wide * 2.0 > px;
        let kind = match (kind, is_wide) {
            (Kind::UserLatin, true) => Kind::UserWide,
            (Kind::AssistantLatin, true) => Kind::AssistantWide,
            (other, _) => other,
        };
        Shape {
            kind,
            fixed: builder.fixed,
            runs: builder.runs,
            codes: builder.codes,
            tables: builder.tables,
            foldable,
            user_blank: builder.user_blank,
        }
    }
}

#[derive(Default)]
struct Builder {
    fixed: f32,
    user_blank: f32,
    runs: Vec<Run>,
    codes: Vec<Code>,
    tables: Vec<Table>,
    /// Trailing margin of the last block (margins collapse into the next block's top).
    margin: Option<f32>,
}

fn is_table_separator(line: &str) -> bool {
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
fn ordered_item(line: &str) -> Option<(usize, &str)> {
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

fn bullet_item(line: &str) -> Option<&str> {
    line.strip_prefix("- ").or_else(|| line.strip_prefix("* "))
}

impl Builder {
    fn run(&mut self, ink: Ink, lane: Lane, inset: f32, line_h: f32) {
        self.runs.push(Run {
            ink,
            lane,
            inset,
            line_h,
        });
    }

    fn user(&mut self, text: &str, images: usize) {
        // Bubble: 22 px of padding, 16 px under it (the hover row adds its own); an attachment
        // chip row adds its own height above.
        self.fixed += 22.0 + 16.0;
        if images > 0 {
            self.fixed += crate::view::chat::messages::ATTACH_ROW_H;
        }
        let body = crate::view::chat::messages::message_body(text);
        if crate::view::chat::messages::reply_quote(text).is_some() {
            // Reply chip line and its 6 px bottom margin.
            self.fixed += 22.0;
        }
        let mut any = false;
        for line in body.lines() {
            any = true;
            if line.trim().is_empty() {
                self.fixed += LINE_H;
                self.user_blank += LINE_H;
            } else {
                self.run(ink(line, BODY), Lane::Bubble, 0.0, LINE_H);
            }
        }
        if !any {
            self.fixed += LINE_H;
        }
    }

    fn note(&mut self, text: &str) {
        self.fixed += 16.0;
        let mut any = false;
        for line in text.lines() {
            any = true;
            if line.trim().is_empty() {
                self.fixed += LINE_H;
            } else {
                // Notes print `*` and `` ` `` literally; the difference is a glyph or two.
                self.run(ink(line, LABEL), Lane::Note, 0.0, LINE_H);
            }
        }
        if !any {
            self.fixed += LINE_H;
        }
    }

    fn assistant(&mut self, msg: &Msg, expanded: bool, streaming: bool) {
        let folded = crate::view::chat::messages::worked_fold(msg, streaming).is_some();
        if folded {
            self.fixed += META_TOGGLE_H;
        }
        let shown = !folded || expanded;
        let has_label = msg.thought_secs.is_some() || streaming;
        if shown && (has_label || !msg.thought.is_empty()) {
            self.fixed += META_TOGGLE_H;
            if expanded && !msg.thought.trim().is_empty() {
                self.fixed += 4.0 + 6.0;
                for line in msg.thought.trim().lines() {
                    if line.trim().is_empty() {
                        self.fixed += LINE_H;
                    } else {
                        self.run(ink(line, BODY), Lane::Thought, 0.0, LINE_H);
                    }
                }
            }
        }
        if shown && !msg.tools.is_empty() {
            self.fixed += META_TOGGLE_H;
            if expanded {
                self.fixed += crate::view::chat::subagents::estimated_rows_height(&msg.tools);
            } else if streaming {
                self.fixed += crate::view::chat::subagents::estimated_running_height(&msg.tools);
            }
            // The gap under the tool group (`messages`), open or closed.
            self.fixed += 8.0;
        }
        self.fixed += crate::view::chat::messages::DECISION_H * msg.decisions.len() as f32;
        if msg.text.trim().is_empty() && streaming {
            self.fixed += 30.0;
        } else {
            self.markdown(&msg.text);
        }
        self.fixed += 22.0;
    }

    /// The top margin a block with `my-3` adds after the previous block's trailing margin.
    fn top_margin(&mut self) {
        let before = self.margin.unwrap_or(0.0);
        if before < 12.0 {
            self.fixed += 12.0 - before;
        }
    }

    fn markdown(&mut self, text: &str) {
        let lines: Vec<&str> = text.lines().collect();
        let mut at = 0;
        while at < lines.len() {
            let trimmed = lines[at].trim_end();
            at += 1;
            if let Some(rest) = trimmed.strip_prefix("```") {
                let header = !rest.trim().is_empty();
                let lang = rest.trim();
                let mut source = String::new();
                let (mut rows, mut widest) = (0_u32, 0.0_f32);
                while at < lines.len() {
                    let code_line = lines[at];
                    at += 1;
                    if code_line.trim_start().starts_with("```") {
                        break;
                    }
                    // As `parse_blocks` joins them (the key hashes this text).
                    if !source.is_empty() {
                        source.push('\n');
                    }
                    source.push_str(code_line);
                    rows += 1;
                    widest = widest.max(mono_px(code_line, SMALL));
                }
                self.top_margin();
                // `block_seq` of `build_markdown_items` counts the code blocks only.
                let key = stable_key("code.wrap", &source, lang, self.codes.len());
                self.codes.push(Code {
                    rows: rows.max(1),
                    widest,
                    header,
                    key: key.into(),
                    source: source.into(),
                });
                self.fixed += 12.0;
                self.margin = Some(12.0);
                continue;
            }
            if trimmed.trim().is_empty() {
                continue;
            }
            if trimmed.starts_with('#') {
                let hashes = trimmed.chars().take_while(|ch| *ch == '#').count();
                let rest = &trimmed[hashes..];
                let heading = rest.trim();
                if hashes <= 6 && !heading.is_empty() && rest.starts_with(char::is_whitespace) {
                    let (size, line_h) = match hashes {
                        1 => (BODY * 1.285_714_3, (BODY * 1.285_714_3 * 1.25).round()),
                        2 => (BODY * 1.142_857_1, (BODY * 1.142_857_1 * 1.25).round()),
                        3 => (BODY * 1.071_428_6, (BODY * 1.071_428_6 * 1.25).round()),
                        _ => (BODY, LINE_H),
                    };
                    if self.margin.is_some() {
                        self.fixed += 10.0;
                    }
                    let mut heading_ink = ink(heading, size);
                    // Headings are semibold.
                    heading_ink.px *= 1.05;
                    self.run(heading_ink, Lane::Heading, 0.0, line_h);
                    self.fixed += 10.0;
                    self.margin = Some(10.0);
                    continue;
                }
            }
            if let Some(quote) = trimmed.strip_prefix('>') {
                let mut total = ink(quote.trim_start(), BODY);
                while let Some(next) = lines.get(at) {
                    let Some(more) = next.trim_end().strip_prefix('>') else {
                        break;
                    };
                    total.add(ink(more.trim_start(), BODY));
                    total.px += ASCII_13[0];
                    at += 1;
                }
                self.top_margin();
                self.fixed += 8.0 + 12.0;
                self.run(total, Lane::Prose, 14.0, LINE_H);
                self.margin = Some(12.0);
                continue;
            }
            if trimmed.contains('|') && lines.get(at).is_some_and(|next| is_table_separator(next)) {
                let header = split_row(trimmed);
                let cols = header.len().max(1);
                let mut cells = Vec::new();
                push_row(&mut cells, &header, cols);
                at += 1;
                while let Some(next) = lines.get(at) {
                    let row = next.trim_end();
                    if row.trim().is_empty() || !row.contains('|') {
                        break;
                    }
                    push_row(&mut cells, &split_row(row), cols);
                    at += 1;
                }
                self.top_margin();
                self.tables.push(Table {
                    cols,
                    cells,
                    last: Cell2::new(None),
                });
                self.fixed += 12.0;
                self.margin = Some(12.0);
                continue;
            }
            if let Some(first) = bullet_item(trimmed) {
                self.run(ink(first.trim(), BODY), Lane::Prose, 20.0, LINE_H);
                let mut items = 1;
                while let Some(more) = lines.get(at).and_then(|next| bullet_item(next.trim_end())) {
                    self.run(ink(more.trim(), BODY), Lane::Prose, 20.0, LINE_H);
                    items += 1;
                    at += 1;
                }
                self.fixed += 3.0 * (items - 1) as f32 + 10.0;
                self.margin = Some(10.0);
                continue;
            }
            if let Some((digits, first)) = ordered_item(trimmed) {
                let mut found = vec![(digits, first)];
                while let Some(more) = lines.get(at).and_then(|next| ordered_item(next.trim_end()))
                {
                    found.push(more);
                    at += 1;
                }
                let widest = found.iter().map(|(digits, _)| *digits).max().unwrap_or(1);
                // "1." is 12 px (the minimum marker cell); every further digit adds a glyph.
                let marker_w = (6.8 * widest as f32 + 3.5).ceil().max(12.0);
                for (_, item) in &found {
                    self.run(ink(item, BODY), Lane::Prose, marker_w + 8.0, LINE_H);
                }
                self.fixed += 3.0 * (found.len() - 1) as f32 + 10.0;
                self.margin = Some(10.0);
                continue;
            }
            let mut paragraph = ink(trimmed.trim(), BODY);
            while let Some(next) = lines.get(at) {
                let next_trimmed = next.trim_end();
                let starts_table = next_trimmed.contains('|')
                    && lines
                        .get(at + 1)
                        .is_some_and(|after| is_table_separator(after));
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
                paragraph.px += ASCII_13[0];
                paragraph.add(ink(next_trimmed.trim(), BODY));
                at += 1;
            }
            self.run(paragraph, Lane::Prose, 0.0, LINE_H);
            self.fixed += 10.0;
            self.margin = Some(10.0);
        }
    }
}

fn split_row(line: &str) -> Vec<&str> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect()
}

fn push_row(cells: &mut Vec<Cell>, row: &[&str], cols: usize) {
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

// ---- memo of shapes ---------------------------------------------------------------------------

const SHAPE_CAP: usize = 16_384;
/// Passes a shape may stay unused before a sweep drops it.
const SHAPE_KEEP_PASSES: u64 = 4;
/// Sweep stale shapes once the map reaches this size and a new layout pass starts.
const SHAPE_PRUNE_AT: usize = 1024;

/// `(session hash, message index)` to `(fingerprint, last used pass, shape)`.
type ShapeMap = HashMap<(u64, usize), (u64, u64, Rc<Shape>)>;

thread_local! {
    static SHAPES: RefCell<ShapeMap> = RefCell::new(HashMap::new());
    static SHAPES_PASS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The shape of message `index` of session `session`, scanned again only when the message's
/// layout fingerprint changed. `pass` is the layout pass that asked for it.
pub(super) fn shape_of(
    session: u64,
    index: usize,
    fingerprint: u64,
    msg: &Msg,
    (ordinal, expanded, streaming): (usize, bool, bool),
    pass: u64,
) -> Rc<Shape> {
    SHAPES.with(|shapes| {
        let mut shapes = shapes.borrow_mut();
        let key = (session, index);
        if let Some((seen, used, shape)) = shapes.get_mut(&key)
            && *seen == fingerprint
        {
            *used = pass;
            return Rc::clone(shape);
        }
        let floor = pass.saturating_sub(SHAPE_KEEP_PASSES);
        let last = SHAPES_PASS.with(std::cell::Cell::get);
        if pass != last {
            SHAPES_PASS.with(|cell| cell.set(pass));
            if shapes.len() >= SHAPE_PRUNE_AT {
                shapes.retain(|_, (_, used, _)| *used >= floor);
            }
        }
        if shapes.len() >= SHAPE_CAP && !shapes.contains_key(&key) {
            shapes.retain(|_, (_, used, _)| *used >= floor);
            if shapes.len() >= SHAPE_CAP {
                shapes.clear();
            }
        }
        let mut shape = Shape::of(msg, expanded, streaming);
        // Wrap is kept per message and block, not by what the block says.
        for (seq, code) in shape.codes.iter_mut().enumerate() {
            code.key = wrap_key(session, ordinal, seq).into();
        }
        let shape = Rc::new(shape);
        shapes.insert(key, (fingerprint, pass, Rc::clone(&shape)));
        shape
    })
}

#[cfg(test)]
pub(super) fn shapes_reset() {
    SHAPES.with(|shapes| shapes.borrow_mut().clear());
    SHAPES_PASS.with(|cell| cell.set(0));
}

#[cfg(test)]
pub(in crate::view) const fn shapes_cap() -> usize {
    SHAPE_CAP
}

#[cfg(test)]
pub(in crate::view) fn shapes_len() -> usize {
    SHAPES.with(|shapes| shapes.borrow().len())
}

#[cfg(test)]
pub(in crate::view) fn warm_shape(
    session: u64,
    index: usize,
    fingerprint: u64,
    msg: &Msg,
    pass: u64,
) {
    let _ = shape_of(
        session,
        index,
        fingerprint,
        msg,
        (index, false, false),
        pass,
    );
}

// ---- calibration ------------------------------------------------------------------------------

/// Learned factor per kind on the wrapped part of the model: `(measured wrapped px, modelled
/// wrapped px)` summed over the messages measured so far.
#[derive(Clone, Copy, Default)]
pub(super) struct Calibration {
    sums: [(f64, f64); KINDS],
}

impl Calibration {
    /// Learn from a message measured at `chat_w`: `height` is its exact height.
    pub(super) fn learn(
        &mut self,
        shape: &Shape,
        chat_w: f32,
        actions: bool,
        wraps: Wraps<'_>,
        height: f32,
    ) {
        let parts = shape.parts(chat_w, actions, wraps);
        if parts.wrapped < 1.0 {
            return;
        }
        let measured = (height - parts.fixed).max(0.0);
        // One odd message (a huge unbreakable token, a table that overflows) counts at most
        // twice its modelled size.
        let measured = measured.clamp(parts.wrapped * 0.5, parts.wrapped * 2.0);
        let sums = &mut self.sums[shape.kind().index()];
        sums.0 += f64::from(measured);
        sums.1 += f64::from(parts.wrapped);
    }

    /// The factor on the wrapped part for `kind` (1.0 until something was measured).
    pub(super) fn scale(&self, kind: Kind) -> f32 {
        let (measured, modelled) = self.sums[kind.index()];
        (((measured + PRIOR_PX) / (modelled + PRIOR_PX)) as f32).clamp(SCALE_RANGE.0, SCALE_RANGE.1)
    }

    pub(super) fn estimate(
        &self,
        shape: &Shape,
        chat_w: f32,
        actions: bool,
        wraps: Wraps<'_>,
    ) -> f32 {
        let parts = shape.parts(chat_w, actions, wraps);
        parts.fixed + parts.wrapped * self.scale(shape.kind())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::text::{mono_width, text_width};

    #[test]
    fn the_glyph_table_matches_the_embedded_font() {
        // The estimate hard-codes advances: a font change must fail here, not drift silently.
        let advance = |ch: char, mono: bool| {
            let run = ch.to_string().repeat(40);
            if mono {
                mono_width(&run, 12.0) / 40.0
            } else {
                text_width(&run, 13.0, false) / 40.0
            }
        };
        for code in 0x20_u8..=0x7e {
            let ch = char::from(code);
            let want = ASCII_13[usize::from(code - 0x20)];
            assert!((want - advance(ch, false)).abs() < 0.06, "{ch:?}: {want}");
        }
        // Tests measure with the bundled fonts only, whose monospace face is JetBrains Mono
        // (7.2 px at 12 px); the macOS constant above is Menlo's.
        assert!((advance('0', true) - 7.2).abs() < 0.02);
        // Wide, Hangul and accented glyphs may come from the embedded Pretendard or from a
        // system fallback (a host without a CJK face renders a different advance). The model
        // measures them from the running font system, so check it agrees with the renderer and
        // scales linearly instead of pinning one system font's metrics.
        for (ch, wide) in [('가', true), ('漢', true), ('é', false), ('😀', true)] {
            let measured = text_width(&ch.to_string(), BODY, false);
            let (glyph_width, glyph_wide) = glyph(ch, 1.0);
            assert!(
                (glyph_width - measured).abs() < 0.01,
                "{ch:?}: {glyph_width} vs {measured}"
            );
            assert!((glyph(ch, 2.0).0 - measured * 2.0).abs() < 0.12, "{ch:?}");
            assert_eq!(glyph_wide, wide, "{ch:?}");
        }
    }

    #[test]
    fn many_unclosed_links_are_scanned_once() {
        assert_eq!(
            without_link_targets("see [a](x) and [b]( and [c](y)"),
            "see a and [b]( and c"
        );
        // Quadratic scanning would take minutes over this line.
        let line = "[a](".repeat(200_000);
        assert_eq!(without_link_targets(&line), line);
    }

    fn prose(words: usize) -> Msg {
        Msg::assistant(vec!["estimate"; words].join(" "))
    }

    #[test]
    fn learning_is_slow_and_the_learned_factor_is_capped() {
        let msg = prose(120);
        let shape = Shape::of(&msg, false, false);
        let parts = shape.parts(600.0, false, &|_| false);
        let mut calibration = Calibration::default();
        assert_eq!(
            calibration.scale(shape.kind()),
            1.0,
            "nothing learned, no correction"
        );
        // One message that came out 60 % taller moves the factor by a few percent only.
        calibration.learn(
            &shape,
            600.0,
            false,
            &|_| false,
            parts.fixed + parts.wrapped * 1.6,
        );
        let once = calibration.scale(shape.kind());
        assert!(once > 1.0 && once < 1.1, "{once}");
        // Many of them move it, up to the cap and no further.
        for _ in 0..200 {
            calibration.learn(
                &shape,
                600.0,
                false,
                &|_| false,
                parts.fixed + parts.wrapped * 5.0,
            );
        }
        assert_eq!(calibration.scale(shape.kind()), SCALE_RANGE.1);
        for _ in 0..2000 {
            calibration.learn(&shape, 600.0, false, &|_| false, parts.fixed);
        }
        assert_eq!(calibration.scale(shape.kind()), SCALE_RANGE.0);
        // The correction applies to the wrapped part only.
        let estimate = calibration.estimate(&shape, 600.0, false, &|_| false);
        assert!((estimate - (parts.fixed + parts.wrapped * SCALE_RANGE.0)).abs() < 0.01);
    }

    #[test]
    fn a_kind_is_learned_apart_from_the_others() {
        let latin = Shape::of(&prose(80), false, false);
        let korean = Shape::of(
            &Msg::assistant(
                "재연결 타이머가 다시 설정되지 않아서 사이드바에 백오프가 보이지 않습니다. "
                    .repeat(6),
            ),
            false,
            false,
        );
        let user = Shape::of(&Msg::user("estimate ".repeat(80)), false, false);
        assert_eq!(latin.kind(), Kind::AssistantLatin);
        assert_eq!(korean.kind(), Kind::AssistantWide);
        assert_eq!(user.kind(), Kind::UserLatin);
        let mut calibration = Calibration::default();
        let parts = latin.parts(600.0, false, &|_| false);
        for _ in 0..300 {
            calibration.learn(
                &latin,
                600.0,
                false,
                &|_| false,
                parts.fixed + parts.wrapped * 1.3,
            );
        }
        assert!(calibration.scale(Kind::AssistantLatin) > 1.2);
        assert_eq!(calibration.scale(Kind::AssistantWide), 1.0);
        assert_eq!(calibration.scale(Kind::UserLatin), 1.0);
    }

    #[test]
    fn code_rows_are_arithmetic_not_scaled() {
        let msg = Msg::assistant("```rust\nlet a = 1;\nlet b = 2;\n```");
        let shape = Shape::of(&msg, false, false);
        let parts = shape.parts(760.0, false, &|_| false);
        assert_eq!(parts.wrapped, 0.0, "a code block never wraps");
        // 12 top margin + (2 border + 30 header + 14 padding + 2 rows) + 12 + 22 spacer.
        assert_eq!(
            parts.fixed,
            12.0 + 2.0 + 30.0 + 14.0 + 2.0 * 16.0 + 12.0 + 22.0
        );
        // A row wider than the lane reserves the 12 px scroll track.
        let wide = Msg::assistant(format!("```rust\n{}\n```", "x".repeat(400)));
        let shape = Shape::of(&wide, false, false);
        assert_eq!(
            shape.parts(760.0, false, &|_| false).fixed,
            12.0 + 2.0 + 30.0 + 14.0 + CODE_ROW_H + TRACK + 12.0 + 22.0
        );
    }

    /// The model of a block switched to wrapped: rows from the lane, no scroll track, and only
    /// the blocks whose `code.wrap` key is set.
    #[test]
    fn a_wrapped_code_block_is_counted_in_wrapped_rows() {
        let long = "let value = compute(first, second, third); // a comment that goes on and on ";
        let source = format!("{}\nshort\n", long.repeat(5));
        let msg = Msg::assistant(format!(
            "```rust\n{source}```\n\ntext\n\n```\nlet a = 1;\n```"
        ));
        let shape = Shape::of(&msg, false, false);
        let keys: Vec<&str> = shape.codes.iter().map(|code| &*code.key).collect();
        assert_eq!(keys.len(), 2);
        assert_ne!(keys[0], keys[1]);
        let flat = shape.parts(760.0, false, &|_| false);
        let first = shape.parts(760.0, false, &|key| key == keys[0]);
        let second = shape.parts(760.0, false, &|key| key == keys[1]);
        // 380 px of code in a 758 px box: 28 px of padding leave 730 px, 60 chars a row.
        let chars = ((758.0_f32 - 28.0) / (12.0 * 0.605)) as usize;
        let rows = wrap_code_line_count(long.repeat(5).trim_end(), chars) + 1;
        assert!(rows > 3, "{rows}");
        // Wrapped: the rows of the lane (the scroll track the long row had is gone).
        assert_eq!(
            first.fixed - flat.fixed,
            (rows as f32 - 2.0) * CODE_ROW_H - TRACK,
            "{first:?} {flat:?}"
        );
        // A one-row block that fits is the same wrapped or not; another key changes nothing.
        assert_eq!(second.fixed, flat.fixed);
        assert_eq!(first.wrapped, flat.wrapped);
    }

    /// The key of a block in the estimate is the one the view asks the state about.
    #[test]
    fn the_estimates_wrap_keys_are_the_views() {
        let text = "intro\n\n```rust\nfn a() {}\n```\n\n- item\n\n```\nplain\n\nblock\n```\n";
        let state = crate::state::State::new_with_data_dir(
            std::env::temp_dir().join("lumen-estimate-keys"),
        );
        let want: Vec<String> = state
            .markdown_blocks(text)
            .iter()
            .filter_map(|block| match block {
                lumen_core::markdown::Block::Code { lang, source } => Some((lang, source)),
                _ => None,
            })
            .enumerate()
            .map(|(seq, (lang, source))| stable_key("code.wrap", source, lang, seq))
            .collect();
        let shape = Shape::of(&Msg::assistant(text), false, false);
        let got: Vec<String> = shape
            .codes
            .iter()
            .map(|code| code.key.to_string())
            .collect();
        assert_eq!(got.len(), 2);
        assert_eq!(got, want);
    }
}
