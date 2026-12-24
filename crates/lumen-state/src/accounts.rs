//! Provider accounts (profiles): named API key sets, base URLs and default models kept in the
//! private provider config JSON (`LUMEN_PROVIDER_CONFIG`, or `<data dir>/provider.json` when that
//! variable is unset), never in `sessions.json`. Switching a profile mirrors its `opengateway`
//! block into that file and rediscovers the provider registry.
//!
//! Rate-limit and quota lines come from the provider's answer to the last failed turn in the
//! transcript: gateway adapters do not expose response headers to the app, so no header figures
//! are shown when none were returned.

use std::env;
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

/// The providers a profile can configure, with the name shown for each.
pub const PROFILE_PROVIDERS: [(&str, &str); 5] = [
    ("opengateway", "OpenGateway"),
    ("openai", "OpenAI-compatible"),
    ("anthropic", "Anthropic"),
    ("gemini", "Gemini"),
    ("ollama", "Ollama"),
];

/// The profile provider that configures model provider `id` (the native agent uses the
/// gateway's key); `None` for agents that sign in by themselves.
#[must_use]
pub fn profile_provider_for(id: &str) -> Option<&'static str> {
    let id = if id == "lumen-native" || id == "opengateway-agent" {
        "opengateway"
    } else {
        id
    };
    PROFILE_PROVIDERS
        .iter()
        .map(|(provider, _)| *provider)
        .find(|provider| *provider == id)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountModel {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
}

/// One provider profile as stored in the config file. API keys are only shown as a count.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub provider: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base_url: String,
    #[serde(default)]
    pub api_keys: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_model: String,
    #[serde(default)]
    pub models: Vec<AccountModel>,
}

impl AccountProfile {
    pub fn key_count(&self) -> usize {
        self.api_keys.len()
    }

    /// Host shown in the UI (scheme and path dropped; never the keys).
    pub fn base_host(&self) -> String {
        let without_scheme = self
            .base_url
            .split_once("://")
            .map_or(self.base_url.as_str(), |(_, rest)| rest);
        without_scheme
            .split('/')
            .next()
            .filter(|host| !host.is_empty())
            .unwrap_or("default endpoint")
            .to_owned()
    }

    pub fn default_model_label(&self) -> String {
        if self.default_model.is_empty() {
            "none".to_owned()
        } else {
            self.default_model.clone()
        }
    }

    fn provider_id(&self) -> &str {
        if self.provider.trim().is_empty() {
            "opengateway"
        } else {
            self.provider.as_str()
        }
    }
}

/// One row the Accounts pane and the model picker draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRow {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub base_host: String,
    pub default_model: String,
    pub keys: usize,
    pub active: bool,
}

/// A rate-limit or quota event found in the transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitNote {
    pub kind: &'static str,
    pub text: String,
    pub session: String,
    pub since: u64,
}

#[derive(Debug, Default)]
pub(crate) struct AccountsState {
    loaded: bool,
    pub(crate) active: String,
    pub(crate) profiles: Vec<AccountProfile>,
    pub(crate) editing: Option<String>,
    pub(crate) last_note: String,
    /// Which provider the form configures (`""` = OpenGateway).
    form_provider: String,
}

fn provider_config_path(data_dir: &Path) -> PathBuf {
    env::var_os("LUMEN_PROVIDER_CONFIG")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir.join(PROVIDER_FILE))
}

