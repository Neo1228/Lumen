//! Bots pane: the global switches and bot list, and one bot's page (identity, agent, soul,
//! memory, connectors, schedules and activity).

use crate::icons::{self, AppIcon};
use crate::state::bots::{
    Bot, BotMode, BotScope, ConnectorKind, ConnectorStatus, EventKind, WebhookProvider,
};
use crate::state::{BotPage, SettingsField};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{
    action_button, action_button_width, destructive_action, named_button, text_field,
};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_info_row, settings_select_row, settings_switch_row, settings_toggle_row,
};
use crate::view::settings::{bots_access, bots_controls, bots_home, bots_items};
use crate::view::theme::ALPHA_SOFT;
use crate::view::theme::RADIUS_MD;
use crate::view::theme::{ICON_LG, fg_text, muted};
use crate::view::widgets::is_hovered;
use lumen_i18n::Arg;

mod connectors;
mod list;
mod memory;
mod overview;
mod rooms;
mod schedules;
mod webhooks;
use connectors::connector_rows;
use list::{avatar_picker_rows, avatar_row, connector_status_text, list_page};
pub(super) use list::{list_detail, mode_title};
use memory::memory_rows;
use overview::bot_page;
use rooms::room_rows;
use schedules::{look_rows, schedule_rows};
use webhooks::webhook_rows;

pub(in crate::view) fn bots_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    match state.bots_selected() {
        Some(bot) if state.bots_enabled() => match state.bots_page() {
            BotPage::Overview => bot_page(state, bot, cols, kp),
            BotPage::WhoCanAsk(kind) => {
                bots_access::who_can_ask_rows(state, bot, *kind, cols, kp, sub_field_w(cols))
            }
            BotPage::Members(room) => bots_access::members_rows(state, room, cols, kp),
        },
        _ => list_page(state, cols, kp),
    }
}

/// Width of the text fields on a subpage.
fn sub_field_w(cols: SettingsCols) -> f32 {
    if cols.stacked {
        (cols.content_w - 8.0 - action_button_width("Add") - 12.0).max(120.0)
    } else {
        220.0
    }
}
