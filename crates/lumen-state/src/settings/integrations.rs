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
    Account, AccountBook, AuthKind, CredentialSource, Provider, StoredCredentials, install_source,
    secret_account,
};
use lumen_integrations::connect;
use lumen_integrations::forge::{AuthStatus, cli_authenticated, cli_token};
use lumen_integrations::oauth::{
    CodeFlow, DeviceCode, DeviceFlow, DeviceHost, Loopback, Pkce, TokenSet,
};

use super::SettingsField;
use crate::State;

/// How long the loopback listener waits for the browser redirect.
const OAUTH_TIMEOUT: Duration = Duration::from_secs(300);

/// The status word on a provider row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    /// A check is running.
    Checking,
    /// The provider's CLI is missing and no account is saved.
    NotInstalled,
    /// Nothing saved for a provider that needs setup.
    NotConfigured,
    /// Nothing saved for a provider that works without setup.
    OptionalSetup,
    /// Nothing saved.
    NotConnected,
    /// The credential works.
    Connected,
    /// The host rejected the saved credential.
    Rejected,
    /// The host could not be reached or answered unexpectedly.
    Unreachable,
}

impl Chip {
    /// English label (catalogued for Korean in the view).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Checking => "Checking",
            Self::NotInstalled => "Not installed",
            Self::NotConfigured => "Not configured",
            Self::OptionalSetup => "Optional setup",
            Self::NotConnected => "Not connected",
            Self::Connected => "Connected",
            Self::Rejected => "Token rejected",
            Self::Unreachable => "Can't reach host",
        }
    }
}

/// What the pane knows about one provider.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderState {
    /// Result of the last check, if any ran.
    pub checked: Option<Chip>,
    /// Signed-in user or workspace.
    pub user: String,
    /// Scopes the token carries.
    pub scopes: Vec<String>,
    /// Rate-limit line.
    pub rate: String,
    /// One-line detail (API version, `via gh`, failure text).
    pub detail: String,
    /// The provider's CLI answered (`gh`, `glab`).
    pub cli_present: Option<bool>,
    /// The provider's CLI is signed in.
    pub cli_authed: bool,
}

/// A device sign-in in progress.
#[derive(Clone, Debug)]
pub struct DeviceUi {
    /// Provider being signed in.
    pub provider: Provider,
    /// Code the user types.
    pub user_code: String,
    /// Page to open.
    pub uri: String,
    /// Set to stop polling.
    pub cancel: Arc<AtomicBool>,
}

/// One saved account as the pane lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRow {
    /// Account id.
    pub id: String,
    /// Label.
    pub label: String,
    /// `host · user` detail.
    pub detail: String,
    /// The account requests use.
    pub selected: bool,
}

/// State of the Integrations pane.
#[derive(Debug, Default)]
pub struct IntegrationsUi {
    pub(crate) loaded: bool,
    pub(crate) expanded: Option<Provider>,
    pub(crate) book: AccountBook,
    pub(crate) providers: HashMap<Provider, ProviderState>,
    pub(crate) busy: Option<Provider>,
    pub(crate) note: String,
    pub(crate) device: Option<DeviceUi>,
    pub(crate) store: Option<Arc<SecretStore>>,
    /// Account id being edited (`None`: adding).
    pub(crate) editing: Option<String>,
    /// Pages Lumen asked the browser to open (a browser is never launched under test).
    pub(crate) opened: Vec<String>,
}

impl IntegrationsUi {
    /// The provider whose setup form is open.
    #[must_use]
    pub const fn expanded(&self) -> Option<Provider> {
        self.expanded
    }

    /// A provider is being checked or saved.
    #[must_use]
    pub const fn busy(&self) -> Option<Provider> {
        self.busy
    }

    /// Last message of the pane.
    #[must_use]
    pub fn note(&self) -> &str {
        &self.note
    }

    /// The device sign-in in progress.
    #[must_use]
    pub const fn device(&self) -> Option<&DeviceUi> {
        self.device.as_ref()
    }

