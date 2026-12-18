//! Metrics of the right inspector: diff/conflict headers, metadata chips, the activity bar and
//! search rows.

/// Diff/conflict header rows: 36px title row over a 28px toolbar, 8px left / 12px right padding.
pub(super) const HEADER_ROW1_H_PX: f32 = 36.0;
pub(super) const HEADER_ROW2_H_PX: f32 = 28.0;
pub(super) const HEADER_PAD_LEFT_PX: f32 = 8.0;
pub(super) const HEADER_PAD_RIGHT_PX: f32 = 12.0;
pub(super) const HEADER_GAP_PX: f32 = 6.0;
pub(super) const HEADER_ROW2_GAP_PX: f32 = 2.0;
/// Title line: one step above `FS_SMALL`, on a 20px row and 18px line; directory line is 15px.
pub(super) const TITLE_FS_PX: f32 = 13.0;
pub(super) const TITLE_ROW_H_PX: f32 = 20.0;
pub(super) const TITLE_LINE_H_PX: f32 = 18.0;
pub(super) const SUBTITLE_LINE_H_PX: f32 = 15.0;
/// Metadata chip beside the file name: text + 14px horizontal padding in an 18px pill.
pub(super) const CHIP_PAD_X_PX: f32 = 14.0;
pub(super) const CHIP_H_PX: f32 = 18.0;
/// Padding around a 14px icon button glyph.
pub(super) const HEADER_ICON_PX: f32 = 14.0;
/// Counter and note chip padding in the diff toolbar.
pub(super) const COUNTER_PAD_X_PX: f32 = 8.0;
pub(super) const NOTE_PAD_X_PX: f32 = 6.0;
/// Fixed 14px box of an icon button (24px hit area).
pub(super) const ACTION_BTN_PX: f32 = 24.0;
/// Compact inline button text padding (debug/viewer editor buttons: text + 14px).
pub(super) const COMPACT_BUTTON_PAD_X_PX: f32 = 14.0;

/// Activity bar tabs (`activity-bar-buttons.tsx`): 36x35 hit area, 28px pill, 14px glyph.
pub(super) const TAB_HIT_W_PX: f32 = 36.0;
pub(super) const TAB_HIT_H_PX: f32 = 35.0;
pub(super) const TAB_PILL_PX: f32 = 28.0;
pub(super) const TAB_ICON_PX: f32 = 14.0;
/// Change-count badge: `h-3.5 min-w-3.5 px-0.5 text-3xs` (9px text), offset 21,2.
pub(super) const BADGE_FS_PX: f32 = 9.0;
pub(super) const BADGE_PAD_X_PX: f32 = 7.0;
pub(super) const BADGE_MIN_W_PX: f32 = 14.0;
pub(super) const BADGE_H_PX: f32 = 14.0;
pub(super) const BADGE_LINE_H_PX: f32 = 12.0;
pub(super) const BADGE_RADIUS_PX: f32 = 7.0;
pub(super) const BADGE_OFFSET_X_PX: f32 = 21.0;
pub(super) const BADGE_OFFSET_Y_PX: f32 = 2.0;

/// Search panel leading icon/expand box width and line-number column.
pub(super) const SEARCH_TOGGLE_ICON_W_PX: f32 = 10.0;
pub(super) const SEARCH_LINE_NO_W_PX: f32 = 30.0;
pub(super) const SEARCH_ACTION_W_PX: f32 = 26.0;
