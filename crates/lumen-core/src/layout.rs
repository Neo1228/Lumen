//! Window-geometry constants shared by `State` (layout math) and the view.

pub const APP_HEADER_H: f32 = 36.0;
pub const STATUS_H: f32 = 24.0;
/// In-window menu bar height above the header while shown.
pub const MENU_BAR_H: f32 = 26.0;
pub const RAIL_W: f32 = 40.0;
pub const LEFT_SIDEBAR_MIN: f32 = 220.0;
pub const LEFT_SIDEBAR_MAX: f32 = 500.0;
/// 46rem chat column.
pub const CHAT_MAX_WIDTH: f32 = 736.0;
pub const PANE_CARD_GAP: f32 = 6.0;
/// Tab strip of a split pane.
pub const TAB_STRIP_H: f32 = 36.0;

// ---- Scroll geometry shared by `State` (clamps) and the view (rendering) -------------------

/// Gap of the sidebar column (`gap(4.0)` in the view).
pub const SIDEBAR_GAP: f32 = 4.0;
/// Session row and "N more" row heights in the sidebar.
pub const SIDEBAR_SESSION_ROW_H: f32 = 38.0;
pub const SIDEBAR_OVERFLOW_ROW_H: f32 = 28.0;
/// Compact-density sidebar row heights.
pub const SIDEBAR_SESSION_ROW_H_COMPACT: f32 = 32.0;
pub const SIDEBAR_OVERFLOW_ROW_H_COMPACT: f32 = 24.0;
/// Fixed sidebar chrome counted next to the section blocks (header rows and padding).
pub const SIDEBAR_CHROME_H: f32 = 26.0;
/// Most session rows the sidebar ever shows at once.
pub const SIDEBAR_MAX_SLOTS: usize = 12;

/// Padding above and below every scrollable page (`page_column`).
pub const PAGE_PAD_Y: f32 = 16.0;
/// Page title row and the hairline under it.
pub const PAGE_HEADER_H: f32 = 44.0;
pub const PAGE_HAIRLINE_H: f32 = 1.0;

/// File-tree row height in the inspector; one wheel step moves one row.
pub const FILES_ROW_H: f32 = 26.0;
/// File-tree row height under compact density.
pub const FILES_ROW_H_COMPACT: f32 = 22.0;

/// Wheel step of the Inbox page, in pixels per `inbox_scroll` unit.
pub const INBOX_SCROLL_STEP: f32 = 28.0;
/// Inbox row: `p-1.5` card, `gap-0.5` text column, 20px title/preview lines, 11px context line.
pub const INBOX_ROW_PAD: f32 = 6.0;
pub const INBOX_ROW_GAP: f32 = 2.0;
pub const INBOX_LINE_H: f32 = 20.0;
pub const INBOX_CONTEXT_H: f32 = 2.0 + 16.5;
/// Spacer after every row (`pb-0.5`).
pub const INBOX_ROW_SPACER_H: f32 = 2.0;
/// Preview lines an Inbox row shows at most.
pub const INBOX_MAX_PREVIEW_LINES: usize = 2;

/// Settings page content height of an empty install at 1512x948, plus one row per listed item.
pub const SETTINGS_BASE_CONTENT_H: f32 = 1350.0;
pub const SETTINGS_ROW_H: f32 = 58.5;

/// Chrome around the file viewer body (inspector header, path row, tabs); the body then
/// loses another 16px of padding.
pub const VIEWER_CHROME_H: f32 = 118.0;
pub const VIEWER_BODY_PAD: f32 = 16.0;
pub const VIEWER_ROW_H: f32 = 20.0;
pub const VIEWER_FOOTER_H: f32 = 28.0;

/// Height the chat composer area takes below the transcript, and the transcript's own
/// vertical padding (40 top + 32 bottom).
pub const CHAT_COMPOSER_RESERVE_H: f32 = 160.0;
pub const CHAT_TRANSCRIPT_PAD_H: f32 = 72.0;