fn parse_profiles(root: &Map<String, Value>) -> Vec<AccountProfile> {
    let mut profiles: Vec<AccountProfile> = Vec::new();
    if let Some(map) = root.get("profiles").and_then(Value::as_object) {
        for (id, value) in map {
            let Ok(mut profile) = serde_json::from_value::<AccountProfile>(value.clone()) else {
                continue;
            };
            if profile.id.is_empty() {
                profile.id.clone_from(id);
            }
            if profile.name.is_empty() {
                profile.name.clone_from(id);
            }
            profiles.push(profile);
        }
    }
    if profiles.is_empty()
        && let Some(gateway) = root.get("opengateway").and_then(Value::as_object)
    {
        let mut profile = AccountProfile {
            id: "default".to_owned(),
            name: "Default".to_owned(),
            provider: "opengateway".to_owned(),
            base_url: gateway
                .get("base_url")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            ..AccountProfile::default()
        };
        if let Some(keys) = gateway.get("api_keys").and_then(Value::as_array) {
            for key in keys {
                if let Some(key) = key.as_str().map(str::trim).filter(|key| !key.is_empty())
                    && !profile.api_keys.iter().any(|existing| existing == key)
                {
                    profile.api_keys.push(key.to_owned());
                }
            }
        }
        if let Some(models) = gateway.get("models").and_then(Value::as_array) {
            for entry in models {
                let Some(id) = entry.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let name = entry
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(id)
                    .to_owned();
                profile.models.push(AccountModel {
                    id: id.to_owned(),
                    name,
                });
            }
        }
        if !profile.base_url.is_empty()
            || !profile.api_keys.is_empty()
            || !profile.models.is_empty()
        {
            profiles.push(profile);
        }
    }
    profiles.truncate(MAX_PROFILES);
    profiles
}

fn load_file(path: &Path) -> (Vec<AccountProfile>, String, Map<String, Value>) {
    let empty = Map::new();
    let text = match crate::persist::read_capped_at(path, MAX_BYTES) {
        Ok(text) => text,
        Err(_) => return (parse_profiles(&empty), String::new(), empty),
    };
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&text) else {
        return (parse_profiles(&empty), String::new(), empty);
    };
    let profiles = parse_profiles(&root);
    let mut active = root
        .get("active")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if !profiles.iter().any(|profile| profile.id == active) {
        active = profiles
            .first()
            .map(|profile| profile.id.clone())
            .unwrap_or_default();
    }
    (profiles, active, root)
}

/// Mirror the active profile into the file's `opengateway` block so the provider reads it.
fn apply_mirror(root: &mut Map<String, Value>, profile: &AccountProfile) {
    let Some(provider) = profile_provider_for(profile.provider_id()) else {
        return;
    };
    let mut gateway = root
        .get(provider)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if profile.base_url.trim().is_empty() {
        gateway.remove("base_url");
    } else {
        gateway.insert("base_url".to_owned(), json!(profile.base_url.trim()));
    }
    gateway.insert("api_keys".to_owned(), json!(profile.api_keys));
    if profile.models.is_empty() {
        gateway.remove("models");
    } else {
        let models: Vec<Value> = profile
            .models
            .iter()
            .filter(|model| !model.id.trim().is_empty())
            .map(|model| {
                let name = if model.name.trim().is_empty() {
                    model.id.trim()
                } else {
                    model.name.trim()
                };
                json!({ "id": model.id.trim(), "name": name })
            })
            .collect();
        gateway.insert("models".to_owned(), Value::Array(models));
    }
    root.insert(provider.to_owned(), Value::Object(gateway));
}

fn profile_id_from(name: &str, taken: &[AccountProfile]) -> String {
    let slug: String = name
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let base = slug.trim_matches('-').to_owned();
    let base = if base.is_empty() {
        "profile".to_owned()
    } else {
        base.chars().take(32).collect()
    };
    if !taken.iter().any(|profile| profile.id == base) {
        return base;
    }
    for index in 2..=99 {
        let candidate = format!("{base}-{index}");
        if !taken.iter().any(|profile| profile.id == candidate) {
            return candidate;
        }
    }
    format!("{base}-{}", taken.len().saturating_add(1))
}

fn parse_keys(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in raw.split([',', ';', '\n', '\r']) {
        let key = part.trim();
        if !key.is_empty() && !out.iter().any(|existing| existing == key) {
            out.push(key.to_owned());
        }
    }
    out
}

