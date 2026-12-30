//! Account actions on `State`.

use super::*;

impl State {
    /// Path of the private provider config that holds profiles.
    pub fn accounts_path(&self) -> PathBuf {
        provider_config_path(&self.host.data_dir)
    }

    /// User-facing path of the provider config, with the home folder written `~`.
    pub fn accounts_path_note(&self) -> String {
        self.tilde_path(&self.accounts_path().display().to_string())
    }

    pub(super) fn accounts_ensure_loaded(&mut self) {
        if self.pages.accounts.loaded {
            return;
        }
        self.pages.accounts.loaded = true;
        let path = self.accounts_path();
        let (profiles, active, _) = load_file(&path);
        self.pages.accounts.profiles = profiles;
        self.pages.accounts.active = active;
    }

    pub(super) fn accounts_persist(&mut self) -> bool {
        self.accounts_persist_with(None, None)
    }

    /// Persist, also mirroring `saved` (a profile of another provider than the active one) and
    /// dropping the block of a provider whose last profile was removed.
    pub(super) fn accounts_persist_with(
        &mut self,
        saved: Option<&str>,
        dropped: Option<&str>,
    ) -> bool {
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
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.could_not_create_config_folder_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
            return false;
        }
        if let Err(err) = lumen_core::fsutil::write_private(&path, text) {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.could_not_save_accounts_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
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
                self.models
                    .providers
                    .find(provider, model)
                    .map(|spec| (spec.provider.clone(), spec.id.clone()))
                    .or_else(|| {
                        self.models
                            .providers
                            .models()
                            .iter()
                            .find(|spec| spec.id == wanted || spec.id.ends_with(model))
                            .map(|spec| (spec.provider.clone(), spec.id.clone()))
                    })
            } else {
                self.models
                    .providers
                    .models()
                    .iter()
                    .find(|spec| spec.id == wanted || spec.id.ends_with(wanted))
                    .map(|spec| (spec.provider.clone(), spec.id.clone()))
            };
            if let Some((provider, model)) = found {
                self.models.provider.clone_from(&provider);
                self.models.model = model.clone();
                applied = format!(" · {model}");
            }
        }
        self.ensure_valid_model();
        let note = lumen_i18n::tr_args(
            "state.msg.profile_name_applied",
            &[
                (
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(profile.name))),
                ),
                (
                    "applied",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&applied)),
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
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.account_profile_name",
                &[(
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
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
                StatusMessage::error(lumen_i18n::tr("state.msg.profile_name_is_required"));
            return None;
        }
        let id = match editing {
            Some(id) if self.pages.accounts.profiles.iter().any(|p| p.id == id) => id.to_owned(),
            _ => {
                if self.pages.accounts.profiles.len() >= MAX_PROFILES {
                    self.status =
                        StatusMessage::error(lumen_i18n::tr("state.msg.too_many_account_profiles"));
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
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "state.msg.saved_profile_name",
            &[(
                "name",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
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
        self.accounts_remove_confirmed(id);
    }

    /// Remove profile `id` after the user confirmed it.
    pub(crate) fn accounts_remove_confirmed(&mut self, id: &str) {
        self.accounts_ensure_loaded();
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
            self.pages.accounts.last_note = lumen_i18n::tr("state.msg.profile_removed");
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.profile_removed"));
        }
    }

    pub(crate) fn accounts_rediscover(&mut self) {
        self.models.providers = Arc::new(ProviderRegistry::discover_in(&self.host.data_dir));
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
                let label = lumen_i18n::tr(&format!("chat_agents.provider.{provider}"));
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
        for session in &self.chats.sessions {
            for msg in session.messages.iter().rev() {
                if !msg.error {
                    continue;
                }
                let failure = lumen_provider::Failure::from_text(msg.text.as_str());
                let Some(kind) = crate::usage_limit::classify_limit(&failure) else {
                    continue;
                };
                let (kind, label): (&'static str, &'static str) = match kind {
                    crate::usage_limit::UsageLimitKind::Rate => ("Rate limit", "Rate limited"),
                    crate::usage_limit::UsageLimitKind::Usage => ("Quota", "Usage limit reached"),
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
            self.push_system(lumen_i18n::tr_with(
                "korean.msg.account_profiles_use_account_name",
                &[("a1", &(lines.join(" | ")))],
            ));
            self.show_settings_pane(crate::SettingsPane::Agent);
            return;
        }
        if !self.accounts_select_by_name(query) {
            self.push_system(lumen_i18n::tr_with(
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
