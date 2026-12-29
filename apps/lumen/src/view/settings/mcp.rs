//! MCP servers pane: the user's servers with add, edit, enable and remove, the add/edit form, and
//! the trust state of the servers the workspace brings.

use crate::state::{McpAuth, McpEntry, McpTransport, SettingsField, WorkspaceMcpTrust};
use crate::view::i18n::{lang, tr_args};
use crate::view::prelude::*;
use crate::view::settings::fields::{
    action_button, action_button_width, muted_line, named_button, status_word, status_word_width,
    text_field,
};
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, anchored, list_entry_row, settings_action_row, settings_group_marker,
    settings_group_marker_desc,
};
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{ALPHA_FAINT, ALPHA_TINT, FS_XL};
use crate::view::theme::{ALPHA_SOFT, FS_BODY, FS_MD, FS_SMALL, FS_TINY, ICON_XL, RADIUS_MD};
use crate::view::theme::{FS_LABEL, dim, fg_body, fg_text, green, muted, yellow};
use crate::view::widgets::controls::row_overflow;
use lumen_i18n::{Arg, relative_time};
use lumen_provider::{McpDiffKind, McpToolChange};

mod catalog;
mod form;
mod list;
pub(in crate::view) use catalog::mcp_catalog_overlay;
use form::form_rows;
pub(in crate::view) use list::mcp_rows;
