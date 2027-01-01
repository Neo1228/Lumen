//! Metrics of the right inspector: diff/conflict headers, metadata chips, the activity bar and
//! search rows.

use crate::view::theme::LINE_H_BODY;
use crate::view::theme::{ICON_MD, ICON_SM};
use crate::view::theme::{FS_BODY, LINE_H_SMALL, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM};
use crate::view::theme::{CONTROL, CONTROL_INNER, CONTROL_LARGE};

/// Diff/conflict header rows: 36px title row over a 28px toolbar, 8px left / 12px right padding.
pub(super) const HEADER_ROW1_H_PX: f32 = CONTROL_LARGE;
pub(super) const HEADER_ROW2_H_PX: f32 = CONTROL;
pub(super) const HEADER_PAD_LEFT_PX: f32 = SPACE_MD;
pub(super) const HEADER_PAD_RIGHT_PX: f32 = SPACE_LG;
pub(super) const HEADER_GAP_PX: f32 = SPACE_SM;
pub(super) const HEADER_ROW2_GAP_PX: f32 = SPACE_2XS;
/// Title line: one step above `FS_SMALL`, on a 20px row and 18px line; directory line is 15px.
pub(super) const TITLE_FS_PX: f32 = FS_BODY;
pub(super) const TITLE_ROW_H_PX: f32 = CONTROL_INNER;
pub(super) const TITLE_LINE_H_PX: f32 = LINE_H_BODY;
pub(super) const SUBTITLE_LINE_H_PX: f32 = LINE_H_SMALL;
/// Metadata chip beside the file name: text + 14px horizontal padding in an 18px pill.
pub(super) const CHIP_PAD_X_PX: f32 = SPACE_LG;
pub(super) const CHIP_H_PX: f32 = LINE_H_SMALL;
/// Padding around a 14px icon button glyph.
pub(super) const HEADER_ICON_PX: f32 = ICON_MD;
/// Counter and note chip padding in the diff toolbar.
pub(super) const COUNTER_PAD_X_PX: f32 = SPACE_MD;
pub(super) const NOTE_PAD_X_PX: f32 = SPACE_SM;
/// Fixed 14px box of an icon button (24px hit area).
pub(super) const ACTION_BTN_PX: f32 = 24.0;
/// Compact inline button text padding (debug/viewer editor buttons: text + 14px).
pub(super) const COMPACT_BUTTON_PAD_X_PX: f32 = SPACE_LG;

/// Activity bar tabs: 36x35 hit area, 28px pill, 14px glyph.
pub(super) const TAB_HIT_W_PX: f32 = 36.0;
pub(super) const TAB_HIT_H_PX: f32 = CONTROL_LARGE;
pub(super) const TAB_PILL_PX: f32 = 28.0;
pub(super) const TAB_ICON_PX: f32 = ICON_MD;

/// Search panel leading icon/expand box width and line-number column.
pub(super) const SEARCH_TOGGLE_ICON_W_PX: f32 = ICON_SM;
pub(super) const SEARCH_LINE_NO_W_PX: f32 = 30.0;
pub(super) const SEARCH_ACTION_W_PX: f32 = 26.0;