fn parse_models(raw: &str) -> Vec<AccountModel> {
    let mut out: Vec<AccountModel> = Vec::new();
    for part in raw.split([',', ';', '\n', '\r']) {
        let entry = part.trim();
        if entry.is_empty() {
            continue;
        }
        let (id, name) = entry
            .split_once('=')
            .map_or((entry, entry), |(id, name)| (id.trim(), name.trim()));
        if !id.is_empty() && !out.iter().any(|model| model.id == id) {
            out.push(AccountModel {
                id: id.to_owned(),
                name: if name.is_empty() { id } else { name }.to_owned(),
            });
        }
    }
    out
}

impl State {
    /// Path of the private provider config that holds profiles.
    pub fn accounts_path(&self) -> PathBuf {
        provider_config_path(&self.data_dir)
    }

    /// User-facing path of the provider config, with a stable label for the default data dir.
    pub fn accounts_path_note(&self) -> String {
        let custom = env::var_os("LUMEN_PROVIDER_CONFIG").is_some_and(|value| !value.is_empty());
        if custom {
            self.accounts_path().display().to_string()
        } else {
            "<data dir>/provider.json".to_owned()
        }
    }

    fn accounts_ensure_loaded(&mut self) {
        if self.pages.accounts.loaded {
            return;
        }
        self.pages.accounts.loaded = true;
        let path = self.accounts_path();
        let (profiles, active, _) = load_file(&path);
        self.pages.accounts.profiles = profiles;
        self.pages.accounts.active = active;
    }

    fn accounts_persist(&mut self) -> bool {
        self.accounts_persist_with(None, None)
    }

