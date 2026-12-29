//! Provider accounts (profiles): named API key sets, base URLs and default models kept in the
//! private provider config JSON (`LUMEN_PROVIDER_CONFIG`, or `<data dir>/provider.json` when that
//! variable is unset), never in `sessions.json`. Switching a profile mirrors its `opengateway`
//! block into that file and rediscovers the provider registry.
//!
//! Rate-limit and quota lines come from the provider's answer to the last failed turn in the
//! transcript: gateway adapters do not expose response headers to the app, so no header figures
//! are shown when none were returned.

mod model;
pub(crate) use model::AccountsState;
pub use model::{
    AccountModel, AccountProfile, AccountRow, LimitNote, PROFILE_PROVIDERS, profile_provider_for,
};
mod store;
use store::*;
mod pane_ops;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_core::timeutil::now_secs;
use lumen_provider::ProviderRegistry;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::State;
use crate::settings::SettingsField;
use crate::status::StatusMessage;

/// Provider config file when `LUMEN_PROVIDER_CONFIG` is unset.
pub(crate) const PROVIDER_FILE: &str = "provider.json";
/// Largest provider config read.
const MAX_BYTES: u64 = 1024 * 1024;
/// Most profiles kept.
pub(crate) const MAX_PROFILES: usize = 24;

/// Scene: two provider profiles and the Chat & agent pane showing the account switcher.
impl State {
    pub(crate) fn scene_settings_accounts(&mut self) {
        self.accounts_reload();
        let _ = self.accounts_save_profile(
            None,
            "Work gateway",
            "https://apis.opengateway.ai/v1",
            "sk-work-0001, sk-work-0002",
            "deepseek/deepseek-v4.1-flash-eco",
            "deepseek/deepseek-v4.1-flash-eco=DeepSeek V4.1 Flash Eco",
        );
        let _ = self.accounts_save_profile(
            None,
            "Fast lane",
            "https://fast.opengateway.ai/v1",
            "sk-fast-0001",
            "amazon/ergo-1.0-ultrafast",
            "amazon/ergo-1.0-ultrafast=Amazon Ergo 1.0 Ultrafast",
        );
        self.accounts_select("work-gateway");
        self.show_settings_pane(crate::SettingsPane::Accounts);
    }
}
