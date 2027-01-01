//! Fenced code blocks of a message: header actions, wrapped or horizontally scrolled body.
//!
//! A block's display rows are laid out once per content (and, while it streams, extended by what
//! it gained); a frame builds only the rows in view.

use crate::icons::{self, AppIcon};
use crate::state::{Msg, RoleKind};
use crate::view::chat::blocks::MarkdownCtx;
use crate::view::chat::code::{
    STABLE_KEY_SEED, Table, block, code_fence_language_label, code_line_width,
    code_segment_boundaries, code_segments_el, highlight_code_line, segments, stable_key_feed,
    stable_key_from,
};
use crate::view::chat::metrics::{
    BLOCK_BORDER_INSET_PX, CODE_ACTION_BTN_PX, CODE_ACTION_GAP_PX, CODE_ACTION_ICON_PX,
    CODE_ACTION_INSET_PX, CODE_ACTIONS_W_PX, CODE_BORDER_PX, CODE_CHAR_WIDTH_RATIO,
    CODE_FLOATING_ACTIONS_W_PX, CODE_FONT_PX, CODE_HEADER_GAP_PX, CODE_HEADER_H_PX,
    CODE_HEADER_PAD_X_PX, CODE_MIN_CHARS, CODE_MIN_W_PX, CODE_OVERFLOW_EPS_PX, CODE_PAD_BOTTOM_PX,
    CODE_PAD_END_PX, CODE_PAD_START_PX, CODE_PAD_TOP_PX, CODE_PAD_X_PX, CODE_ROW_H_PX,
};
use crate::view::chat::select::{self, LineMeta};
use crate::view::chat::window::{Column, Items, MemoKey, MemoKind, Span, memo};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::wrap_code_line;
use crate::view::theme::{
    FS_CAPTION, LINE_H_SMALL, RADIUS_MD, code_bg, code_border, dim, edges, muted, over,
};
use crate::view::widgets::{blank, fixed_label, is_hovered, spacer};
use std::cell::RefCell;
use std::rc::Rc;

/// Horizontal scroll lane: the 12px track reserved while text overflows.
pub(super) const SCROLLBAR_STRIP: f32 = 12.0;

/// Sources shorter than this are laid out from scratch: extending them would save nothing.
const EXTEND_BYTES: usize = 4 * 1024;
/// Streaming blocks followed at once.
const STREAMS: usize = 4;

/// What a block's source alone decides: the copy text and the hash its element keys end.
struct Source {
    text: Rc<str>,
    hash: u64,
}

/// One drawn row and where it starts in the block's plain text.
#[derive(Clone)]
struct CodeRow {
    text: Rc<str>,
    /// The source line the row is part of, and the byte of that line it starts at.
    line: usize,
    byte: usize,
    start: usize,
}

/// Where the complete lines of a source end, so a longer source carries on from there.
#[derive(Clone, Copy, Default)]
struct Settled {
    bytes: usize,
    rows: usize,
    chars: usize,
    lines: usize,
    widest: f32,
}

/// The display rows of a source at one wrap width.
struct Rows {
    source: Rc<str>,
    rows: Vec<CodeRow>,
    /// Widest row (only measured while unwrapped).
    widest: f32,
    settled: Settled,
}

impl Rows {
    /// Lay `source` out, keeping what `before` (a prefix of it) already did. `wrap` is the row
    /// length in characters, `None` while the block scrolls sideways.
    fn build(source: &str, lang: &str, wrap: Option<usize>, before: Option<&Self>) -> Self {
        let mut settled = before.map_or_else(Settled::default, |before| before.settled);
        let mut rows: Vec<CodeRow> =
            before.map_or_else(Vec::new, |before| before.rows[..settled.rows].to_vec());
        let mut chars = settled.chars;
        let mut widest = settled.widest;
        let mut done = settled.bytes;
        let mut number = settled.lines;
        for segment in source[done..].split_inclusive('\n') {
            let complete = segment.ends_with('\n');
            let line = segment.strip_suffix('\n').unwrap_or(segment);
            // As `str::lines`: a carriage return only goes with the line feed after it.
            let (line, returned) = match line.strip_suffix('\r') {
                Some(line) if complete => (line, 1),
                _ => (line, 0),
            };
            // Shown before wrapping so the rows are sized for what is drawn; copy keeps the
            // source.
            let shown = lumen_core::visible::reveal(line);
            let mut at = chars;
            let mut byte = 0;
            let mut add = |text: &str| {
                if wrap.is_none() {
                    widest = widest.max(code_line_width(text, lang, CODE_FONT_PX));
                }
                rows.push(CodeRow {
                    text: text.into(),
                    line: number,
                    byte,
                    start: at,
                });
                byte += text.len();
                at += text.chars().count();
            };
            match wrap {
                Some(max) => wrap_code_line(&shown, max).iter().for_each(|row| add(row)),
                None => add(&shown),
            }
            chars = at + returned + usize::from(complete);
            done += segment.len();
            number += usize::from(complete);
            if complete {
                settled = Settled {
                    bytes: done,
                    rows: rows.len(),
                    chars,
                    lines: number,
                    widest,
                };
            }
        }
        if rows.is_empty() {
            rows.push(CodeRow {
                text: "".into(),
                line: 0,
                byte: 0,
                start: 0,
            });
        }
        Self {
            source: source.into(),
            rows,
            widest,
            settled,
        }
    }
}