    /// Persist, also mirroring `saved` (a profile of another provider than the active one) and
    /// dropping the block of a provider whose last profile was removed.
    fn accounts_persist_with(&mut self, saved: Option<&str>, dropped: Option<&str>) -> bool {
        let path = self.accounts_path();
        let (_, _, mut root) = load_file(&path);
        if let Some(profile) = self
            .pages
            .accounts
            .profiles
            .iter()
            .find(|profile| profile.id == self.pages.accounts.active)
            .cloned()
        {
            apply_mirror(&mut root, &profile);
        }
        if let Some(profile) = saved.and_then(|id| {
            self.pages
                .accounts
                .profiles
                .iter()
                .find(|profile| profile.id == id)
        }) {
            apply_mirror(&mut root, profile);
        }
        if let Some(provider) = dropped {
            root.remove(provider);
        }
        let mut map = Map::new();
        for profile in &self.pages.accounts.profiles {
            if let Ok(value) = serde_json::to_value(profile) {
                map.insert(profile.id.clone(), value);
            }
        }
        root.insert("active".to_owned(), json!(self.pages.accounts.active));
        root.insert("profiles".to_owned(), Value::Object(map));
        let Ok(text) = serde_json::to_string_pretty(&Value::Object(root)) else {
            return false;
        };
        if let Some(parent) = path.parent()
            && let Err(err) = lumen_core::fsutil::ensure_private_dir(parent)
        {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_create_config_folder_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return false;
        }
        if let Err(err) = lumen_core::fsutil::write_private(&path, text) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_save_accounts_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return false;
        }
        true
    }

    /// Rows for the Accounts pane and the model picker.
    pub fn accounts_rows(&mut self) -> Vec<AccountRow> {
        self.accounts_ensure_loaded();
        let active = self.pages.accounts.active.clone();
        self.pages
            .accounts
            .profiles
            .iter()
            .map(|profile| AccountRow {
                id: profile.id.clone(),
                name: profile.name.clone(),
                provider: profile.provider_id().to_owned(),
                base_host: profile.base_host(),
                default_model: profile.default_model_label(),
                keys: profile.key_count(),
                active: profile.id == active,
            })
            .collect()
    }

    /// Rows from the already loaded profiles, without touching the disk (view).
    pub fn accounts_view(&self) -> Vec<AccountRow> {
        let active = self.pages.accounts.active.clone();
        self.pages
            .accounts
            .profiles
            .iter()
            .map(|profile| AccountRow {
                id: profile.id.clone(),
                name: profile.name.clone(),
                provider: profile.provider_id().to_owned(),
                base_host: profile.base_host(),
                default_model: profile.default_model_label(),
                keys: profile.key_count(),
                active: profile.id == active,
            })
            .collect()
    }

    /// Active profile name from the loaded profiles (view; `Default` before loading).
    pub fn account_active_name(&self) -> String {
        let active = self.pages.accounts.active.clone();
        self.pages
            .accounts
            .profiles
            .iter()
            .find(|profile| profile.id == active)
            .map(|profile| profile.name.clone())
            .unwrap_or_else(|| "Default".to_owned())
    }

    /// Number of loaded profiles (view).
    pub fn accounts_profile_count(&self) -> usize {
        self.pages.accounts.profiles.len()
    }

    pub(crate) fn accounts_ensure_loaded_at(&mut self) {
        self.accounts_ensure_loaded();
        self.cli_accounts_ensure_loaded();
    }

    /// Name of the active profile (`Default` until profiles load).
    pub fn active_account_name(&mut self) -> String {
        self.accounts_ensure_loaded();
        let active = self.pages.accounts.active.clone();
        self.pages
            .accounts
            .profiles
            .iter()
            .find(|profile| profile.id == active)
            .map(|profile| profile.name.clone())
            .unwrap_or_else(|| "Default".to_owned())
    }

    /// Short note written by the last account action.
    pub fn accounts_note(&self) -> &str {
        &self.pages.accounts.last_note
    }

    /// Switch to profile `id`: mirror it into the provider config, rediscover providers and apply
    /// its default model when the provider exposes it.
    pub fn accounts_select(&mut self, id: &str) {
        self.accounts_ensure_loaded();
        let Some(profile) = self
            .pages
            .accounts
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .cloned()
        else {
            return;
        };
        self.pages.accounts.active = profile.id.clone();
        if !self.accounts_persist() {
            return;
        }
        self.accounts_rediscover();
        let mut applied = String::new();
        if !profile.default_model.trim().is_empty() {
            let wanted = profile.default_model.trim();
            let found = if let Some((provider, model)) = wanted.split_once('/') {
                self.providers
                    .find(provider, model)
                    .map(|spec| (spec.provider.clone(), spec.id.clone()))
                    .or_else(|| {
                        self.providers
                            .models()
                            .iter()
                            .find(|spec| spec.id == wanted || spec.id.ends_with(model))
                            .map(|spec| (spec.provider.clone(), spec.id.clone()))
                    })
            } else {
                self.providers
                    .models()
                    .iter()
                    .find(|spec| spec.id == wanted || spec.id.ends_with(wanted))
                    .map(|spec| (spec.provider.clone(), spec.id.clone()))
            };
            if let Some((provider, model)) = found {
                self.provider.clone_from(&provider);
                self.model = model.clone();
                applied = format!(" · {model}");
            }
        }
        self.ensure_valid_model();
        let note = crate::i18n::tr_args(
            "state.msg.profile_name_applied",
            &[
                (
                    "name",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(profile.name))),
                ),
                (
                    "applied",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&applied)),
                ),
            ],
        );
        self.pages.accounts.last_note = note.clone();
        self.status = StatusMessage::info(note);
        self.save();
    }

    /// Cycle to the next profile (the model picker's profile switch).
    pub fn accounts_cycle_profile(&mut self) {
        let rows = self.accounts_rows();
        if rows.len() < 2 {
            let name = self.active_account_name();
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.account_profile_name",
                &[(
                    "name",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                )],
            ));
            return;
        }
        let at = rows.iter().position(|row| row.active).unwrap_or(0);
        let next = rows.get((at + 1) % rows.len()).map(|row| row.id.clone());
        if let Some(id) = next {
            self.accounts_select(&id);
        }
    }

    /// Create or update a profile. `keys_raw` is comma/newline separated; `models_raw` uses
    /// `id=Name` items. Returns the profile id.
    #[allow(
        clippy::too_many_arguments,
        reason = "one value per form field; a struct would only rename them"
    )]
    pub fn accounts_save_profile(
        &mut self,
        editing: Option<&str>,
        name: &str,
        base_url: &str,
        keys_raw: &str,
        default_model: &str,
        models_raw: &str,
    ) -> Option<String> {
        self.accounts_ensure_loaded();
        let name = name.trim();
        if name.is_empty() {
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.profile_name_is_required"));
            return None;
        }
        let id = match editing {
            Some(id) if self.pages.accounts.profiles.iter().any(|p| p.id == id) => id.to_owned(),
            _ => {
                if self.pages.accounts.profiles.len() >= MAX_PROFILES {
                    self.status = StatusMessage::error(crate::i18n::tr(
                        "state.msg.too_many_account_profiles",
                    ));
                    return None;
                }
                profile_id_from(name, &self.pages.accounts.profiles)
            }
        };
        let provider =
            profile_provider_for(&self.pages.accounts.form_provider).unwrap_or("opengateway");
        let keys = parse_keys(keys_raw);
        let mut models = parse_models(models_raw);
        if models.is_empty()
            && let Some(existing) = self
                .pages
                .accounts
                .profiles
                .iter()
                .find(|profile| profile.id == id)
        {
            models.clone_from(&existing.models);
        }
        let existing_keys = self
            .pages
            .accounts
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .map(|profile| profile.api_keys.clone())
            .unwrap_or_default();
        let profile = AccountProfile {
            id: id.clone(),
            name: name.to_owned(),
            provider: provider.to_owned(),
            base_url: base_url.trim().trim_end_matches('/').to_owned(),
            api_keys: if keys.is_empty() { existing_keys } else { keys },
            default_model: default_model.trim().to_owned(),
            models,
        };
        if let Some(slot) = self
            .pages
            .accounts
            .profiles
            .iter_mut()
            .find(|profile| profile.id == id)
        {
            *slot = profile;
        } else {
            self.pages.accounts.profiles.push(profile);
        }
        if !self
            .pages
            .accounts
            .profiles
            .iter()
            .any(|profile| profile.id == self.pages.accounts.active)
        {
            self.pages.accounts.active = id.clone();
        }
        if !self.accounts_persist_with(Some(&id), None) {
            return None;
        }
        self.pages.accounts.last_note = format!("Saved profile: {name}");
        self.status = StatusMessage::success(crate::i18n::tr_args(
            "state.msg.saved_profile_name",
            &[(
                "name",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
            )],
        ));
        Some(id)
    }

    /// Fill the Accounts form fields from profile `id` for editing.
    pub fn accounts_edit_profile(&mut self, id: &str) {
        self.accounts_ensure_loaded();
        let Some(profile) = self
            .pages
            .accounts
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .cloned()
        else {
            return;
        };
        let keys = profile.api_keys.join("\n");
        let models: String = profile
            .models
            .iter()
            .map(|model| format!("{}={}", model.id, model.name))
            .collect::<Vec<_>>()
            .join("\n");
        self.pages.accounts.editing = Some(id.to_owned());
        profile
            .provider_id()
            .clone_into(&mut self.pages.accounts.form_provider);
        self.settings_set_text(SettingsField::AccountName, &profile.name);
        self.settings_set_text(SettingsField::AccountBaseUrl, &profile.base_url);
        self.settings_set_text(SettingsField::AccountKeys, &keys);
        self.settings_set_text(SettingsField::AccountModel, &profile.default_model);
        self.settings_set_text(SettingsField::AccountModels, &models);
    }

    /// Save the Accounts form fields into a new or edited profile.
    pub fn accounts_save_form(&mut self) {
        let editing = self.pages.accounts.editing.clone();
        let name = self
            .settings_ui()
            .text(SettingsField::AccountName)
            .to_owned();
        let base_url = self
            .settings_ui()
            .text(SettingsField::AccountBaseUrl)
            .to_owned();
        let keys = self
            .settings_ui()
            .text(SettingsField::AccountKeys)
            .to_owned();
        let default_model = self
            .settings_ui()
            .text(SettingsField::AccountModel)
            .to_owned();
        let models = self
            .settings_ui()
            .text(SettingsField::AccountModels)
            .to_owned();
        if self
            .accounts_save_profile(
                editing.as_deref(),
                &name,
                &base_url,
                &keys,
                &default_model,
                &models,
            )
            .is_some()
        {
            // A saved key has to reach the model list without a second click.
            self.accounts_rediscover();
            self.pages.accounts.editing = None;
            self.settings_blur();
        }
    }

    /// Clear the Accounts form for a new profile.
    /// Clear the Accounts pane search field.
    pub fn accounts_clear_search(&mut self) {
        self.settings_set_text(SettingsField::AccountSearch, "");
    }

    pub fn accounts_form_clear(&mut self) {
        self.pages.accounts.editing = None;
        self.pages.accounts.form_provider.clear();
        for field in SettingsField::ACCOUNT_FORM {
            self.settings_set_text(field, "");
        }
    }

    /// Remove profile `id`; the active profile moves to the first remaining one.
    pub fn accounts_remove(&mut self, id: &str) {
        self.accounts_ensure_loaded();
        if !self
            .pages
            .accounts
            .profiles
            .iter()
            .any(|profile| profile.id == id)
            || !self.settings_confirm(crate::Confirm::AccountRemove(id.to_owned()))
        {
            return;
        }
        let provider = self
            .pages
            .accounts
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .and_then(|profile| profile_provider_for(profile.provider_id()));
        self.pages
            .accounts
            .profiles
            .retain(|profile| profile.id != id);
        // The removed profile's keys must not stay in the file.
        let dropped = provider.filter(|provider| {
            !self
                .pages
                .accounts
                .profiles
                .iter()
                .any(|profile| profile.provider_id() == *provider)
        });
        if self.pages.accounts.active == id {
            let next = self
                .pages
                .accounts
                .profiles
                .first()
                .map(|profile| profile.id.clone())
                .unwrap_or_default();
            self.pages.accounts.active = next;
        }
        if self.pages.accounts.editing.as_deref() == Some(id) {
            self.pages.accounts.editing = None;
        }
        if self.accounts_persist_with(None, dropped) {
            self.accounts_rediscover();
            self.pages.accounts.last_note = crate::i18n::tr("state.msg.profile_removed");
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.profile_removed"));
        }
    }

    fn accounts_rediscover(&mut self) {
        self.providers = Arc::new(ProviderRegistry::discover_in(&self.data_dir));
        self.ensure_valid_model();
        self.refresh_model_catalog();
    }

    /// The provider the Accounts form configures.
    #[must_use]
    pub fn accounts_form_provider(&self) -> &'static str {
        profile_provider_for(&self.pages.accounts.form_provider).unwrap_or("opengateway")
    }

    pub fn accounts_set_form_provider(&mut self, provider: &str) {
        if let Some(provider) = profile_provider_for(provider) {
            provider.clone_into(&mut self.pages.accounts.form_provider);
        }
    }

    /// Open Settings > AI Accounts with the form set up to add a key (or, for Ollama, a server
    /// address) for model provider `provider_id`.
    pub fn accounts_open_key_form(&mut self, provider_id: &str) {
        let Some(provider) = profile_provider_for(provider_id) else {
            self.show_settings_pane(crate::SettingsPane::Accounts);
            return;
        };
        self.accounts_ensure_loaded();
        self.show_settings_pane(crate::SettingsPane::Accounts);
        let existing = self
            .pages
            .accounts
            .profiles
            .iter()
            .find(|profile| profile.provider_id() == provider)
            .map(|profile| profile.id.clone());
        match existing {
            Some(id) => self.accounts_edit_profile(&id),
            None => {
                self.accounts_form_clear();
                self.accounts_set_form_provider(provider);
                let label = crate::i18n::tr(&format!("chat_agents.provider.{provider}"));
                self.settings_set_text(SettingsField::AccountName, &label);
            }
        }
        self.settings_focus_field(if provider == "ollama" {
            SettingsField::AccountBaseUrl
        } else {
            SettingsField::AccountKeys
        });
        // The form sits far down the pane: bring the field the person asked for into view.
        self.settings_reveal("accounts-keys");
    }

    /// Whether the Accounts form is editing an existing profile.
    pub fn accounts_editing(&self) -> Option<&str> {
        self.pages.accounts.editing.as_deref()
    }

    /// The newest rate-limit or quota event in the transcripts, when one exists.
    ///
    /// Provider responses are not exposed with their headers, so this reports what the provider
    /// said in the failure text and never invents header figures.
    pub fn accounts_limit_note(&self) -> Option<LimitNote> {
        let now = now_secs();
        for session in &self.sessions {
            for msg in session.messages.iter().rev() {
                if !msg.error {
                    continue;
                }
                let lower = msg.text.to_lowercase();
                let (kind, label): (&'static str, &'static str) = if lower.contains("rate-limited")
                    || lower.contains("rate limit")
                    || lower.contains("rate_limit")
                    || lower.contains("429")
                {
                    ("Rate limit", "Rate limited")
                } else if lower.contains("usage limit")
                    || lower.contains("usage_limit")
                    || lower.contains("quota")
                    || lower.contains("402")
                {
                    ("Quota", "Usage limit reached")
                } else {
                    continue;
                };
                return Some(LimitNote {
                    kind,
                    text: label.to_owned(),
                    session: session.title.clone(),
                    since: session.updated.min(now),
                });
            }
        }
        None
    }

    /// Select a profile by id or name (case-insensitive).
    pub fn accounts_select_by_name(&mut self, query: &str) -> bool {
        self.accounts_ensure_loaded();
        let wanted = query.trim().trim_start_matches('@');
        let found = self
            .pages
            .accounts
            .profiles
            .iter()
            .find(|profile| {
                profile.id.eq_ignore_ascii_case(wanted) || profile.name.eq_ignore_ascii_case(wanted)
            })
            .map(|profile| profile.id.clone());
        if let Some(id) = found {
            self.accounts_select(&id);
            true
        } else {
            false
        }
    }

    /// `/account [name]`: list or switch profiles; with no argument open Settings on the pane.
    pub(crate) fn slash_account(&mut self, rest: &str) {
        let query = rest.trim();
        if query.is_empty() {
            let rows = self.accounts_rows();
            let active = rows.iter().find(|row| row.active).map(|row| row.id.clone());
            let lines: Vec<String> = rows
                .iter()
                .map(|row| {
                    format!(
                        "{} {} · {} · {} keys · {}",
                        if Some(&row.id) == active.as_ref() {
                            "*"
                        } else {
                            " "
                        },
                        row.name,
                        row.base_host,
                        row.keys,
                        row.default_model
                    )
                })
                .collect();
            self.push_system(crate::i18n::tr_with(
                "korean.msg.account_profiles_use_account_name",
                &[("a1", &(lines.join(" | ")))],
            ));
            self.show_settings_pane(crate::SettingsPane::Agent);
            return;
        }
        if !self.accounts_select_by_name(query) {
            self.push_system(crate::i18n::tr_with(
                "korean.msg.unknown_account_profile",
                &[("query", &query)],
            ));
        }
    }

    /// Reload profiles from disk (entering the pane or after external edits).
    pub fn accounts_reload(&mut self) {
        self.pages.accounts.loaded = false;
        self.accounts_ensure_loaded();
    }
}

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
