//! Metrics of the chat transcript: markdown block spacing, inline code chips and fenced code
//! blocks, and the token and cost figures of a turn.

use crate::state::{BreakTotal, Msg, UsageParts};
use crate::theme_tokens::{SPACE_2XS, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{format_tokens, text_width_px};
use crate::view::theme::ICON_LG;
use crate::view::theme::{FS_SMALL, dim, edges};
use crate::view::widgets::is_hovered;
use lumen_i18n::Arg;

/// Body line height as a multiple of the body font size (`leading-relaxed` 1.5).
pub(super) const BODY_LINE_HEIGHT_RATIO: f32 = 1.5;
/// Prose lane inset from the message width and its minimum width (px).
pub(super) const LANE_INSET_PX: f32 = 24.0;
pub(super) const LANE_MIN_W_PX: f32 = 60.0;
/// Horizontal reserve for a block's border when fitting its content width.
pub(super) const BLOCK_BORDER_INSET_PX: f32 = 2.0;

/// Bottom margin after every markdown block (`mb-2.5`, NativeChatMarkdown.tsx).
pub(super) const BLOCK_MARGIN_PX: f32 = 10.0;
/// Heading vertical spacing (`mt-5 mb-2.5`, NativeChatMarkdown.tsx:163).
pub(super) const HEADING_MARGIN_PX: f32 = 10.0;
/// Heading scale and `leading-tight` (native-chat-markdown.css:15-25).
pub(super) const HEADING_H1_EM: f32 = 1.2857143;
pub(super) const HEADING_H2_EM: f32 = 1.1428571;
pub(super) const HEADING_H3_EM: f32 = 1.0714286;
pub(super) const HEADING_LINE_HEIGHT_RATIO: f32 = 1.25;
/// Heading wraps slightly narrower than the lane (`max-w` 88%).
pub(super) const HEADING_WIDTH_RATIO: f32 = 0.88;

/// Bullet / number marker lane and `gap-2` before the item text (NativeChatMarkdown.tsx).
pub(super) const LIST_MARKER_W_PX: f32 = 12.0;
pub(super) const LIST_MARKER_GAP_PX: f32 = SPACE_MD;
/// `space-y-0.75` between list items (NativeChatMarkdown.tsx:190).
pub(super) const LIST_ITEM_GAP_PX: f32 = 3.0;

/// Quote `my-3 border-s-2 ps-3` (comment-markdown-element-renderers.tsx:321).
pub(super) const QUOTE_MARGIN_PX: f32 = 12.0;
/// Text starts 14px right of the quote edge (2px border + 12px padding).
pub(super) const QUOTE_TEXT_INSET_PX: f32 = 14.0;
pub(super) const QUOTE_TEXT_GAP_PX: f32 = SPACE_XL;
pub(super) const QUOTE_BAR_W_PX: f32 = 2.0;
pub(super) const QUOTE_BAR_RADIUS_PX: f32 = 1.0;
pub(super) const QUOTE_PAD_Y_PX: f32 = 0.0;
pub(super) const QUOTE_VERTICAL_INSET_PX: f32 = 0.0;

/// Fenced code block geometry (NativeChatCodeBlock.tsx:62-129).
pub(super) const CODE_FONT_PX: f32 = 12.0;
pub(super) const CODE_ROW_H_PX: f32 = 16.0;
pub(super) const CODE_HEADER_H_PX: f32 = 30.0;
pub(super) const CODE_BORDER_PX: f32 = 1.0;
/// Floating actions column of an untagged block (`mr-17` = 68px).
pub(super) const CODE_FLOATING_ACTIONS_W_PX: f32 = 68.0;
/// `<pre>` insets: `px-3.5 pt-0.5 pb-3` under a header, `p-3 pr-1.5` without one.
pub(super) const CODE_PAD_X_PX: f32 = 14.0;
pub(super) const CODE_PAD_TOP_PX: f32 = SPACE_2XS;
pub(super) const CODE_PAD_BOTTOM_PX: f32 = SPACE_XL;
pub(super) const CODE_PAD_START_PX: f32 = SPACE_XL;
pub(super) const CODE_PAD_END_PX: f32 = SPACE_SM;
/// Minimum width of a code block or scrolled row.
pub(super) const CODE_MIN_W_PX: f32 = 40.0;
/// `my-3` margin collapse with the previous block.
pub(super) const CODE_MARGIN_PX: f32 = 12.0;
/// Header action buttons: two 24px boxes with a 2px gap, inset 6px (`top-1.5 right-1.5`).
pub(super) const CODE_ACTION_BTN_PX: f32 = 28.0;
pub(super) const CODE_ACTION_GAP_PX: f32 = SPACE_2XS;
pub(super) const CODE_ACTIONS_W_PX: f32 = 50.0;
pub(super) const CODE_ACTION_INSET_PX: f32 = 6.0;
pub(super) const CODE_ACTION_ICON_PX: f32 = ICON_LG;
/// Overflow test slack (px).
pub(super) const CODE_OVERFLOW_EPS_PX: f32 = 0.5;
/// Header row `h-7.5 px-3 gap-2` (`NativeChatCodeBlock.tsx`).
pub(super) const CODE_HEADER_PAD_X_PX: f32 = SPACE_XL;
pub(super) const CODE_HEADER_GAP_PX: f32 = SPACE_MD;
/// Monospace advance as a fraction of the code font size (calibrated against Menlo 12px).
pub(super) const CODE_CHAR_WIDTH_RATIO: f32 = 0.605;
/// Minimum characters per unwrapped code row before wrapping.
pub(super) const CODE_MIN_CHARS: f32 = 16.0;

/// Inline `code` chip: 12/13 of the surrounding text size, 12px width overhead, 5px left inset.
pub(super) const INLINE_CODE_SIZE_RATIO: f32 = 12.0 / 13.0;

/// Inline code size for a surrounding text `size`, snapped to a whole pixel so it stays on the
/// type scale (11px in 12px table cells, 12px in 13px prose).
pub(super) fn inline_code_size(size: f32) -> f32 {
    (size * INLINE_CODE_SIZE_RATIO).round()
}
pub(super) const INLINE_CODE_EXTRA_W_PX: f32 = 12.0;
pub(super) const INLINE_CODE_PAD_X_PX: f32 = 5.0;
pub(super) const INLINE_CODE_MIN_W_PX: f32 = 18.0;
/// Semibold advance slack and minimum run width in `rich_line`.
pub(super) const INLINE_BOLD_SLACK_PX: f32 = 0.6;
pub(super) const INLINE_MIN_RUN_W_PX: f32 = 2.0;
/// Minimum width of a painted line box.
pub(super) const INLINE_MIN_LINE_W_PX: f32 = 20.0;
/// Minimum wrap width as a multiple of the font size.
pub(super) const INLINE_MIN_WRAP_EM: f32 = 2.0;

/// A price in dollars, with more places below a cent.
pub(in crate::view) fn format_usd(cost: f64) -> String {
    if cost > 0.0 && cost < 0.01 {
        format!("${cost:.4}")
    } else {
        format!("${cost:.2}")
    }
}

/// Why requests missed the cache, in plain words.
pub(in crate::view) fn miss_reason(cause: &str) -> String {
    tr(match cause {
        "model" => "shake.break.model",
        "tools" => "shake.break.tools",
        "system" => "shake.break.system",
        "reasoning" => "shake.break.reasoning",
        "history" => "shake.break.history",
        _ => "shake.break.expired",
    })
}

/// What an avoidable miss cost, when the provider said enough to tell.
pub(in crate::view) fn miss_cost(miss: &BreakTotal) -> Option<String> {
    (miss.avoidable() && miss.extra_usd > 0.0).then(|| {
        tr_args(
            "shake.cost.miss_cost",
            &[("cost", Arg::Str(&format_usd(miss.extra_usd)))],
        )
    })
}

/// The five numbers with their names, in the order they are billed.
pub(in crate::view) fn five_numbers(parts: UsageParts) -> [(String, String); 5] {
    [
        (tr("shake.cost.input"), format_tokens(parts.input)),
        (tr("shake.cost.cache_read"), format_tokens(parts.cache_read)),
        (
            tr("shake.cost.cache_write"),
            format_tokens(parts.cache_write),
        ),
        (tr("shake.cost.output"), format_tokens(parts.output)),
        (tr("shake.cost.aux"), parts.aux_calls.to_string()),
    ]
}

/// The five numbers on one line.
pub(in crate::view) fn five_numbers_line(parts: UsageParts) -> String {
    five_numbers(parts)
        .map(|(name, value)| format!("{name} {value}"))
        .join(" · ")
}

/// The quiet usage figure beside a reply's actions: one summary that opens into the five numbers
/// under the pointer or when pressed. Its label is always the whole line, so keyboard and screen
/// reader users get the numbers too. `shown` is false while the row's actions are hidden.
/// `None` for a reply that recorded no usage.
pub(super) fn turn_usage(state: &State, msg: &Msg, key: String, shown: bool) -> Option<(El, f32)> {
    let parts = UsageParts::of(msg)?;
    let mut full = five_numbers_line(parts);
    // The price leads: a narrow row cuts the line at its end.
    if parts.cost_usd > 0.0 {
        full = format!("{} · {full}", format_usd(parts.cost_usd));
    }
    for note in msg.usage_detail.iter().flat_map(|d| &d.cache_breaks) {
        full = format!("{full} · {}", miss_reason(&note.cause));
    }
    let expanded = state.is_detail_expanded(&key);
    let hovered = is_hovered(state, &key);
    let open = expanded || hovered;
    // A keyboard user reaches the line without the pointer that reveals the row.
    let focused = state.keyboard_focused_key() == Some(key.as_str());
    let text = if open {
        full.clone()
    } else {
        tr_args(
            "shake.cost.summary",
            &[
                ("tokens", Arg::Str(&format_tokens(parts.total()))),
                ("percent", Arg::Str(&parts.reused_percent().to_string())),
            ],
        )
    };
    let width = text_width_px(&text, FS_SMALL, false).ceil() + 1.0;
    // The opened line takes what is left of the row and ends in "…" when the pane is narrow.
    let lane = if open {
        Size::Grow(1.0)
    } else {
        Size::Fixed(width)
    };
    let color = if shown || open || focused {
        dim()
    } else {
        Color::TRANSPARENT
    };
    let detail_key = key.clone();
    let item = El::text(text, FS_SMALL, color)
        .ellipsis()
        .key(key)
        .role("button")
        .label(full)
        .checked(expanded)
        .focusable(true)
        .on_press(move |s: &mut State| s.toggle_details(detail_key.clone()))
        // A 24px press target with the line centred in it.
        .padding(edges(0.0, SPACE_XS, 0.0, SPACE_XS))
        .size(lane, Size::Fixed(24.0));
    Some((item, width))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_framework::NodeKind;

    #[test]
    fn the_turn_summary_opens_under_the_pointer_or_when_pressed_and_is_labelled() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-view", "turn-usage");
        let mut state = State::new_with_data_dir(dir.join("data"));
        let mut msg = Msg::assistant("done");
        msg.tokens = 1_000;
        msg.cached_tokens = 600;
        msg.usage_detail = Some(Box::default());
        let key = "msg.act.0.s.usage";
        let draw =
            |state: &State| turn_usage(state, &msg, key.to_owned(), true).expect("recorded usage");
        let (closed, narrow) = draw(&state);
        let full = five_numbers_line(UsageParts::of(&msg).expect("parts"));
        assert_eq!(closed.label.as_deref(), Some(full.as_str()));
        assert!(closed.focusable);
        state.set_hover(Some(key.to_owned()));
        assert!(draw(&state).1 > narrow);
        state.set_hover(None);
        state.toggle_details(key.to_owned());
        assert!(draw(&state).1 > narrow);
        state.toggle_details(key.to_owned());
        let color = |state: &State| {
            let (line, _) = turn_usage(state, &msg, key.to_owned(), false).expect("recorded");
            match &line.kind {
                NodeKind::Text(text) => Some(text.color),
                _ => None,
            }
        };
        assert_eq!(color(&state), Some(Color::TRANSPARENT));
        state.on_focus_key(Some(key));
        assert_eq!(color(&state), Some(dim()));
        state.on_focus_key(None);
        let silent = Msg::assistant("old");
        assert!(turn_usage(&state, &silent, "k".to_owned(), true).is_none());
    }
}
