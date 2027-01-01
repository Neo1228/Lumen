//! Pickers (models, modes, efforts, commands, quick open, jump): panel and dialog layout, header hint, row metrics.

use crate::icons::{self, AppIcon};
use crate::state::{JumpFilter, PickerKind};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::pickers::rows::{jump_list_items, picker_items};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::RADIUS_PILL;
use crate::view::theme::{ALPHA_EDGE, ALPHA_FAINT, ALPHA_ROW_HOVER, ALPHA_TINT, RADIUS_LG};
use crate::view::theme::{ALPHA_HOVER_STRONG, ICON_LG, ICON_MD, ICON_SM, RADIUS_SM};
use crate::view::theme::{COMPOSER_H, FS_CAPTION, FS_BODY, FS_SMALL, PICKER_CHROME_H, PICKER_ROW_GAP, PICKER_ROW_H, RADIUS_MD, SCRIM_ALPHA, divider, edges, fg_text, muted, over, wash};
use crate::view::widgets::keys::{KeyStyle, key_cap};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, hairline, is_hovered, keycap, modal_overlay, scrim, spacer,
};
use lumen_framework::{AccessInfo, Live};
use lumen_i18n::Arg;
use lumen_provider::Effort;

mod composer_popover;
mod context;
pub(super) mod rows;

mod brand;
pub(super) use composer_popover::{composer_popover, is_anchored, provider_glyph};

mod header;
mod jump;
mod model_footer;
mod panel;
mod quick_open;
mod row;
use header::{picker_header_layout, picker_query_row, picker_title, query_access};
use jump::jump_dialog_overlay;
pub(super) use jump::{JUMP_ROW_H, JUMP_SECTION_H};
pub(super) use panel::{picker_dialog_overlay, picker_is_dialog, picker_rows_cols};
use panel::{picker_listbox, picker_panel_shell};
use quick_open::quick_open_row;
use row::picker_dock_row;
use crate::view::theme::{SPACE_MD};
use crate::view::theme::{CONTROL, ROW_DETAIL_H};
pub(super) use row::{
    PICKER_EMPTY_H, picker_empty, picker_panel_height, picker_row, picker_total_height,
};

/// lucide `list-filter`, the Filter pill's glyph.
const LIST_FILTER: &str = include_str!("../../../../../assets/icons/list-filter.svg");

/// Quick Open: 28px rows with no gap, under a 44px input and above a 36px keycap footer.
const QUICK_ROW_H: f32 = CONTROL;
const QUICK_HEADER_H: f32 = ROW_DETAIL_H;
const QUICK_FOOTER_H: f32 = ROW_DETAIL_H;
const QUICK_LIST_PAD: f32 = SPACE_MD;
/// Header + rule + list padding + footer rule + footer.
const QUICK_CHROME_H: f32 = QUICK_HEADER_H + 1.0 + 2.0 * QUICK_LIST_PAD + 1.0 + QUICK_FOOTER_H;