/// Height of an Inbox row card for `preview_lines` preview lines (the trailing spacer excluded).
pub fn inbox_row_height(preview_lines: usize) -> f32 {
    let preview = if preview_lines == 0 {
        0.0
    } else {
        INBOX_ROW_GAP + preview_lines as f32 * INBOX_LINE_H
    };
    INBOX_ROW_PAD * 2.0 + INBOX_LINE_H + preview + INBOX_ROW_GAP + INBOX_CONTEXT_H
}

/// Content height of the Inbox page for rows with the given preview line counts.
pub fn inbox_content_height(preview_lines: impl IntoIterator<Item = usize>) -> f32 {
    let rows: f32 = preview_lines
        .into_iter()
        .map(|lines| inbox_row_height(lines) + INBOX_ROW_SPACER_H)
        .sum();
    PAGE_HEADER_H + PAGE_HAIRLINE_H + rows + PAGE_PAD_Y * 2.0
}

/// Visible height of a page body for a window `viewport_h` tall (below the header, above the status bar).
pub fn page_view_height(viewport_h: f32) -> f32 {
    (viewport_h - STATUS_H - APP_HEADER_H).max(0.0)
}

/// Content width of a page in a `main_w` wide pane (`page_column`).
pub fn page_content_width(main_w: f32) -> f32 {
    let horizontal_pad = if main_w < 380.0 {
        16.0
    } else if main_w < 480.0 {
        36.0
    } else {
        64.0
    };
    (main_w - horizontal_pad)
        .clamp(0.0, 780.0)
        .min((main_w - 16.0).max(0.0))
}

/// Number of `step`-sized wheel steps needed to bring the end of `content_h` into a `view_h` window.
pub fn scroll_steps(content_h: f32, view_h: f32, step: f32) -> usize {
    if step <= 0.0 {
        return 0;
    }
    ((content_h - view_h).max(0.0) / step).ceil() as usize
}

/// How many session rows fit under `height` (at least one) and whether a "more" row is needed.
pub fn session_slots(
    session_count: usize,
    base_children: usize,
    fixed_h: f32,
    height: f32,
) -> (usize, bool) {
    session_slots_sized(
        session_count,
        base_children,
        fixed_h,
        height,
        SIDEBAR_SESSION_ROW_H,
        SIDEBAR_OVERFLOW_ROW_H,
    )
}

/// [`session_slots`] with the row heights chosen by the current density.
pub fn session_slots_sized(
    session_count: usize,
    base_children: usize,
    fixed_h: f32,
    height: f32,
    session_row_h: f32,
    overflow_row_h: f32,
) -> (usize, bool) {
    let max_slots = session_count.min(SIDEBAR_MAX_SLOTS);
    let mut session_slots = 1usize;
    let mut show_overflow = false;
    if session_count > 0 {
        for slots in 1..=max_slots {
            let overflow = session_count > slots;
            let children = base_children + slots + usize::from(overflow);
            let total = SIDEBAR_CHROME_H
                + fixed_h
                + slots as f32 * session_row_h
                + if overflow { overflow_row_h } else { 0.0 }
                + (children - 1) as f32 * SIDEBAR_GAP;
            if total <= height {
                session_slots = slots;
                show_overflow = overflow;
            } else {
                break;
            }
        }
    }
    (session_slots, show_overflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_inbox_row_is_74_5px() {
        assert_eq!(inbox_row_height(1), 74.5);
        assert_eq!(inbox_row_height(0), 52.5);
    }

    #[test]
    fn scroll_steps_cover_the_last_pixel() {
        assert_eq!(scroll_steps(100.0, 200.0, 28.0), 0);
        assert_eq!(scroll_steps(229.0, 200.0, 28.0), 2);
        assert_eq!(scroll_steps(228.0, 200.0, 28.0), 1);
    }

    #[test]
    fn session_slots_grow_with_height_and_keep_one_row() {
        let slots = |height: f32| session_slots(10, 8, 300.0, height);
        assert_eq!(slots(0.0), (1, false));
        let mut previous = 1;
        for height in (400..1400).step_by(40) {
            let (now, overflow) = slots(height as f32);
            assert!(now >= previous);
            assert!(!overflow || now < 10);
            previous = now;
        }
        assert_eq!(slots(5000.0), (10, false));
        assert_eq!(session_slots(0, 8, 300.0, 900.0), (1, false));
    }
}
