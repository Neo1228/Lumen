//! Metrics of the window chrome: app header chips and toggles, tab strip controls and the status
//! bar.

use crate::view::theme::{CONTROL_COMPACT, ICON_LG, ICON_MD, SPACE_MD, SPACE_XS};

/// Header breakpoints and paddings (px): compact below 620.
pub(super) const HEADER_COMPACT_BELOW_PX: f32 = 620.0;
pub(super) const HEADER_PAD_LEFT_PX: f32 = SPACE_MD;
pub(super) const HEADER_GAP_PX: f32 = SPACE_MD;
pub(super) const HEADER_TRAFFIC_INSET_PX: f32 = 44.0; // token-ignore: clears the window buttons of macOS
pub(super) const HEADER_CONTROLS_INSET_PX: f32 = crate::view::theme::WINDOW_CONTROLS_W;
pub(super) const HEADER_CHIP_ICON_PX: f32 = ICON_MD;
pub(super) const HEADER_CHIP_GAP_PX: f32 = SPACE_XS;
pub(super) const HEADER_CHIP_H_PX: f32 = CONTROL_COMPACT;
/// Foreground wash for an inactive but hovered header chip (`fg/5` ≈ 12/255).
pub(super) const HEADER_CHIP_HOVER_ALPHA: u8 = 12;
/// Width of a header chip: text + horizontal chrome, never below the minimum.
pub(super) const INBOX_CHIP_CHROME_PX: f32 = 36.0;
pub(super) const INBOX_CHIP_MIN_W_PX: f32 = 64.0;
/// Collapsed-sidebar toggle (`30x24`, 16px glyph).
pub(super) const SIDEBAR_TOGGLE_W_PX: f32 = 32.0;
pub(super) const SIDEBAR_TOGGLE_H_PX: f32 = CONTROL_COMPACT;
pub(super) const SIDEBAR_TOGGLE_ICON_PX: f32 = ICON_LG;

/// Status bar text budgets: compact below 420.
pub(super) const STATUS_COMPACT_BELOW_PX: f32 = 420.0;
