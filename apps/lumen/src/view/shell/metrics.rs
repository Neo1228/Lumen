//! Metrics of the window chrome: app header chips and toggles, tab strip controls and the status
//! bar.

/// Header breakpoints and paddings (px): compact below 620, inspector toggle from 1040.
pub(super) const HEADER_COMPACT_BELOW_PX: f32 = 620.0;
pub(super) const HEADER_INSPECTOR_TOGGLE_BELOW_PX: f32 = 1040.0;
pub(super) const HEADER_PAD_LEFT_PX: f32 = 8.0;
pub(super) const HEADER_GAP_PX: f32 = 8.0;
pub(super) const HEADER_TRAFFIC_INSET_PX: f32 = 44.0;
pub(super) const HEADER_CONTROLS_INSET_PX: f32 = 132.0;
pub(super) const HEADER_CHIP_ICON_PX: f32 = 13.0;
pub(super) const HEADER_CHIP_GAP_PX: f32 = 4.0;
pub(super) const HEADER_CHIP_H_PX: f32 = 24.0;
/// Foreground wash for an inactive but hovered header chip (`fg/5` ≈ 12/255).
pub(super) const HEADER_CHIP_HOVER_ALPHA: u8 = 12;
/// Width of a header chip: text + horizontal chrome, never below the minimum.
pub(super) const INBOX_CHIP_CHROME_PX: f32 = 36.0;
pub(super) const INBOX_CHIP_MIN_W_PX: f32 = 64.0;
pub(super) const INSPECTOR_CHIP_CHROME_PX: f32 = 38.0;
pub(super) const INSPECTOR_CHIP_MIN_W_PX: f32 = 80.0;
/// Collapsed-sidebar toggle (`30x24`, 16px glyph).
pub(super) const SIDEBAR_TOGGLE_W_PX: f32 = 32.0;
pub(super) const SIDEBAR_TOGGLE_H_PX: f32 = 24.0;
pub(super) const SIDEBAR_TOGGLE_ICON_PX: f32 = 16.0;

/// Status bar text budgets: compact below 420, minimum width 80, left side 45% of the budget,
/// right-side segments at least 60 wide and blame capped at `max-w-64` (256).
pub(super) const STATUS_COMPACT_BELOW_PX: f32 = 420.0;
pub(super) const STATUS_TEXT_MIN_W_PX: f32 = 80.0;
pub(super) const STATUS_SIDE_MIN_W_PX: f32 = 60.0;
pub(super) const STATUS_LEFT_BUDGET_RATIO: f32 = 0.45;
pub(super) const STATUS_BLAME_MAX_W_PX: f32 = 256.0;

/// Width reserved for the typing caret in the sidebar search field.
pub(super) const SEARCH_CARET_RESERVE_PX: f32 = 10.5;
