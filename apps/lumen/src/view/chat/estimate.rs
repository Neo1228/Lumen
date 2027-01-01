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
use crate::view::theme::{FS_BODY as BODY, FS_SMALL as LABEL, FS_SMALL as SMALL};
use crate::view::widgets::META_TOGGLE_H;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

mod blocks;
mod builder;
mod calibration;
mod text_measure;

pub(super) use blocks::Wraps;
use blocks::{
    Cell2, Code, Lane, Run, Table, bullet_item, is_table_separator, ordered_item, push_row,
    split_row,
};
use builder::Builder;
pub(super) use calibration::Calibration;
use text_measure::{ASCII_13, Ink, ink, ink_words, lines_in, mono_px, plain_ink, wrap_words};
#[cfg(test)]
use text_measure::{glyph, without_link_targets};
use crate::view::theme::{LINE_H_BODY};

/// Monospace advance at 12 px (and of a CJK glyph in a code row): Menlo on macOS,
/// embedded JetBrains Mono elsewhere.
#[cfg(target_os = "macos")]
const MONO_12: f32 = 7.225;
#[cfg(not(target_os = "macos"))]
const MONO_12: f32 = 7.2;
const MONO_WIDE_12: f32 = 12.0;
/// Inline `code` chip padding (`span_width`).
const CHIP_PAD: f32 = INLINE_CODE_EXTRA_W_PX;

const LINE_H: f32 = LINE_H_BODY;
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
    /// Collapsed long user prompt: the body clamps at its height cap and adds its fold button.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::theme::{FS_BODY, FS_SMALL};
    use crate::view::text::{mono_width, text_width};

    #[test]
    fn the_glyph_table_matches_the_embedded_font() {
        // The estimate hard-codes advances: a font change must fail here, not drift silently.
        let advance = |ch: char, mono: bool| {
            let run = ch.to_string().repeat(40);
            if mono {
                mono_width(&run, FS_SMALL) / 40.0
            } else {
                text_width(&run, FS_BODY, false) / 40.0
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
        // 12 top margin + (2 border + 28 header + 14 padding + 2 rows) + 12 + 22 spacer.
        assert_eq!(
            parts.fixed,
            12.0 + 2.0 + 28.0 + 14.0 + 2.0 * 16.0 + 12.0 + 22.0
        );
        // A row wider than the lane reserves the 12 px scroll track.
        let wide = Msg::assistant(format!("```rust\n{}\n```", "x".repeat(400)));
        let shape = Shape::of(&wide, false, false);
        assert_eq!(
            shape.parts(760.0, false, &|_| false).fixed,
            12.0 + 2.0 + 28.0 + 14.0 + CODE_ROW_H + TRACK + 12.0 + 22.0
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
        let dir = lumen_common::testutil::temp_dir("estimate-keys");
        let state = crate::state::State::new_with_data_dir(dir.to_path_buf());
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
