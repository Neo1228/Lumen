//! Metrics of the Settings page: row heights for both densities, the row label line boxes, the
//! group card and its heading.

/// Comfortable (`12px` above and below the label block) and compact (`8px`) row heights.
pub(in crate::view) const ROW_H_COMFORTABLE_PX: f32 = 59.0;
pub(in crate::view) const ROW_H_COMPACT_PX: f32 = 51.0;
/// Height of the two-line label column inside a row (20px title, 4px gap, 16px description).
pub(in crate::view) const LABEL_H_COMFORTABLE_PX: f32 = 41.0;
pub(in crate::view) const LABEL_H_COMPACT_PX: f32 = 41.0;
/// Row title: 14px medium on a 20px line.
pub(in crate::view) const TITLE_FS_PX: f32 = 14.0;
pub(in crate::view) const TITLE_LINE_H_PX: f32 = 20.0;
/// Row description: `text-settings-detail` 12.5px on a 16.875px line (rounded to 17).
pub(in crate::view) const DESC_FS_PX: f32 = 12.5;
pub(in crate::view) const DESC_LINE_H_PX: f32 = 17.0;
/// Shortest row without a description (`min-height: 44px`).
pub(in crate::view) const ROW_MIN_H_PX: f32 = 44.0;
/// Page title (24px on a 30px line).
pub(in crate::view) const PAGE_TITLE_H_PX: f32 = 32.0;
/// Group card: `rounded-xl` (`--radius` 10px x 1.4) and `px-5` plus the 1px border.
pub(in crate::view) const CARD_RADIUS_PX: f32 = 14.0;
pub(in crate::view) const CARD_PAD_X_PX: f32 = 21.0;
/// Group heading (`text-settings-heading`: 15px on a 21px line).
pub(in crate::view) const GROUP_HEADING_FS_PX: f32 = 15.0;
pub(in crate::view) const GROUP_HEADING_H_PX: f32 = 21.0;
/// `space-y-3` after a group heading and `gap-10` between groups (`SettingsSection.tsx:163`).
pub(in crate::view) const GROUP_GAP_PX: f32 = 12.0;
pub(in crate::view) const GROUP_SPACING_PX: f32 = 40.0;