    /// Saved accounts of `provider`.
    #[must_use]
    pub fn accounts(&self, provider: Provider) -> Vec<AccountRow> {
        let selected = self.book.selected(provider).map(|a| a.id.clone());
        self.book
            .of(provider)
            .map(|account| {
                let mut detail = Vec::new();
                for part in [
                    account.host(),
                    account.user.clone(),
                    account.workspace.clone(),
                ] {
                    if !part.is_empty() {
                        detail.push(part);
                    }
                }
                AccountRow {
                    id: account.id.clone(),
                    label: account.label.clone(),
                    detail: detail.join(" · "),
                    selected: Some(&account.id) == selected.as_ref(),
                }
            })
            .collect()
    }

    /// The pane's knowledge of `provider`.
    #[must_use]
    pub fn provider(&self, provider: Provider) -> ProviderState {
        self.providers.get(&provider).cloned().unwrap_or_default()
    }

    /// The status word for `provider`.
    #[must_use]
    pub fn chip(&self, provider: Provider) -> Chip {
        if self.busy == Some(provider) {
            return Chip::Checking;
        }
        let state = self.provider(provider);
        let has_account = self.book.of(provider).next().is_some();
        if let Some(chip) = state.checked.filter(|_| has_account) {
            return chip;
        }
        if has_account {
            return Chip::Checking;
        }
        match provider {
            Provider::GitHub | Provider::GitLab => {
                if state.cli_authed {
                    Chip::Connected
                } else if state.cli_present == Some(true) {
                    Chip::NotConnected
                } else {
                    Chip::NotInstalled
                }
            }
            Provider::Bitbucket | Provider::AzureDevOps => Chip::NotConfigured,
            Provider::Gitea => Chip::OptionalSetup,
            Provider::Linear | Provider::Jira => Chip::NotConnected,
        }
    }

    /// The CLI of `provider` (`gh`, `glab`), when it has one.
    #[must_use]
    pub const fn cli(provider: Provider) -> Option<&'static str> {
        match provider {
            Provider::GitHub => Some("gh"),
            Provider::GitLab => Some("glab"),
            _ => None,
        }
    }
}

fn status_to_state(status: &Result<AuthStatus, String>) -> (Chip, ProviderState) {
    match status {
        Ok(ok) if ok.connected => (
            Chip::Connected,
            ProviderState {
                checked: Some(Chip::Connected),
                user: ok.user.clone(),
                scopes: ok.scopes.clone(),
                rate: ok
                    .rate_limit
                    .as_ref()
                    .map(|limit| limit.summary(now_secs()))
                    .unwrap_or_default(),
                detail: ok.api_version.clone(),
                ..ProviderState::default()
            },
        ),
        Ok(_) => (
            Chip::Rejected,
            ProviderState {
                checked: Some(Chip::Rejected),
                detail: crate::i18n::tr("korean.msg.the_host_rejected_the_token"),
                ..ProviderState::default()
            },
        ),
        Err(message) => (
            Chip::Unreachable,
            ProviderState {
                checked: Some(Chip::Unreachable),
                detail: message.clone(),
                ..ProviderState::default()
            },
        ),
    }
}

/// Result of a save or test worker.
struct Outcome {
    provider: Provider,
    book: Option<AccountBook>,
    store: Arc<SecretStore>,
    status: Result<AuthStatus, String>,
    /// The credential was refused: nothing was saved.
    discarded: bool,
}

