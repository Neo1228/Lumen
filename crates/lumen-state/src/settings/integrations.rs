//! Settings > Integrations: connect review providers (GitHub, GitLab, Bitbucket, Azure DevOps, Gitea)
//! and task providers (Linear, Jira). Tokens go to the secret store, never to this state or to the
//! account book; every network step runs on a worker and reports back through `spawn_task`.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lumen_common::secrets::SecretStore;
use lumen_core::timeutil::now_secs;
use lumen_integrations::accounts::{
    Account, AccountBook, AuthKind, CredentialSource, Provider, StoredCredentials, Unconnected,
    install_source, secret_account,
};
use lumen_integrations::connect;
use lumen_integrations::forge::{AuthStatus, cli_authenticated, cli_token};
use lumen_integrations::oauth::{
    CodeFlow, DeviceCode, DeviceFlow, DeviceHost, Loopback, Pkce, TokenSet,
};

use super::SettingsField;
use crate::State;

mod apply;
mod model;
mod signin;
use apply::{open_store, status_to_state};
use model::Outcome;
pub use model::{AccountRow, Chip, DeviceUi, IntegrationsUi, ProviderState};

impl State {
    /// Install the credential source that lets forge clients read stored tokens.
    pub(crate) fn install_integration_credentials(&self) {
        install_source(Arc::new(StoredCredentials::lazy(&self.host.data_dir)));
    }

    /// Read-only view of the pane state.
    #[must_use]
    pub fn integrations(&self) -> &IntegrationsUi {
        &self.app.settings_ui.integrations
    }

    pub(crate) fn integrations_open(&mut self) {
        let dir = self.host.data_dir.clone();
        let ui = &mut self.app.settings_ui.integrations;
        if ui.loaded {
            return;
        }
        ui.loaded = true;
        ui.book = AccountBook::load(&dir);
        let store = ui.store.clone();
        let book = ui.book.clone();
        self.spawn_task(
            lumen_i18n::tr("korean.msg.checking_integrations"),
            move || {
                let mut found: Vec<(Provider, ProviderState)> = Vec::new();
                for provider in [Provider::GitHub, Provider::GitLab] {
                    let cli = provider.spec().cli.unwrap_or_default();
                    let present = lumen_integrations::forge::cli_available(cli);
                    found.push((
                        provider,
                        ProviderState {
                            cli_present: Some(present),
                            cli_authed: present && cli_authenticated(cli),
                            ..ProviderState::default()
                        },
                    ));
                }
                let store = open_store(store, &dir);
                let credentials = StoredCredentials::new(&dir, Arc::clone(&store));
                let mut checks: Vec<(Provider, Result<AuthStatus, String>)> = Vec::new();
                for provider in Provider::ALL {
                    if book.selected(provider).is_none() {
                        continue;
                    }
                    let status = match credentials.credential(provider, "") {
                        Some(cred) => connect::test_connection(&cred.account, &cred.secret),
                        None => Err(lumen_i18n::tr(
                            "korean.msg.the_saved_token_is_missing_enter_it_agai",
                        )),
                    };
                    checks.push((provider, status));
                }
                (store, found, checks)
            },
            |state, (store, found, checks)| {
                let ui = &mut state.app.settings_ui.integrations;
                ui.store = Some(store);
                for (provider, probe) in found {
                    ui.providers.insert(provider, probe);
                }
                for (provider, status) in checks {
                    let (_, mut next) = status_to_state(&status);
                    if let Some(old) = ui.providers.get(&provider) {
                        next.cli_present = old.cli_present;
                        next.cli_authed = old.cli_authed;
                    }
                    ui.providers.insert(provider, next);
                }
            },
        );
    }

    /// Expand or collapse a provider's setup form, prefilled from its selected account.
    pub fn integrations_toggle(&mut self, provider: Provider) {
        let ui = &mut self.app.settings_ui.integrations;
        if ui.expanded == Some(provider) {
            ui.expanded = None;
            return;
        }
        ui.expanded = Some(provider);
        ui.note.clear();
        let selected = ui.book.selected(provider).cloned();
        ui.editing = selected.as_ref().map(|a| a.id.clone());
        self.integrations_fill_form(provider, selected.as_ref());
    }

    fn integrations_fill_form(&mut self, provider: Provider, account: Option<&Account>) {
        let blank = Account::default();
        let account = account.unwrap_or(&blank);
        let url = if account.base_url.is_empty() {
            String::new()
        } else {
            account.base_url.clone()
        };
        let _ = provider;
        for (field, text) in [
            (SettingsField::IntegrationUrl, url.as_str()),
            (SettingsField::IntegrationUser, account.user.as_str()),
            (SettingsField::IntegrationToken, ""),
            (
                SettingsField::IntegrationWorkspace,
                account.workspace.as_str(),
            ),
            (SettingsField::IntegrationProject, account.project.as_str()),
            (
                SettingsField::IntegrationClientId,
                account.client_id.as_str(),
            ),
        ] {
            self.settings_set_text(field, text);
        }
    }

    /// Start adding another account to the open provider.
    pub fn integrations_add_another(&mut self, provider: Provider) {
        self.app.settings_ui.integrations.editing = None;
        self.app.settings_ui.integrations.note.clear();
        self.integrations_fill_form(provider, None);
    }

    /// Use the saved account `id` for requests and show it in the form.
    pub fn integrations_select(&mut self, provider: Provider, id: &str) {
        let dir = self.host.data_dir.clone();
        let ui = &mut self.app.settings_ui.integrations;
        ui.book.select(provider, id);
        let saved = ui.book.save(&dir);
        ui.editing = Some(id.to_owned());
        let account = ui.book.of(provider).find(|a| a.id == id).cloned();
        self.integrations_fill_form(provider, account.as_ref());
        self.integrations_test(provider);
        self.report_save(saved);
    }

    /// Deterministic content for screenshots and view tests: no network, no secret store. The plain
    /// scene is the pane as a first run shows it (nothing installed, nothing connected).
    pub(crate) fn scene_settings_integrations(&mut self) {
        // Loaded first, so entering the pane does not probe the machine's own `gh` and `glab`.
        self.app.settings_ui.integrations.loaded = true;
        self.show_settings_pane(super::SettingsPane::Integrations);
        let ui = &mut self.app.settings_ui.integrations;
        for provider in [Provider::GitHub, Provider::GitLab] {
            ui.providers.insert(
                provider,
                ProviderState {
                    cli_present: Some(false),
                    ..ProviderState::default()
                },
            );
        }
    }

    /// The pane with a connected Linear workspace, a connected GitHub CLI and the Gitea form open.
    pub(crate) fn scene_settings_integrations_open(&mut self) {
        self.scene_settings_integrations();
        let ui = &mut self.app.settings_ui.integrations;
        ui.providers.insert(
            Provider::GitHub,
            ProviderState {
                cli_present: Some(true),
                cli_authed: true,
                ..ProviderState::default()
            },
        );
        let linear = Account {
            id: "acme".into(),
            provider: Provider::Linear.id().into(),
            label: "Linear Acme".into(),
            workspace: "acme".into(),
            ..Account::default()
        };
        ui.book.upsert(linear);
        ui.providers.insert(
            Provider::Linear,
            ProviderState {
                checked: Some(Chip::Connected),
                user: "Ada (Acme Inc)".into(),
                rate: "4998/5000 left, resets in 59 min".into(),
                ..ProviderState::default()
            },
        );
        ui.expanded = Some(Provider::Gitea);
    }
}