thread_local! {
    /// The newest long sources and their rows, so a streamed block carries on from them.
    static SOURCES: RefCell<Vec<Rc<Source>>> = const { RefCell::new(Vec::new()) };
    static ROWS: RefCell<Vec<(u64, Rc<Rows>)>> = const { RefCell::new(Vec::new()) };
}

fn source_state(source: &str) -> Rc<Source> {
    let key = MemoKey::new(MemoKind::CodeKeys, [source], &[]);
    memo(key, source.len() + 64, || {
        SOURCES.with(|streams| {
            let mut streams = streams.borrow_mut();
            let slot = streams
                .iter()
                .position(|before| source.starts_with(&*before.text));
            let before = slot.map(|at| streams.remove(at));
            let hash = match &before {
                Some(before) => {
                    stable_key_feed(before.hash, source.bytes().skip(before.text.len()))
                }
                None => stable_key_feed(STABLE_KEY_SEED, source.bytes()),
            };
            let state = Source {
                text: source.into(),
                hash,
            };
            if source.len() >= EXTEND_BYTES {
                if streams.len() >= STREAMS {
                    streams.remove(0);
                }
                streams.push(Rc::new(Source {
                    text: Rc::clone(&state.text),
                    hash,
                }));
            }
            state
        })
    })
}

fn code_rows(source: &str, lang: &str, wrap: Option<usize>) -> Rc<Rows> {
    let width = wrap.map_or(0, |max| max as u64 + 1);
    let key = MemoKey::new(MemoKind::Code, [source, lang], &[width]);
    memo(key, source.len() * 3 + 64, || {
        let stream = MemoKey::new(MemoKind::Code, [lang], &[width]).params_hash();
        ROWS.with(|streams| {
            let mut streams = streams.borrow_mut();
            let slot = streams.iter().position(|(params, before)| {
                *params == stream && source.starts_with(&*before.source)
            });
            let before = slot.map(|at| streams.remove(at).1);
            let rows = Rows::build(source, lang, wrap, before.as_deref());
            if source.len() < EXTEND_BYTES {
                return rows;
            }
            if streams.len() >= STREAMS {
                streams.remove(0);
            }
            streams.push((
                stream,
                Rc::new(Rows {
                    source: Rc::clone(&rows.source),
                    rows: rows.rows.clone(),
                    widest: rows.widest,
                    settled: rows.settled,
                }),
            ));
            rows
        })
    })
}

thread_local! {
    static QUIET_HEADERS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Build code blocks whose tagged headers keep wrap and copy back until the pointer or the
/// keyboard is on the block, as untagged blocks do (the notebook page).
pub(in crate::view) fn quiet_headers<R>(build: impl FnOnce() -> R) -> R {
    let before = QUIET_HEADERS.replace(true);
    let out = build();
    QUIET_HEADERS.set(before);
    out
}

/// The chat message a block belongs to. State kept for a block (wrap, copy feedback, focus) is
/// keyed by it, so it holds while the block grows and when notes are added above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::view) struct Owner {
    /// Hash of the session id: what stored state is kept under.
    session: u64,
    /// Where the session is in the list: what element keys carry, the same in every run.
    place: usize,
    /// How many prompts and replies came before the message. Notes and compaction summaries do
    /// not count, so adding or dropping one moves nothing.
    message: usize,
}

impl Owner {
    pub(in crate::view) fn new(session: u64, place: usize, message: usize) -> Self {
        Self {
            session,
            place,
            message,
        }
    }

    /// The number [`Owner::new`] takes for the message after `before`.
    pub(in crate::view) fn ordinal(before: &[Msg]) -> usize {
        before
            .iter()
            .filter(|msg| msg.role != RoleKind::System)
            .count()
    }
}

