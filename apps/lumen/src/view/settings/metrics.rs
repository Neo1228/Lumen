//! Metrics of the Settings page: the row height, the row label line boxes, the
//! group card and its heading.
use crate::view::theme::{
    CONTROL_INNER, FS_EMPHASIS, FS_SMALL, LINE_H_BODY, LINE_H_SMALL, RADIUS_LG, SPACE_2XL,
    SPACE_LG, SPACE_XS,
};

/// Row height: `9px` above and below the label block.
pub(in crate::view) const ROW_H_PX: f32 = 56.0;
/// Height of the two-line label column inside a row (20px title, 4px gap, 16px description).
pub(in crate::view) const LABEL_H_PX: f32 = TITLE_LINE_H_PX + SPACE_XS + DESC_LINE_H_PX;
/// Row title: 14px medium on a 20px line.
pub(in crate::view) const TITLE_FS_PX: f32 = FS_EMPHASIS;
pub(in crate::view) const TITLE_LINE_H_PX: f32 = LINE_H_BODY;
/// Row description: 12.5px on a 16.875px line (rounded to 17).
pub(in crate::view) const DESC_FS_PX: f32 = FS_SMALL;
pub(in crate::view) const DESC_LINE_H_PX: f32 = LINE_H_SMALL;
/// Shortest row without a description (`min-height: 44px`).
pub(in crate::view) const ROW_MIN_H_PX: f32 = 44.0;
/// Page title (24px on a 30px line).
pub(in crate::view) const PAGE_TITLE_H_PX: f32 = 32.0;
/// Group card: its corners, and the side padding with the 1px border.
pub(in crate::view) const CARD_RADIUS_PX: f32 = RADIUS_LG;
pub(in crate::view) const CARD_PAD_X_PX: f32 = SPACE_2XL;
/// Group heading: 15px on a 21px line.
pub(in crate::view) const GROUP_HEADING_FS_PX: f32 = FS_EMPHASIS;
pub(in crate::view) const GROUP_HEADING_H_PX: f32 = CONTROL_INNER;
/// Gap after a group heading, and between groups.
pub(in crate::view) const GROUP_GAP_PX: f32 = SPACE_LG;
pub(in crate::view) const GROUP_SPACING_PX: f32 = 40.0;
