//! Fenced code blocks of a message: header actions, wrapped or horizontally scrolled body.

use crate::icons::{self, AppIcon};
use crate::view::chat::blocks::MarkdownCtx;
use crate::view::chat::code::{
    code_fence_language_label, code_line_el_sized, code_line_width, stable_key,
};
use crate::view::chat::metrics::{
    BLOCK_BORDER_INSET_PX, CODE_ACTION_BTN_PX, CODE_ACTION_GAP_PX, CODE_ACTION_ICON_PX,
    CODE_ACTION_INSET_PX, CODE_ACTIONS_W_PX, CODE_BORDER_PX, CODE_CHAR_WIDTH_RATIO,
    CODE_FLOATING_ACTIONS_W_PX, CODE_FONT_PX, CODE_HEADER_GAP_PX, CODE_HEADER_H_PX,
    CODE_HEADER_PAD_X_PX, CODE_MIN_CHARS, CODE_MIN_W_PX, CODE_OVERFLOW_EPS_PX, CODE_PAD_BOTTOM_PX,
    CODE_PAD_END_PX, CODE_PAD_START_PX, CODE_PAD_TOP_PX, CODE_PAD_X_PX, CODE_ROW_H_PX,
};
use crate::view::chat::select::{self, Aligner};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{mono_width, wrap_code_line};
use crate::view::theme::{LINE_H_SMALL, RADIUS_LG, code_bg, code_border, dim, edges, muted, over};
use crate::view::widgets::{blank, fixed_label, is_hovered, spacer};

/// Horizontal scroll lane: the 12px track reserved while text overflows.
pub(super) const SCROLLBAR_STRIP: f32 = 12.0;

/// A fenced block: language header (when tagged), wrapped or clipped source rows and the
/// wrap/copy actions. `seq` numbers the block among its message's code blocks.
pub(super) fn code_block_items(
    ctx: &MarkdownCtx<'_>,
    lang: &str,
    source: &str,
    seq: usize,
    prev_margin: f32,
) -> Vec<(f32, El)> {
    let state = ctx.state;
    let code_size = CODE_FONT_PX;
    // `NativeChatCodeBlock.tsx:100`: the wrap button flips `whitespace-pre-wrap` against
    // `overflow-x-auto`; blocks start unwrapped (a horizontal scroller) and the state set
    // holds the blocks switched to wrapped (`aria-pressed`).
    let wrap_key = stable_key("code.wrap", source, lang, seq);
    let wrapped = state.code_wrap(&wrap_key);
    // A fenced language gets a 30px header
    // (`h-7.5 px-3`) with a 12px faint sans label and 24px icon actions, then a `<pre>`
    // `px-3.5 pt-0.5 pb-3` with 16px rows (`--text-chat-code--line-height` 1/0.75 of
    // 12px). No language: no header, `<pre> mr-17 p-3 pr-1.5`, actions float at
    // `top-1.5 right-1.5`. The `<pre>` padding scrolls with its content. Lumen borders
    // paint without taking layout space, so the 1px border is added to the insets below.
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
    let mut code_lines: Vec<String> = Vec::new();
    // Shown before wrapping so the rows are sized for what is drawn; copy keeps `source`.
    let shown = lumen_core::visible::reveal(source);
    for line in shown.lines() {
        if wrapped {
            code_lines.extend(wrap_code_line(line, code_chars));
        } else {
            code_lines.push(line.to_owned());
        }
    }
    if code_lines.is_empty() {
        code_lines.push(String::new());
    }
    let line_count = code_lines.len() as f32;
    let content_w = if wrapped {
        scroll_w - pad.left - pad.right
    } else {
        code_lines
            .iter()
            .map(|line| code_line_width(line, lang, code_size))
            .fold(0.0_f32, f32::max)
            .max(scroll_w - pad.left - pad.right)
    };
    // Chromium reserves the 12px sleek track below the padding only while the text overflows.
    let overflows = pad.left + content_w + pad.right > scroll_w + CODE_OVERFLOW_EPS_PX;
    let strip = if overflows { SCROLLBAR_STRIP } else { 0.0 };
    let scroll_h = pad.top + line_count * row_h + pad.bottom + strip;
    let header_h = if has_header { CODE_HEADER_H_PX } else { 0.0 };
    let code_h = 2.0 * CODE_BORDER_PX + header_h + scroll_h;
    let copy_key = stable_key("code.copy", source, lang, seq);
    let block_key = stable_key("code.block", source, lang, seq + 1);
    let scroll_key = stable_key("code.scroll", source, lang, seq + 2);
    let actions = code_block_actions(
        state, source, copy_key, wrap_key, wrapped, has_header, &block_key,
    );
    let margin = ctx.wide_margin();
    // Selection geometry: a line is addressable only while the block is not scrolled sideways.
    if select::enabled() && (wrapped || !overflows) {
        let code_item = usize::from(prev_margin < margin);
        let mut aligner = Aligner::new(&shown, true);
        let cell = mono_width("0", code_size);
        for (n, line) in code_lines.iter().enumerate() {
            let ascii = line.is_ascii();
            select::record_text_line(
                &mut aligner,
                code_item,
                1.0 + header_h + pad.top + n as f32 * row_h,
                row_h,
                1.0 + pad.left,
                line,
                |prefix| {
                    if ascii {
                        cell * prefix.len() as f32
                    } else {
                        mono_width(prefix, code_size)
                    }
                },
            );
        }
    }
    let mut lines_col = col()
        .size(Size::Fixed(content_w), Size::Fixed(line_count * row_h))
        .gap(0.0);
    for line in code_lines {
        lines_col = lines_col.child(code_line_el_sized(&line, lang, code_size, row_h));
    }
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
        .radius(RADIUS_LG) // `rounded-lg` = --radius-lg = --radius (main.css:252)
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
                        11.0,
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
    let mut items = Vec::new();
    if prev_margin < margin {
        items.push((margin - prev_margin, blank(margin - prev_margin)));
    }
    items.push((code_h, code_col));
    items.push((margin, blank(margin)));
    items
}