/// The element key of kind `kind` for the `seq`th fenced block: of its message in the chat, else
/// of its own text.
fn element_key(kind: &str, owner: Option<Owner>, hash: u64, lang: &str, seq: usize) -> String {
    match owner {
        Some(owner) => format!("{kind}.chat.{}.{}.{seq}", owner.place, owner.message),
        None => stable_key_from(kind, hash, lang, seq),
    }
}

/// The `code.wrap` state key of the `seq`th fenced block of a chat message.
pub(in crate::view) fn wrap_key(session: u64, message: usize, seq: usize) -> String {
    format!("code.wrap.{session:x}.{message}.{seq}")
}

/// The keys of one block.
struct BlockKeys {
    copy: String,
    wrap: String,
    /// Where the wrap choice is stored.
    wrap_state: String,
    block: String,
}

/// A fenced block: language header (when tagged), wrapped or clipped source rows and the
/// wrap/copy actions. `seq` numbers the block among its message's code blocks; only what `span`
/// (block coordinates) touches is built.
pub(super) fn code_block_items(
    ctx: &MarkdownCtx<'_>,
    lang: &str,
    source: &str,
    seq: usize,
    prev_margin: f32,
    span: Span,
) -> Items {
    let state = ctx.state;
    let code_size = CODE_FONT_PX;
    // The wrap button switches between wrapped lines and a horizontal scroller; blocks start
    // unwrapped and the state set holds the blocks switched to wrapped.
    let shared = source_state(source);
    let wrap_state = match ctx.owner {
        Some(owner) => wrap_key(owner.session, owner.message, seq),
        None => stable_key_from("code.wrap", shared.hash, lang, seq),
    };
    // A fenced language gets a 28px header with a 12px faint sans label and 24px icon actions, then
    // the code with 14px sides, 2px above and 12px below on 16px rows. No language: no header, 12px
    // insets, room at the right for the actions, which float 6px from the top right corner. The
    // code padding scrolls with its content. Borders paint without taking layout space, so the 1px
    // border is added to the insets below.
    let has_header = !lang.trim().is_empty();
    let row_h = CODE_ROW_H_PX;
    let box_w = (ctx.chat_w - BLOCK_BORDER_INSET_PX).max(CODE_MIN_W_PX);
    let (scroll_w, pad) = if has_header {
        (
            box_w,
            edges(
                CODE_PAD_X_PX,
                CODE_PAD_TOP_PX,
                CODE_PAD_X_PX,
                CODE_PAD_BOTTOM_PX,
            ),
        )
    } else {
        (
            (box_w - CODE_FLOATING_ACTIONS_W_PX).max(CODE_MIN_W_PX),
            edges(
                CODE_PAD_START_PX,
                CODE_PAD_START_PX,
                CODE_PAD_END_PX,
                CODE_PAD_BOTTOM_PX,
            ),
        )
    };
    let code_chars = (((scroll_w - pad.left - pad.right) / (code_size * CODE_CHAR_WIDTH_RATIO))
        .max(CODE_MIN_CHARS)) as usize;
    // A block holding the active find match is drawn wrapped when the match could otherwise be
    // off to the side.
    let wrapped = state.code_wrap(&wrap_state)
        || ctx.focus.get().is_some()
            && code_rows(source, lang, None).widest > scroll_w - pad.left - pad.right;
    let layout = code_rows(source, lang, wrapped.then_some(code_chars));
    let count = layout.rows.len();
    let line_count = count as f32;
    let content_w = if wrapped {
        scroll_w - pad.left - pad.right
    } else {
        layout.widest.max(scroll_w - pad.left - pad.right)
    };
    // Chromium reserves the 12px sleek track below the padding only while the text overflows.
    let overflows = pad.left + content_w + pad.right > scroll_w + CODE_OVERFLOW_EPS_PX;
    let strip = if overflows { SCROLLBAR_STRIP } else { 0.0 };
    let scroll_h = pad.top + line_count * row_h + pad.bottom + strip;
    let header_h = if has_header { CODE_HEADER_H_PX } else { 0.0 };
    let code_h = 2.0 * CODE_BORDER_PX + header_h + scroll_h;
    let keys = BlockKeys {
        copy: element_key("code.copy", ctx.owner, shared.hash, lang, seq),
        wrap: element_key("code.wrap", ctx.owner, shared.hash, lang, seq),
        wrap_state,
        block: element_key("code.block", ctx.owner, shared.hash, lang, seq + 1),
    };
    let scroll_key = element_key("code.scroll", ctx.owner, shared.hash, lang, seq + 2);
    let margin = ctx.wide_margin();
    let mut items = Column::new(span);
    if prev_margin < margin {
        items.push(margin - prev_margin, |_| blank(margin - prev_margin));
    }
    let code_item = items.len();
    let live = ctx.live;
    items.push(code_h, |seen| {
        let actions =
            code_block_actions(state, Rc::clone(&shared.text), &keys, wrapped, has_header);
        // Where the first row sits inside the block.
        let first_y = CODE_BORDER_PX + header_h + pad.top;
        let shown = seen.rows(first_y, row_h, count);
        // Only what is drawn is coloured.
        let colours = (!shown.is_empty())
            .then(|| block(lang, source, live))
            .flatten();
        // Selection geometry: a line is addressable only while the block is not scrolled
        // sideways.
        if select::enabled() && (wrapped || !overflows) {
            record_rows(&layout.rows, (lang, colours.as_ref()), shown.clone(), |n| {
                (code_item, first_y + n as f32 * row_h, row_h, 1.0 + pad.left)
            });
        }
        let mut lines_col = col()
            .size(Size::Fixed(content_w), Size::Fixed(line_count * row_h))
            .gap(0.0);
        if shown.start > 0 {
            lines_col = lines_col.child(blank(shown.start as f32 * row_h));
        }
        for row in &layout.rows[shown.clone()] {
            let pieces = row_segments(row, lang, colours.as_ref());
            lines_col = lines_col.child(code_segments_el(pieces, code_size, row_h));
        }
        if shown.end < count {
            lines_col = lines_col.child(blank((count - shown.end) as f32 * row_h));
        }
        let block = code_box(
            lang,
            actions,
            lines_col,
            CodeFrame {
                block_key: keys.block,
                scroll_key,
                box_w,
                scroll_w,
                scroll_h,
                content_w,
                code_h,
                pad,
            },
        );
        // Rows that are not built are not there to read: the block says all of itself.
        if shown.len() < count {
            block.label(shared.text.to_string())
        } else {
            block
        }
    });
    items.push(margin, |_| blank(margin));
    items.finish()
}

