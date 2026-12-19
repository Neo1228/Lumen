//! Metrics of the chat transcript: markdown block spacing, inline code chips and fenced code
//! blocks.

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
pub(super) const LIST_MARKER_GAP_PX: f32 = 8.0;
/// `space-y-0.75` between list items (NativeChatMarkdown.tsx:190).
pub(super) const LIST_ITEM_GAP_PX: f32 = 3.0;

/// Quote `my-3 border-s-2 ps-3` (comment-markdown-element-renderers.tsx:321).
pub(super) const QUOTE_MARGIN_PX: f32 = 12.0;
/// Text starts 14px right of the quote edge (2px border + 12px padding).
pub(super) const QUOTE_TEXT_INSET_PX: f32 = 14.0;
pub(super) const QUOTE_TEXT_GAP_PX: f32 = 12.0;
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
pub(super) const CODE_PAD_TOP_PX: f32 = 2.0;
pub(super) const CODE_PAD_BOTTOM_PX: f32 = 12.0;
pub(super) const CODE_PAD_START_PX: f32 = 12.0;
pub(super) const CODE_PAD_END_PX: f32 = 6.0;
/// Minimum width of a code block or scrolled row.
pub(super) const CODE_MIN_W_PX: f32 = 40.0;
/// `my-3` margin collapse with the previous block.
pub(super) const CODE_MARGIN_PX: f32 = 12.0;
/// Header action buttons: two 24px boxes with a 2px gap, inset 6px (`top-1.5 right-1.5`).
pub(super) const CODE_ACTION_BTN_PX: f32 = 24.0;
pub(super) const CODE_ACTION_GAP_PX: f32 = 2.0;
pub(super) const CODE_ACTIONS_W_PX: f32 = 50.0;
pub(super) const CODE_ACTION_INSET_PX: f32 = 6.0;
pub(super) const CODE_ACTION_ICON_PX: f32 = 14.0;
/// Overflow test slack (px).
pub(super) const CODE_OVERFLOW_EPS_PX: f32 = 0.5;
/// Header row `h-7.5 px-3 gap-2` (`NativeChatCodeBlock.tsx`).
pub(super) const CODE_HEADER_PAD_X_PX: f32 = 12.0;
pub(super) const CODE_HEADER_GAP_PX: f32 = 8.0;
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