/// Copy text normalized to the platform's line endings (`platformLineEndings`).
fn platform_line_endings(text: &str) -> String {
    let lf = text.replace("\r\n", "\n");
    if cfg!(windows) {
        lf.replace('\n', "\r\n")
    } else {
        lf
    }
}

/// The wrap-toggle and copy buttons of a code block (`flex items-center gap-0.5`: wrap first).
fn code_block_actions(
    state: &State,
    source: &str,
    copy_key: String,
    wrap_key: String,
    wrapped: bool,
    has_header: bool,
    block_key: &str,
) -> El {
    let copy_source = platform_line_endings(source);
    let copy_hovered = is_hovered(state, &copy_key);
    let wrap_hovered = is_hovered(state, &wrap_key);
    let copy_copied = state.copy_feedback(&copy_key);
    // `can-hover:opacity-0 group-hover/code:opacity-100` (NativeChatCodeBlock.tsx:124):
    // the floating actions of an untagged block appear while the block or a button is
    // hovered. A hidden button stays hit-testable so hovering it keeps it shown.
    let keyboard_focus = state.keyboard_focused_key();
    let focus_within = keyboard_focus
        .is_some_and(|focused| focused == block_key || focused == copy_key || focused == wrap_key);
    let actions_visible = has_header
        || copy_hovered
        || wrap_hovered
        || copy_copied
        || focus_within
        || is_hovered(state, block_key);
    // `size-6 rounded-md` icon buttons: faint glyph, `hover:bg-accent`, and the wrap
    // button also takes the accent fill while `aria-pressed`.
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
                    t().accent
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
                        t().accent_foreground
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
        s.copy_with_feedback(&copy_source, "code", &feedback_key);
    });
    let toggle_key = wrap_key.clone();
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