/// One row's coloured pieces: from tree-sitter where it has read the line, else the tokenizer.
fn row_segments(row: &CodeRow, lang: &str, colours: Option<&Table>) -> Vec<(String, Color)> {
    match colours.and_then(|table| table.get(row.line)?.as_ref()) {
        Some(line) => segments(lang, &row.text, row.byte, line),
        None => highlight_code_line(&row.text, lang),
    }
}

/// Report the rows `shown` for selection. A row's chars are its plain text, so its offsets are
/// known without matching it.
fn record_rows(
    rows: &[CodeRow],
    (lang, colours): (&str, Option<&Table>),
    shown: std::ops::Range<usize>,
    at: impl Fn(usize) -> (usize, f32, f32, f32),
) {
    for n in shown {
        let Some(row) = rows.get(n) else {
            break;
        };
        if row.text.is_empty() {
            continue;
        }
        let edges = code_segment_boundaries(&row_segments(row, lang, colours), CODE_FONT_PX);
        let (item, dy, h, dx) = at(n);
        select::record(LineMeta {
            item,
            dy,
            h,
            dx,
            msg: 0,
            start: row.start,
            len: edges.len() - 1,
            edges,
        });
    }
}

/// The measured boxes of a block.
struct CodeFrame {
    block_key: String,
    scroll_key: String,
    box_w: f32,
    scroll_w: f32,
    scroll_h: f32,
    content_w: f32,
    code_h: f32,
    pad: Edges,
}