fn open_store(existing: Option<Arc<SecretStore>>, dir: &std::path::Path) -> Arc<SecretStore> {
    existing.unwrap_or_else(|| Arc::new(SecretStore::open(dir)))
}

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
            crate::i18n::tr("korean.msg.checking_integrations"),
            move || {
                let mut found: Vec<(Provider, ProviderState)> = Vec::new();
                for provider in [Provider::GitHub, Provider::GitLab] {
                    let cli = IntegrationsUi::cli(provider).unwrap_or_default();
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
                        None => Err(crate::i18n::tr(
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

    fn integrations_form_account(&self, provider: Provider) -> Account {
        let ui = &self.app.settings_ui;
        let text = |field| ui.text(field).trim().to_owned();
        let url = text(SettingsField::IntegrationUrl);
        let user = text(SettingsField::IntegrationUser);
        let existing = ui
            .integrations
            .editing
            .as_ref()
            .and_then(|id| ui.integrations.book.of(provider).find(|a| &a.id == id));
        let id = existing.map_or_else(
            || {
                let seed = if url.is_empty() {
                    provider.id().to_owned()
                } else {
                    lumen_integrations::accounts::host_of(&url)
                };
                ui.integrations.book.fresh_id(provider, &seed)
            },
            |a| a.id.clone(),
        );
        let auth = if user.is_empty() {
            AuthKind::Token
        } else {
            AuthKind::Basic
        };
        let label = existing.map_or_else(
            || {
                let host = lumen_integrations::accounts::host_of(&url);
                if host.is_empty() {
                    provider.label().to_owned()
                } else {
                    format!("{} {host}", provider.label())
                }
            },
            |a| a.label.clone(),
        );
        Account {
            id,
            provider: provider.id().to_owned(),
            label,
            base_url: url.trim_end_matches('/').to_owned(),
            user,
            workspace: text(SettingsField::IntegrationWorkspace),
            project: text(SettingsField::IntegrationProject),
            client_id: text(SettingsField::IntegrationClientId),
            auth,
            ..Account::default()
        }
    }

    /// Save the open form: test the token first, store it only when the host does not refuse it.
    pub fn integrations_save(&mut self, provider: Provider) {
        let account = self.integrations_form_account(provider);
        let typed = self
            .app
            .settings_ui
            .text(SettingsField::IntegrationToken)
            .trim()
            .to_owned();
        let ui = &mut self.app.settings_ui.integrations;
        let editing = ui.editing.is_some();
        if typed.is_empty() && !editing {
            ui.note =
                crate::i18n::tr_with("korean.msg.needs_a_token", &[("a1", &provider.label())]);
            return;
        }
        if !typed.is_empty()
            && let Some(problem) = connect::validation_problem(&account, &typed)
        {
            ui.note = problem;
            return;
        }
        if ui.busy.is_some() {
            return;
        }
        ui.busy = Some(provider);
        ui.note.clear();
        let dir = self.host.data_dir.clone();
        let store = ui.store.clone();
        let mut book = ui.book.clone();
        self.spawn_task(
            format!("Connecting {}", provider.label()),
            move || {
                let store = open_store(store, &dir);
                let key = secret_account(&account);
                let secret = if typed.is_empty() {
                    match store.get(&key) {
                        Ok(Some(secret)) => secret,
                        _ => {
                            return Outcome {
                                provider,
                                book: None,
                                store,
                                status: Err(crate::i18n::tr(
                                    "korean.msg.the_saved_token_is_missing_enter_it_agai",
                                )),
                                discarded: true,
                            };
                        }
                    }
                } else {
                    typed
                };
                let status = connect::test_connection(&account, &secret);
                if matches!(&status, Ok(ok) if !ok.connected) {
                    return Outcome {
                        provider,
                        book: None,
                        store,
                        status,
                        discarded: true,
                    };
                }
                let saved = store
                    .put(&key, &secret)
                    .map_err(|e| e.to_string())
                    .and_then(|_| {
                        book.upsert(account.clone());
                        book.select(provider, &account.id);
                        book.save(&dir)
                    });
                match saved {
                    Ok(()) => Outcome {
                        provider,
                        book: Some(book),
                        store,
                        status,
                        discarded: false,
                    },
                    Err(message) => Outcome {
                        provider,
                        book: None,
                        store,
                        status: Err(message),
                        discarded: true,
                    },
                }
            },
            Self::integrations_apply,
        );
    }

    fn integrations_apply(&mut self, outcome: Outcome) {
        let provider = outcome.provider;
        let (chip, mut next) = status_to_state(&outcome.status);
        let ui = &mut self.app.settings_ui.integrations;
        ui.busy = None;
        ui.store = Some(outcome.store);
        if let Some(old) = ui.providers.get(&provider) {
            next.cli_present = old.cli_present;
            next.cli_authed = old.cli_authed;
        }
        if outcome.discarded {
            ui.note = match &outcome.status {
                Ok(_) => crate::i18n::tr_with(
                    "korean.msg.rejected_the_token_nothing_was_saved",
                    &[("a1", &provider.label())],
                ),
                Err(message) => message.clone(),
            };
            if ui.book.of(provider).next().is_none() {
                ui.providers.remove(&provider);
            }
            return;
        }
        if let Some(book) = outcome.book {
            let editing = book.selected(provider).map(|a| a.id.clone());
            ui.book = book;
            ui.editing = editing;
        }
        ui.note = match chip {
            Chip::Connected => crate::i18n::tr_with(
                "korean.msg.connected_as",
                &[("a1", &provider.label()), ("a2", &next.user)],
            ),
            _ => crate::i18n::tr_with(
                "korean.msg.saved_but_could_not_be_verified",
                &[("a1", &provider.label()), ("a2", &next.detail)],
            ),
        };
        ui.providers.insert(provider, next);
        self.settings_set_text(SettingsField::IntegrationToken, "");
    }

    /// Re-test the selected account of `provider`.
    pub fn integrations_test(&mut self, provider: Provider) {
        let dir = self.host.data_dir.clone();
        let ui = &mut self.app.settings_ui.integrations;
        let Some(account) = ui.book.selected(provider).cloned() else {
            ui.note = crate::i18n::tr_with(
                "korean.msg.has_no_saved_account",
                &[("a1", &provider.label())],
            );
            return;
        };
        if ui.busy.is_some() {
            return;
        }
        ui.busy = Some(provider);
        let store = ui.store.clone();
        self.spawn_task(
            format!("Testing {}", provider.label()),
            move || {
                let store = open_store(store, &dir);
                let credentials = StoredCredentials::new(&dir, Arc::clone(&store));
                let status = match credentials.credential(provider, "") {
                    Some(cred) if cred.account.id == account.id => {
                        connect::test_connection(&cred.account, &cred.secret)
                    }
                    Some(_) => Err(crate::i18n::tr(
                        "korean.msg.the_saved_token_is_missing_enter_it_agai",
                    )),
                    None => Err(crate::i18n::tr(
                        "korean.msg.the_saved_token_is_missing_enter_it_agai",
                    )),
                };
                Outcome {
                    provider,
                    book: None,
                    store,
                    status,
                    discarded: false,
                }
            },
            Self::integrations_apply,
        );
    }

    /// Remove the selected account of `provider` and its stored token.
    pub fn integrations_disconnect(&mut self, provider: Provider) {
        let dir = self.host.data_dir.clone();
        let ui = &mut self.app.settings_ui.integrations;
        let Some(account) = ui.book.selected(provider).cloned() else {
            return;
        };
        let key = secret_account(&account);
        let store = open_store(ui.store.clone(), &dir);
        let result = store.delete(&key);
        ui.store = Some(store);
        ui.book.remove(provider, &account.id);
        let saved = ui.book.save(&dir);
        ui.providers.entry(provider).and_modify(|p| {
            p.checked = None;
            p.user.clear();
            p.scopes.clear();
            p.rate.clear();
            p.detail.clear();
        });
        ui.editing = ui.book.selected(provider).map(|a| a.id.clone());
        ui.note = match result {
            Ok(()) => format!("{} disconnected.", provider.label()),
            Err(err) => crate::i18n::tr_with(
                "korean.msg.disconnected_but_the_token_could_not_be",
                &[("a1", &provider.label()), ("err", &err)],
            ),
        };
        let selected = ui.book.selected(provider).cloned();
        self.integrations_fill_form(provider, selected.as_ref());
        self.report_save(saved);
    }

    /// Copy the token the provider's CLI holds (`gh auth token`) into the secret store.
    pub fn integrations_use_cli(&mut self, provider: Provider) {
        let Some(cli) = IntegrationsUi::cli(provider) else {
            return;
        };
        if provider != Provider::GitHub {
            self.app.settings_ui.integrations.note =
                crate::i18n::tr("korean.msg.glab_keeps_its_own_token_paste_a_persona").to_owned();
            return;
        }
        let host = lumen_integrations::accounts::host_of(
            self.app
                .settings_ui
                .text(SettingsField::IntegrationUrl)
                .trim(),
        );
        let dir = self.host.data_dir.clone();
        let ui = &mut self.app.settings_ui.integrations;
        if ui.busy.is_some() {
            return;
        }
        ui.busy = Some(provider);
        let store = ui.store.clone();
        let mut book = ui.book.clone();
        let base = self
            .app
            .settings_ui
            .text(SettingsField::IntegrationUrl)
            .trim()
            .trim_end_matches('/')
            .to_owned();
        self.spawn_task(
            crate::i18n::tr("korean.msg.reading_the_gh_token"),
            move || {
                let store = open_store(store, &dir);
                let token = match cli_token(cli, &host) {
                    Ok(token) => token,
                    Err(message) => {
                        return Outcome {
                            provider,
                            book: None,
                            store,
                            status: Err(message),
                            discarded: true,
                        };
                    }
                };
                let id = book.fresh_id(provider, if host.is_empty() { "gh" } else { &host });
                let account = Account {
                    id,
                    provider: provider.id().to_owned(),
                    label: if host.is_empty() {
                        crate::i18n::tr("korean.msg.github_gh")
                    } else {
                        crate::i18n::tr_with("korean.msg.github_gh_2", &[("host", &host)])
                    },
                    base_url: base,
                    auth: AuthKind::Cli,
                    ..Account::default()
                };
                let status = connect::test_connection(&account, &token);
                if matches!(&status, Ok(ok) if !ok.connected) {
                    return Outcome {
                        provider,
                        book: None,
                        store,
                        status,
                        discarded: true,
                    };
                }
                let saved = store
                    .put(&secret_account(&account), &token)
                    .map_err(|e| e.to_string())
                    .and_then(|_| {
                        book.upsert(account.clone());
                        book.select(provider, &account.id);
                        book.save(&dir)
                    });
                match saved {
                    Ok(()) => Outcome {
                        provider,
                        book: Some(book),
                        store,
                        status,
                        discarded: false,
                    },
                    Err(message) => Outcome {
                        provider,
                        book: None,
                        store,
                        status: Err(message),
                        discarded: true,
                    },
                }
            },
            Self::integrations_apply,
        );
    }

    /// Begin the device sign-in (GitHub, GitLab) with the client id in the form.
    pub fn integrations_device_start(&mut self, provider: Provider) {
        let host = match provider {
            Provider::GitHub => DeviceHost::GitHub,
            Provider::GitLab => DeviceHost::GitLab,
            _ => return,
        };
        let client_id = self
            .app
            .settings_ui
            .text(SettingsField::IntegrationClientId)
            .trim()
            .to_owned();
        let url = self
            .app
            .settings_ui
            .text(SettingsField::IntegrationUrl)
            .trim()
            .trim_end_matches('/')
            .to_owned();
        let ui = &mut self.app.settings_ui.integrations;
        if client_id.is_empty() {
            ui.note = crate::i18n::tr("korean.msg.enter_the_oauth_app_s_client_id_first_th");
            return;
        }
        if ui.device.is_some() || ui.busy.is_some() {
            return;
        }
        ui.busy = Some(provider);
        let base = if url.is_empty() {
            provider.default_base().to_owned()
        } else {
            url.clone()
        };
        let flow = DeviceFlow {
            host,
            base,
            client_id: client_id.clone(),
            scope: if provider == Provider::GitHub {
                "repo read:org".to_owned()
            } else {
                "api".to_owned()
            },
        };
        self.spawn_task(
            crate::i18n::tr_with("korean.msg.starting_sign_in", &[("a1", &provider.label())]),
            move || {
                flow.start()
                    .map(|code| (flow, code))
                    .map_err(|e| e.to_string())
            },
            move |state, result| match result {
                Ok((flow, code)) => {
                    state.integrations_device_wait(provider, flow, code, url, client_id)
                }
                Err(message) => {
                    let ui = &mut state.app.settings_ui.integrations;
                    ui.busy = None;
                    ui.note = message;
                }
            },
        );
    }

    fn integrations_device_wait(
        &mut self,
        provider: Provider,
        flow: DeviceFlow,
        code: DeviceCode,
        url: String,
        client_id: String,
    ) {
        let cancel = Arc::new(AtomicBool::new(false));
        let target = code
            .verification_uri_complete
            .clone()
            .unwrap_or_else(|| code.verification_uri.clone());
        let ui = &mut self.app.settings_ui.integrations;
        ui.device = Some(DeviceUi {
            provider,
            user_code: code.user_code.clone(),
            uri: target.clone(),
            cancel: Arc::clone(&cancel),
        });
        ui.note = crate::i18n::tr_with(
            "korean.msg.open_and_enter",
            &[("a1", &code.verification_uri), ("a2", &code.user_code)],
        );
        let store = ui.store.clone();
        let mut book = ui.book.clone();
        self.integrations_open_url(&target);
        let dir = self.host.data_dir.clone();
        self.spawn_task(
            crate::i18n::tr_with(
                "korean.msg.waiting_for_sign_in",
                &[("a1", &provider.label())],
            ),
            move || {
                let token = flow
                    .wait(
                        &code,
                        &mut |wait| {
                            let end = std::time::Instant::now() + wait;
                            while std::time::Instant::now() < end && !cancel.load(Ordering::SeqCst)
                            {
                                std::thread::sleep(Duration::from_millis(200));
                            }
                        },
                        &|| cancel.load(Ordering::SeqCst),
                    )
                    .map_err(|e| e.to_string());
                let store = open_store(store, &dir);
                let token: TokenSet = match token {
                    Ok(token) => token,
                    Err(message) => {
                        return Outcome {
                            provider,
                            book: None,
                            store,
                            status: Err(message),
                            discarded: true,
                        };
                    }
                };
                let host = lumen_integrations::accounts::host_of(&url);
                let account = Account {
                    id: book.fresh_id(
                        provider,
                        if host.is_empty() {
                            provider.id()
                        } else {
                            &host
                        },
                    ),
                    provider: provider.id().to_owned(),
                    label: crate::i18n::tr_with(
                        "korean.msg.device_sign_in",
                        &[("a1", &provider.label())],
                    ),
                    base_url: url,
                    client_id,
                    auth: AuthKind::OAuth,
                    ..Account::default()
                };
                let status = connect::test_connection(&account, &token.access_token);
                let saved = store
                    .put(&secret_account(&account), &token.access_token)
                    .map_err(|e| e.to_string())
                    .and_then(|_| {
                        book.upsert(account.clone());
                        book.select(provider, &account.id);
                        book.save(&dir)
                    });
                match saved {
                    Ok(()) => Outcome {
                        provider,
                        book: Some(book),
                        store,
                        status,
                        discarded: false,
                    },
                    Err(message) => Outcome {
                        provider,
                        book: None,
                        store,
                        status: Err(message),
                        discarded: true,
                    },
                }
            },
            |state, outcome| {
                state.app.settings_ui.integrations.device = None;
                state.integrations_apply(outcome);
            },
        );
    }

    /// Stop a device or browser sign-in in progress.
    pub fn integrations_cancel_signin(&mut self) {
        if let Some(device) = &self.app.settings_ui.integrations.device {
            device.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Open the device verification page again.
    pub fn integrations_open_verification(&mut self) {
        if let Some(uri) = self
            .app
            .settings_ui
            .integrations
            .device
            .as_ref()
            .map(|d| d.uri.clone())
        {
            self.integrations_open_url(&uri);
        }
    }

    fn integrations_open_url(&mut self, url: &str) {
        self.app
            .settings_ui
            .integrations
            .opened
            .push(url.to_owned());
        #[cfg(not(test))]
        {
            let _ = crate::os::open_in_browser(url);
        }
    }

    /// Linear OAuth (authorization code with PKCE) using the client id in the form.
    pub fn integrations_linear_oauth(&mut self) {
        let client_id = self
            .app
            .settings_ui
            .text(SettingsField::IntegrationClientId)
            .trim()
            .to_owned();
        if client_id.is_empty() {
            self.app.settings_ui.integrations.note =
                crate::i18n::tr("korean.msg.enter_the_linear_oauth_app_s_client_id_f");
            return;
        }
        self.integrations_oauth_with(CodeFlow::linear(&client_id), String::new());
    }

    /// Browser sign-in against explicit endpoints (production uses Linear's; tests use a stub).
    pub(crate) fn integrations_oauth_with(&mut self, flow: CodeFlow, api_base: String) {
        let client_id = flow.client_id.clone();
        let ui = &mut self.app.settings_ui.integrations;
        if ui.busy.is_some() {
            return;
        }
        let listener = match Loopback::bind() {
            Ok(listener) => listener,
            Err(err) => {
                ui.note = crate::error_text::localize(&err.to_string());
                return;
            }
        };
        let redirect = listener.redirect_uri();
        let pkce = Pkce::generate();
        let state_token =
            lumen_common::hash::sha256_hex(format!("{}{}", now_secs(), pkce.challenge).as_bytes())
                [..32]
                .to_owned();
        let url = flow.authorize(&redirect, &state_token, &pkce);
        self.integrations_open_url(&url);
        let ui = &mut self.app.settings_ui.integrations;
        ui.busy = Some(Provider::Linear);
        ui.note = crate::i18n::tr("korean.msg.finish_signing_in_to_linear_in_your_brow");
        let cancel = Arc::new(AtomicBool::new(false));
        ui.device = Some(DeviceUi {
            provider: Provider::Linear,
            user_code: String::new(),
            uri: url,
            cancel: Arc::clone(&cancel),
        });
        let dir = self.host.data_dir.clone();
        let store = ui.store.clone();
        let mut book = ui.book.clone();
        self.spawn_task(
            crate::i18n::tr("korean.msg.waiting_for_linear_sign_in"),
            move || {
                let store = open_store(store, &dir);
                let provider = Provider::Linear;
                let tokens = listener
                    .wait(&state_token, OAUTH_TIMEOUT, &|| {
                        cancel.load(Ordering::SeqCst)
                    })
                    .and_then(|callback| flow.exchange(&callback.code, &redirect, &pkce))
                    .map_err(|e| e.to_string());
                let tokens = match tokens {
                    Ok(tokens) => tokens,
                    Err(message) => {
                        return Outcome {
                            provider,
                            book: None,
                            store,
                            status: Err(message),
                            discarded: true,
                        };
                    }
                };
                let account = Account {
                    id: book.fresh_id(provider, "oauth"),
                    provider: provider.id().to_owned(),
                    label: crate::i18n::tr("korean.msg.linear_oauth"),
                    base_url: api_base,
                    client_id,
                    auth: AuthKind::OAuth,
                    token_url: flow.token_url.clone(),
                    expires_at: tokens
                        .expires_in
                        .map_or(0, |seconds| now_secs().saturating_add(seconds)),
                    ..Account::default()
                };
                let key = secret_account(&account);
                let mut saved = store
                    .put(&key, &tokens.access_token)
                    .map(|_| ())
                    .map_err(|e| e.to_string());
                if let (Ok(_), Some(refresh)) = (&saved, &tokens.refresh_token) {
                    saved = store
                        .put(&format!("{key}:refresh"), refresh)
                        .map(|_| ())
                        .map_err(|e| e.to_string());
                }
                let status = connect::test_connection(&account, &tokens.access_token);
                let saved = saved.and_then(|()| {
                    book.upsert(account.clone());
                    book.select(provider, &account.id);
                    book.save(&dir)
                });
                match saved {
                    Ok(()) => Outcome {
                        provider,
                        book: Some(book),
                        store,
                        status,
                        discarded: false,
                    },
                    Err(message) => Outcome {
                        provider,
                        book: None,
                        store,
                        status: Err(message),
                        discarded: true,
                    },
                }
            },
            |state, outcome| {
                state.app.settings_ui.integrations.device = None;
                state.integrations_apply(outcome);
            },
        );
    }

    /// Enter in one of the setup fields saves the open form.
    pub(crate) fn integrations_submit_field(&mut self) {
        if let Some(provider) = self.app.settings_ui.integrations.expanded {
            self.integrations_save(provider);
        }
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
