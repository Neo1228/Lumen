//! Bots in the app: the bot list, the Bots settings pane, the templates dialog and the live
//! connectors. The model, home folders, memory, connectors and routing live in `lumen-bots`;
//! this module holds the UI state and the `State::bots_*` actions the view calls.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lumen_bots::connector::{ConnectorStatus, SetupKind};
use lumen_bots::items::{Item, ItemsBoard};
use lumen_bots::memory::{Fact, HistoryEntry, MemoryFiles};
use lumen_bots::model::{
    Bot, BotMode, BotSchedule, BotScope, ConnectorConfig, ConnectorKind, WebhookConfig,
    WebhookProvider,
};
use lumen_bots::rooms::{GroupRoom, RoomStore, apply_rooms};
use lumen_bots::secrets::{self, KeychainSecretStore, SecretStore};
use lumen_bots::templates::{self, Category, Template};
use lumen_bots::{AccessRequest, BotEvent, BotManager, BotStore, HostDeps, Hub, ProviderRunner};
use serde::{Deserialize, Serialize};

use crate::State;
use crate::settings::{Confirm, SettingsField, SettingsPane};
use lumen_bots::lease::{Restarts, ServiceLease, Stamp, keep_run_marks, request_restart, stamp};

mod activity;
mod pages;
pub use activity::BotChatRow;
pub use pages::BotPage;

mod connectors;
mod host_sync;
mod library;
mod model;
mod rooms;
mod scenes;
mod schedules;
mod sidebar;
pub(crate) use model::BotsUi;
pub use model::{AgentChoice, BotPrefs, BotRow, TemplatesUi};

mod bot_actions;

fn split_list(text: &str) -> Vec<String> {
    text.split([',', '\n', ' '])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod safe_mode_tests {
    #[test]
    fn safe_mode_runs_no_bot_connectors() {
        assert!(super::host_sync::background_allowed(true, false));
        assert!(!super::host_sync::background_allowed(true, true));
    }
}