/// The bordered box: header (or floating actions) over the scrolled rows.
fn code_box(lang: &str, actions: El, lines_col: El, frame: CodeFrame) -> El {
    let CodeFrame {
        block_key,
        scroll_key,
        box_w,
        scroll_w,
        scroll_h,
        content_w,
        code_h,
        pad,
    } = frame;
    let has_header = !lang.trim().is_empty();
    let scroller = col()
        .key(scroll_key)
        .scroll_x()
        .scroll_content_width(content_w)
        .size(Size::Fixed(scroll_w), Size::Fixed(scroll_h))
        .padding(pad)
        .gap(0.0)
        .child(lines_col);
    let mut code_col = col()
        .key(block_key)
        .size(Size::Grow(1.0), Size::Fixed(code_h))
        .fill(code_bg())
        .border(over(code_border(), code_bg()), CODE_BORDER_PX)
        .radius(RADIUS_MD)
        .clip_rounded() // `overflow-hidden`
        .padding(Edges::all(CODE_BORDER_PX))
        .gap(0.0);
    if has_header {
        let label = code_fence_language_label(lang);
        code_col = code_col
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(CODE_HEADER_H_PX))
                    .padding(Edges::xy(CODE_HEADER_PAD_X_PX, 0.0))
                    .align(Align::Center)
                    .gap(CODE_HEADER_GAP_PX)
                    .child(fixed_label(
                        &label.to_uppercase(),
                        FS_CAPTION,
                        muted(),
                        LINE_H_SMALL,
                    ))
                    .child(spacer())
                    .child(actions),
            )
            .child(scroller);
    } else {
        // `absolute right-1.5 top-1.5`, 50px of actions, inside the border.
        code_col = code_col.child(scroller).child(actions.absolute(
            box_w - CODE_ACTIONS_W_PX - CODE_ACTION_INSET_PX,
            CODE_ACTION_INSET_PX,
        ));
    }
    code_col
}

/// Copy text normalized to the platform's line endings.
fn platform_line_endings(text: &str) -> String {
    let lf = text.replace("\r\n", "\n");
    if cfg!(windows) {
        lf.replace('\n', "\r\n")
    } else {
        lf
    }
}

/// The wrap-toggle and copy buttons of a code block, 2px apart, wrap first.
fn code_block_actions(
    state: &State,
    source: Rc<str>,
    keys: &BlockKeys,
    wrapped: bool,
    has_header: bool,
) -> El {
    let (copy_key, wrap_key, block_key) =
        (keys.copy.clone(), keys.wrap.clone(), keys.block.as_str());
    let copy_hovered = is_hovered(state, &copy_key);
    let wrap_hovered = is_hovered(state, &wrap_key);
    let copy_copied = state.copy_feedback(&copy_key);
    // The floating actions of an untagged block appear while the block or a button is hovered. A
    // hidden button stays hit-testable so hovering it keeps it shown.
    let keyboard_focus = state.keyboard_focused_key();
    let focus_within = keyboard_focus
        .is_some_and(|focused| focused == block_key || focused == copy_key || focused == wrap_key);
    let actions_visible = (has_header && !QUIET_HEADERS.get())
        || copy_hovered
        || wrap_hovered
        || copy_copied
        || focus_within
        || is_hovered(state, block_key);
    // 24px icon buttons: faint glyph, accent fill on hover, and the wrap button also takes the
    // accent fill while it is on.
    let action_button =
        |key: String, label: &str, icon: AppIcon, hovered: bool, pressed: bool| -> El {
            // A hidden (untagged, not hovered) action draws nothing: no fill either.
            let filled = actions_visible && (hovered || pressed);
            crate::view::widgets::press::Pressable::new(key, label)
                .frame(row())
                .pressed(pressed)
                .size(
                    Size::Fixed(CODE_ACTION_BTN_PX),
                    Size::Fixed(CODE_ACTION_BTN_PX),
                )
                .fill(if filled {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
                .center()
                .child(El::icon(
                    icons::svg(icon),
                    CODE_ACTION_ICON_PX,
                    if !actions_visible {
                        Color::TRANSPARENT
                    } else if filled {
                        t().text
                    } else {
                        dim()
                    },
                ))
        };
    let feedback_key = copy_key.clone();
    let copy_button = action_button(
        copy_key,
        &tr("chat.code.copy"),
        if copy_copied {
            AppIcon::Check
        } else {
            AppIcon::Copy
        },
        copy_hovered,
        copy_copied,
    )
    .on_press(move |s: &mut State| {
        s.copy_with_feedback(&platform_line_endings(&source), "code", &feedback_key);
    });
    let toggle_key = keys.wrap_state.clone();
    let wrap_label = if wrapped {
        tr("chat.code.disable_wrap")
    } else {
        tr("chat.code.wrap")
    };
    let wrap_button = action_button(
        wrap_key,
        &wrap_label,
        AppIcon::WrapText,
        wrap_hovered,
        wrapped,
    )
    .on_press(move |s: &mut State| s.toggle_code_wrap(&toggle_key));
    row()
        .size(
            Size::Fixed(CODE_ACTIONS_W_PX),
            Size::Fixed(CODE_ACTION_BTN_PX),
        )
        .gap(CODE_ACTION_GAP_PX)
        .align(Align::Center)
        .child(wrap_button)
        .child(copy_button)
}
