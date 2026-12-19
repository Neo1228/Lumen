//! Metrics of the Settings page: row heights for both densities, the row label line boxes, the
//! group card and its heading.

/// Comfortable (`12px` above and below the label block) and compact (`8px`) row heights.
pub(super) const ROW_H_COMFORTABLE_PX: f32 = 64.0;
pub(super) const ROW_H_COMPACT_PX: f32 = 56.0;
/// Height of the two-line label column inside a row (20px title, 4px gap, 16px description).
pub(super) const LABEL_H_COMFORTABLE_PX: f32 = 40.0;
pub(super) const LABEL_H_COMPACT_PX: f32 = 40.0;
/// Row title: 14px medium on a 20px line.
pub(super) const TITLE_FS_PX: f32 = 14.0;
pub(super) const TITLE_LINE_H_PX: f32 = 20.0;
/// Row description line box for 12px text.
pub(super) const DESC_LINE_H_PX: f32 = 16.0;
/// Group card: `rounded-xl px-5`.
pub(super) const CARD_RADIUS_PX: f32 = 12.0;
pub(super) const CARD_PAD_X_PX: f32 = 21.0;
/// Group heading (16px on a 24px line).
pub(super) const GROUP_HEADING_FS_PX: f32 = 16.0;
pub(super) const GROUP_HEADING_H_PX: f32 = 24.0;
/// `space-y-3` after a group heading and `gap-10` between groups (`SettingsSection.tsx:163`).
pub(super) const GROUP_GAP_PX: f32 = 12.0;
pub(super) const GROUP_SPACING_PX: f32 = 40.0;
