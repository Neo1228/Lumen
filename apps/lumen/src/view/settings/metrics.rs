//! Metrics of the Settings page: row heights for both densities, the row label line boxes, the
//! group card and its heading.

/// Comfortable row height (`58.5`) and compact leak-free height (`46`).
pub(super) const ROW_H_COMFORTABLE_PX: f32 = 58.5;
pub(super) const ROW_H_COMPACT_PX: f32 = 46.0;
/// Height of the two-line label column inside a row (`40.5` comfortable, `32` compact).
pub(super) const LABEL_H_COMFORTABLE_PX: f32 = 40.5;
pub(super) const LABEL_H_COMPACT_PX: f32 = 32.0;
/// Height of a stacked row (`100.5` comfortable, `80` compact).
pub(super) const STACKED_H_COMFORTABLE_PX: f32 = 100.5;
pub(super) const STACKED_H_COMPACT_PX: f32 = 80.0;
/// Row title: 14px medium on a 19.6px line (`main.css:4326-4376`).
pub(super) const TITLE_FS_PX: f32 = 14.0;
pub(super) const TITLE_LINE_H_PX: f32 = 19.6;
/// Row description line box for `12.5px` text.
pub(super) const DESC_LINE_H_PX: f32 = 16.875;
/// Group card: `rounded-xl px-5`.
pub(super) const CARD_RADIUS_PX: f32 = 14.0;
pub(super) const CARD_PAD_X_PX: f32 = 21.0;
/// Group heading (`text-settings-heading`, 15px on a 21px line).
pub(super) const GROUP_HEADING_FS_PX: f32 = 15.0;
pub(super) const GROUP_HEADING_H_PX: f32 = 21.0;
/// `space-y-3` after a group heading and `gap-10` between groups (`SettingsSection.tsx:163`).
pub(super) const GROUP_GAP_PX: f32 = 12.0;
pub(super) const GROUP_SPACING_PX: f32 = 40.0;
/// Control column width of a comfortable row.
pub(super) const CONTROL_W_PX: f32 = 214.0;
